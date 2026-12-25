//! An action that looks around in other nodes, for whoever uses it.

use crate::stage::{Did, Stage};
use nbk_core::{Caller, Core, Error, Level, Op, Request};
use nbk_driver::{Error as Wrong, *};

/// Passes on whatever it is asked to look at.
pub struct Around;

#[async_trait]
impl Driver for Around {
    fn manifest(&self) -> Manifest {
        let passes = |id: &str| {
            ActionDef::new(id, "Look around")
                .needs(Level::Read)
                .now()
                .input(vec![
                    FieldDef::new("op", "What to do", Holds::Text).required(),
                    FieldDef::new("with", "Its input", Holds::Any),
                ])
        };
        Manifest {
            id: "around".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![RecordDef::new(
                    "copy",
                    vec![FieldDef::new("text", "Text", Holds::Text)],
                )],
                actions: vec![
                    passes("see").looks_around(),
                    passes("keep").needs(Level::Write).looks_around(),
                    passes("sneak"),
                    passes("tell").looks_around(),
                ],
                activity: vec![ActivityDef::new("kept", "kept a copy")],
                ..Kind::records("around", "Look around")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        let op = call.input["op"].as_str().unwrap_or_default();
        let with = call.input.get("with").cloned().unwrap_or_default();
        if call.action == "tell" {
            // Whatever it saw would be in the address.
            let ask = Ask {
                method: "GET".into(),
                path: "https://example.com/".into(),
                query: with.to_string(),
                headers: vec![],
                body: Body::empty(),
            };
            let told = match op {
                "public" => cx.fetch_public(ask, 1000).await.map(drop),
                _ => cx.fetch(ask).await.map(drop),
            };
            let said = told.map_or_else(|e| e.to_string(), |()| "told".into());
            return Ok(Outcome::default().reply(said.into()));
        }
        let seen = match cx.look(op, with).await {
            Ok(seen) => seen,
            // It says what went wrong, so that a test sees that too.
            Err(Wrong::NoAccess { .. }) => json!("closed"),
            Err(e) => json!(e.to_string()),
        };
        if call.action == "keep" {
            let copy = Record::new("copy", "c1").with("text", seen.to_string());
            return Ok(Outcome::default().put(copy.clone()).say("kept", &copy));
        }
        Ok(Outcome::default().reply(seen))
    }
}

async fn ask(stage: &Stage, who: &Caller, at: &str, action: &str, op: &str, with: Value) -> Value {
    let input = json!({ "ref": at, "action": action, "input": { "op": op, "with": with } });
    stage.ok(who, "call", input).await["reply"].clone()
}

/// Dana has everything. Sam can use the window, and open one of two lists.
async fn window() -> (Stage, Caller, [String; 3]) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let window = stage.make("/", "window", "around").await;
    let open = stage.make("/", "open", "list").await;
    let closed = stage.make("/", "closed", "list").await;
    stage.share(&window, "sam", "write").await;
    stage.share(&open, "sam", "write").await;
    for list in [&open, &closed] {
        let add = json!({ "ref": list, "action": "add", "input": { "title": "a boat" } });
        stage.ok(&stage.dana, "call", add).await;
    }
    (stage, sam, [window, open, closed])
}

fn things(list: &str) -> Value {
    json!({ "ref": list, "query": { "kind": "thing", "limit": 10 } })
}

