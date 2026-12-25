//! An action that looks around in other nodes, for whoever uses it.

use crate::stage::{Did, Stage};
use nbk_core::{Caller, Error, Level};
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
                ],
                activity: vec![ActivityDef::new("kept", "kept a copy")],
                ..Kind::records("around", "Look around")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        let op = call.input["op"].as_str().unwrap_or_default();
        let with = call.input.get("with").cloned().unwrap_or_default();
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
    let copies = json!({ "ref": window, "query": { "kind": "copy", "limit": 10 } });
    let copies = stage.ok(&sam, "query", copies).await;
    assert_eq!(copies["items"], json!([]));
}