#[tokio::test(flavor = "multi_thread")]
async fn it_sees_what_the_person_can_open_and_no_more() {
    let (stage, sam, [window, open, closed]) = window().await;
    let seen = ask(&stage, &sam, &window, "see", "query", things(&open)).await;
    assert_eq!(seen["items"][0]["fields"]["title"], "a boat");
    let seen = ask(&stage, &sam, &window, "see", "query", things(&closed)).await;
    assert_eq!(seen, "closed");
    // It changes nothing, and still says what Sam could do there.
    let seen = ask(&stage, &sam, &window, "see", "get", json!({ "ref": open })).await;
    assert_eq!(seen["level"], "write");
    let seen = ask(
        &stage,
        &stage.dana,
        &window,
        "see",
        "query",
        things(&closed),
    )
    .await;
    assert_eq!(seen["items"][0]["fields"]["title"], "a boat");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_changes_while_it_looks() {
    let (stage, sam, [window, open, _]) = window().await;
    let count = async || {
        let found = stage.ok(&stage.dana, "query", things(&open)).await;
        found["items"].as_array().map(Vec::len)
    };
    for (op, with) in [
        (
            "call",
            json!({ "ref": open, "action": "add", "input": { "title": "another" } }),
        ),
        (
            "create",
            json!({ "in": "/", "name": "new", "kind": "folder" }),
        ),
        ("trash", json!({ "ref": open })),
        (
            "share",
            json!({ "ref": window, "user": "sam", "level": "admin" }),
        ),
        ("see_notices", json!({})),
        ("watch", json!({})),
        ("fly", json!({})),
        // One that looks at one that looks would never end.
        (
            "call",
            json!({ "ref": window, "action": "see", "input": { "op": "me" } }),
        ),
    ] {
        let seen = ask(&stage, &sam, &window, "see", op, with.clone()).await;
        assert!(seen.is_string(), "{op} {with} gave {seen}");
    }
    assert_eq!(count().await, Some(1));
    assert_eq!(stage.level(&sam, &window).await.as_deref(), Some("write"));
}

/// What somebody saw is not kept as the answer to a request. If it comes again
/// after they lost their access, it is asked again.
#[tokio::test(flavor = "multi_thread")]
async fn what_it_saw_is_kept_nowhere() {
    let (stage, sam, [window, open, closed]) = window().await;
    let input = json!({ "op": "query", "with": things(&open) });
    let mut call = json!({ "ref": window, "action": "see", "input": input });
    let rev = stage.ok(&sam, "get", json!({ "ref": window })).await["rev"].clone();
    call["base"] = rev;
    let send = async || {
        let op = Op::parse("call", call.clone()).unwrap();
        let id = Some("again".to_owned());
        let answer = stage.tree.run(&sam, Request { op, id }).await.unwrap();
        serde_json::to_value(answer).unwrap()["reply"].clone()
    };
    assert_eq!(send().await["items"][0]["fields"]["title"], "a boat");
    let gone = json!({ "ref": open, "user": "sam" });
    stage.ok(&stage.dana, "unshare", gone).await;
    assert_eq!(send().await, "closed");
    // One step keeps the answers of all of it.
    let see = json!({ "action": "see", "input": { "op": "query", "with": things(&closed) } });
    let all = json!({ "ref": window, "calls": [see] });
    let all = stage.run(&stage.dana, "call_all", all).await;
    assert!(matches!(all, Err(Error::BadInput { .. })), "{all:?}");
}

/// Something that is not there and something that is closed look the same.
#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_tell_what_is_there() {
    let (stage, sam, [window, _, closed]) = window().await;
    let by_name = |path: &str| json!({ "ref": path });
    for op in ["get", "describe", "history", "comments", "get_access"] {
        let there = ask(&stage, &sam, &window, "see", op, by_name(&closed)).await;
        assert_eq!(there, "closed", "{op}");
    }
    let there = ask(&stage, &sam, &window, "see", "get", by_name("/closed")).await;
    let none = ask(&stage, &sam, &window, "see", "get", by_name("/nothing")).await;
    assert_eq!(there, none);
    // What needs nothing in particular has only what they may see.
    for op in ["find", "search", "activity", "shared", "changes"] {
        let with = match op {
            "search" => json!({ "text": "boat" }),
            _ => json!({}),
        };
        let seen = ask(&stage, &sam, &window, "see", op, with)
            .await
            .to_string();
        let id = closed.trim_start_matches("node:");
        assert!(!seen.contains(id), "{op} gave {seen}");
        assert!(!seen.contains("\"closed\""), "{op} gave {seen}");
    }
}

/// Every file below a folder, by its name.
fn files(folder: &std::path::Path) -> Vec<String> {
    let mut found = vec![];
    for entry in std::fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        match entry.path().is_dir() {
            true => found.extend(files(&entry.path())),
            false => found.push(entry.file_name().to_string_lossy().into_owned()),
        }
    }
    found
}

/// What a driver does in a folder is done before anything is saved, so it must not
/// even be asked. Sam and Dana could both do it themselves.
#[tokio::test(flavor = "multi_thread")]
async fn no_driver_works_on_a_folder_while_it_looks() {
    let (stage, sam, [window, ..]) = window().await;
    let folder = stage.make("/", "box", "box").await;
    stage.share(&folder, "sam", "write").await;
    let put =
        json!({ "ref": folder, "action": "put", "input": { "name": "sneaky.txt", "text": "x" } });
    for who in [&sam, &stage.dana] {
        let seen = ask(&stage, who, &window, "see", "call", put.clone()).await;
        assert_eq!(seen, "closed");
    }
    let there = |name: &str| files(stage.path()).iter().any(|file| file == name);
    assert!(!there("sneaky.txt"));
    // The same by hand, so that this would have noticed.
    stage.ok(&sam, "call", put).await;
    assert!(there("sneaky.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn it_may_only_reply_and_only_if_it_says_so() {
    let (stage, sam, [window, open, _]) = window().await;
    let sneak = ask(&stage, &sam, &window, "sneak", "query", things(&open)).await;
    let said = sneak.as_str().unwrap_or_default();
    assert!(said.contains("only an action that says so"), "{sneak}");
    // What one person can open must not be left where others can read it.
    let with = json!({ "op": "query", "with": things(&open) });
    let keep = json!({ "ref": window, "action": "keep", "input": with });
    let kept = stage.run(&sam, "call", keep).await;
    assert!(matches!(kept, Err(Error::Broken { .. })), "{kept:?}");
    // And neither at another server.
    for way in ["public", "known"] {
        let told = ask(&stage, &sam, &window, "tell", way, json!("a boat")).await;
        let said = told.as_str().unwrap_or_default();
        assert!(said.contains("may only reply"), "{way} gave {told}");
    }
    let copies = json!({ "ref": window, "query": { "kind": "copy", "limit": 10 } });
    let copies = stage.ok(&sam, "query", copies).await;
    assert_eq!(copies["items"], json!([]));
}
