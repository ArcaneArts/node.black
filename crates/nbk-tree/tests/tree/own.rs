//! A kind with a real folder and a protocol of its own, and secrets that only
//! the core knows.

use crate::stage::{Did, Stage};
use nbk_core::{Caller, Core, Error, Level, Target};
use nbk_driver::*;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// A box of files. What is in the folder is the truth, and each file has a
/// record.
pub struct Boxes;

fn file(name: &str, text: &str) -> Record {
    Record::new("file", name)
        .with("title", name)
        .with("text", text)
}

fn wrong(e: std::io::Error) -> nbk_driver::Error {
    nbk_driver::Error::broken(e.to_string())
}

#[async_trait]
impl Driver for Boxes {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        let takes = vec![
            text("title"),
            FieldDef::new("fails", "Fails", Holds::Bool),
            FieldDef::new("first", "First file", Holds::Blob),
            FieldDef::new("password", "Password", Holds::Secret),
            FieldDef::new("owner", "Owner", Holds::User),
        ];
        // The same without a folder.
        let card = Kind {
            input: takes.clone(),
            records: vec![RecordDef::new("front", takes[..1].to_vec())],
            actions: vec![ActionDef::new("which", "Which secret")],
            ..Kind::records("card", "Card")
        };
        let kind = Kind {
            input: takes,
            records: vec![RecordDef::new(
                "file",
                vec![text("title").required(), text("text")],
            )],
            actions: vec![
                ActionDef::new("put", "Put")
                    .input(vec![text("name").required(), text("text").required()])
                    .undone_by_driver(),
                ActionDef::new("login", "Log in").input(vec![
                    FieldDef::new("password", "Password", Holds::Secret).required(),
                    text("fails"),
                ]),
                ActionDef::new("which", "Which secret"),
                ActionDef::new("open_up", "Open it"),
                ActionDef::new("peek", "Peek").needs(Level::Read),
                ActionDef::new("hold", "Hold"),
            ],
            activity: vec![ActivityDef::new("put", "put {title} in")],
            ..Kind::new("box", "Box", SyncWay::Own)
        };
        Manifest {
            id: "boxes".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![kind, card],
        }
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Did<Outcome> {
        let mut text = "hello".to_owned();
        if let Some(first) = input.get("first").and_then(Value::as_str) {
            let mut first = cx.open_blob(first).await?;
            text.clear();
            first.from.read_to_string(&mut text).await.map_err(wrong)?;
        }
        if let Some(owner) = input.get("owner").and_then(Value::as_str) {
            text = format!("{text} from {owner}");
        }
        if input.contains_key("password") {
            text = format!("{text}, {}", input["password"]);
        }
        if cx.node.kind == "card" {
            let front = Record::new("front", "front").with("title", text);
            return Ok(Outcome::default().put(front));
        }
        std::fs::write(cx.folder().await?.join("README"), &text).map_err(wrong)?;
        if input.contains_key("fails") {
            return Err(nbk_driver::Error::bad_input("fails", "on purpose"));
        }
        let readme = file("README", &text);
        Ok(Outcome::default().say("put", &readme).put(readme))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        let input = |name: &str| {
            call.input
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        match call.action.as_str() {
            "put" => {
                let path = cx.folder().await?.join(input("name"));
                // Two at once in one folder would find each other's.
                let busy = cx.folder().await?.join(".busy");
                std::fs::File::create_new(&busy).map_err(wrong)?;
                tokio::time::sleep(Duration::from_millis(5)).await;
                std::fs::write(path, input("text")).map_err(wrong)?;
                std::fs::remove_file(busy).map_err(wrong)?;
                if input("text") == "halfway" {
                    return Err(nbk_driver::Error::bad_input("text", "on purpose"));
                }
                let new = file(input("name"), input("text"));
                Ok(Outcome::default().say("put", &new).put(new))
            }
            "login" if !input("fails").is_empty() => {
                Err(nbk_driver::Error::bad_input("password", "is wrong"))
            }
            "login" => Ok(Outcome::default().reply(json!({
                "got": input("password"),
                "secret": cx.secret("password").await?,
            }))),
            "peek" => {
                let all = std::fs::read_dir(cx.folder().await?).map_err(wrong)?;
                Ok(Outcome::default().reply(json!(all.count())))
            }
            // Until somebody puts `go` in.
            "hold" => {
                let go = cx.folder().await?.join("go");
                while !go.exists() {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                Ok(Outcome::default().reply(json!("held")))
            }
            // Only for somebody who showed who they are in the last minute.
            "open_up" => {
                cx.proved(Duration::from_secs(60))?;
                Ok(Outcome::default().reply(json!("gold")))
            }
            "which" => Ok(Outcome::default().reply(json!(cx.secret("password").await?))),
            other => Err(nbk_driver::Error::unsupported(other)),
        }
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Did<()> {
        let somebody = cx.caller.user.is_some();
        let lock = |edit: &Edit| {
            let either = edit.before.as_ref().or(edit.after.as_ref());
            either.is_some_and(|file| file.id == "LOCK")
        };
        if somebody && cx.caller.level < Level::Admin && edits.iter().any(lock) {
            let needs = Level::Admin;
            return Err(nbk_driver::Error::NoAccess { needs });
        }
        Ok(())
    }

    async fn settle(&self, cx: &Cx) -> Did<Outcome> {
        let mut out = Outcome::default();
        let folder = cx.folder().await?;
        for entry in std::fs::read_dir(folder).map_err(wrong)? {
            let entry = entry.map_err(wrong)?;
            let name = entry.file_name().into_string().unwrap();
            let text = std::fs::read_to_string(entry.path()).map_err(wrong)?;
            let new = file(&name, &text);
            if cx.find("file", &name).await?.as_ref() != Some(&new) {
                out = out.say("put", &new).put(new);
            }
        }
        Ok(out)
    }

    async fn undo(&self, cx: &Cx, back: Vec<Change>) -> Did<Outcome> {
        let folder = cx.folder().await?;
        for change in &back {
            match change {
                Change::Put(file) => std::fs::write(folder.join(&file.id), file.text("text")),
                Change::Remove { id, .. } => std::fs::remove_file(folder.join(id)),
                _ => Ok(()),
            }
            .map_err(wrong)?;
        }
        let changes = back;
        Ok(Outcome {
            changes,
            ..Outcome::default()
        })
    }

    fn answers(&self, ask: &Ask) -> Option<Level> {
        match ask.method.as_str() {
            "GET" => Some(Level::Read),
            "PUT" | "BREAK" => Some(Level::Write),
            "PANIC" => panic!("on purpose"),
            _ => None,
        }
    }

    async fn answer(&self, cx: &Cx, ask: Ask) -> Did<Answer> {
        let path = cx.folder().await?.join(&ask.path);
        let mut body = ask.body;
        let from = match ask.method.as_str() {
            "PUT" => {
                let mut text = Vec::new();
                body.from.read_to_end(&mut text).await.map_err(wrong)?;
                cx.still(Level::Write).await?;
                std::fs::write(path, text).map_err(wrong)?;
                Body::of("thank you")
            }
            "BREAK" => {
                std::fs::write(path, "in pieces").map_err(wrong)?;
                return Err(nbk_driver::Error::bad_input("text", "on purpose"));
            }
            _ => match std::fs::read(path) {
                Ok(bytes) => Body::of(bytes),
                Err(_) => {
                    let (status, body) = (404, Body::empty());
                    return Ok(Answer {
                        status,
                        headers: vec![],
                        body,
                    });
                }
            },
        };
        Ok(Answer {
            status: 200,
            headers: vec![],
            body: from,
        })
    }
}

async fn ask(
    stage: &Stage,
    who: &Caller,
    method: &str,
    path: &str,
    body: &str,
) -> crate::stage::Result<String> {
    let ask = Ask {
        method: method.into(),
        path: path.into(),
        query: String::new(),
        headers: vec![],
        body: Body::of(body),
    };
    let node: Target = "/box".parse().unwrap();
    let mut answer = stage.tree.answer(who, &node, ask).await?;
    let mut text = String::new();
    answer.body.from.read_to_string(&mut text).await.unwrap();
    Ok(format!("{} {text}", answer.status))
}

async fn titles(stage: &Stage) -> Vec<String> {
    let query = json!({ "ref": "/box", "query": { "kind": "file", "limit": 1000 } });
    let found = stage.ok(&stage.dana, "query", query).await;
    let all = found["items"].as_array().unwrap().iter();
    all.map(|it| {
        let field = |name: &str| it["fields"][name].as_str().unwrap().to_owned();
        format!("{}: {}", field("title"), field("text"))
    })
    .collect()
}

/// For what nobody read the answer of: settling happens after it.
async fn until(stage: &Stage, expected: &[&str]) {
    for _ in 0..100 {
        if titles(stage).await == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(titles(stage).await, expected);
}

fn put(name: &str, text: &str) -> Value {
    json!({ "ref": "/box", "action": "put", "input": { "name": name, "text": text } })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_comes_and_goes_with_its_node() {
    let stage = Stage::new().await;
    let refused = json!({ "in": "/", "name": "box", "kind": "box", "input": { "fails": true } });
    let answer = stage.run(&stage.dana, "create", refused).await;
    assert_eq!(answer, Err(Error::bad_input("fails", "on purpose")));
    assert_eq!(stage.names(&stage.dana, "/").await, ["avatars"]);

    stage.make("/", "box", "box").await;
    assert_eq!(titles(&stage).await, ["README: hello"]);
    // What is in the folder counts like everything else.
    let total = stage.ok(&stage.dana, "get", json!({ "ref": "/box" })).await["total"].clone();
    stage
        .ok(&stage.dana, "call", put("big", &"x".repeat(5000)))
        .await;
    let more = stage.ok(&stage.dana, "get", json!({ "ref": "/box" })).await["total"].clone();
    assert!(
        more.as_i64().unwrap() - total.as_i64().unwrap() >= 10_000,
        "{total} {more}"
    );
}

/// What making something takes is checked like the input of an action, so it can
/// be made from a file that was uploaded.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_is_made_with_what_its_kind_takes() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/", "sam", "write").await;
    let upload = async |who: &Caller, text: &'static str| {
        let op = nbk_core::Op::parse("upload", json!({})).unwrap();
        let bytes = Box::new(text.as_bytes());
        let blob = stage.tree.send(who, op.into(), bytes).await.unwrap();
        serde_json::to_value(blob).unwrap()["id"].clone()
    };
    let make =
        |kind: &str, input: Value| json!({ "in": "/", "name": kind, "kind": kind, "input": input });
    let theirs = upload(&stage.dana, "of Dana").await;
    let query = |kind: &str, of: &str| json!({ "ref": format!("/{kind}"), "query": { "kind": of, "limit": 9 } });

    for (kind, of, field) in [("box", "file", "text"), ("card", "front", "title")] {
        for (input, wrong, why) in [
            (json!({ "nope": 1 }), "nope", "there is no such field"),
            (json!({ "title": 1 }), "title", "has to be text"),
            (
                json!({ "owner": "nobody" }),
                "owner",
                "there is no avatar nobody",
            ),
            // Its name is no secret, and what is in it may be.
            (json!({ "first": theirs }), "blob", "upload it first"),
        ] {
            let answer = stage.run(&sam, "create", make(kind, input)).await;
            assert_eq!(answer, Err(Error::bad_input(wrong, why)), "{kind}");
            let there = stage.names(&sam, "/").await;
            assert!(!there.contains(&kind.to_owned()), "{there:?}");
        }
        let first = upload(&sam, "of Sam").await;
        let input = json!({ "first": first, "owner": "sam", "password": "hunter2" });
        stage.ok(&sam, "create", make(kind, input)).await;
        let found = stage.ok(&sam, "query", query(kind, of)).await;
        let text = found["items"][0]["fields"][field]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(text.starts_with("of Sam from "), "{text}");
        assert!(!text.contains("from sam,"), "not the ID: {text}");
        assert!(!text.contains("hunter2"), "{text}");
        // It is kept, and the driver can use it from now on.
        let which = json!({ "ref": format!("/{kind}"), "action": "which" });
        let kept = stage.ok(&sam, "call", which).await["reply"].clone();
        assert!(kept.is_string(), "{kept}");
    }
}

/// Actions work on one folder one after the other.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_worked_on_by_one_at_a_time() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    let work = |n: u32| stage.ok(&stage.dana, "call", put(&format!("{n}"), "x"));
    tokio::join!(work(1), work(2), work(3), work(4), work(5));
    assert_eq!(titles(&stage).await.len(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_protocol_of_its_own_has_the_same_access() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    stage.make("/", "box", "box").await;
    let no = |needs| Err(Error::NoAccess { needs });
    assert_eq!(
        ask(&stage, &lee, "GET", "README", "").await,
        no(Level::Read)
    );
    stage.share("/box", "lee", "read").await;
    stage.share("/box", "sam", "write").await;
    assert_eq!(
        ask(&stage, &lee, "GET", "README", "").await.unwrap(),
        "200 hello"
    );
    assert_eq!(
        ask(&stage, &lee, "GET", "nothing", "").await.unwrap(),
        "404 "
    );
    assert_eq!(
        ask(&stage, &lee, "PUT", "a", "by Lee").await,
        no(Level::Write)
    );
    for method in ["DELETE", "PANIC"] {
        assert!(
            ask(&stage, &sam, method, "a", "").await.is_err(),
            "{method}"
        );
    }

    // At the end of the answer, what was pushed is in the records, and it was
    // Sam.
    assert_eq!(
        ask(&stage, &sam, "PUT", "a", "by Sam").await.unwrap(),
        "200 thank you"
    );
    assert_eq!(titles(&stage).await, ["README: hello", "a: by Sam"]);
    let history = stage
        .ok(&stage.dana, "history", json!({ "ref": "/box" }))
        .await;
    assert_eq!(history["items"][0]["who"]["user"]["name"], "Sam");
    assert_eq!(history["items"][0]["said"][0]["values"]["title"], "a");

    // Whoever is connected may go away without reading the answer.
    let body = Body::of("left early");
    let headers = vec![];
    let (method, path, query) = ("PUT".into(), "b".into(), String::new());
    let left = Ask {
        method,
        path,
        query,
        headers,
        body,
    };
    drop(
        stage
            .tree
            .answer(&sam, &"/box".parse().unwrap(), left)
            .await
            .unwrap(),
    );
    until(&stage, &["README: hello", "a: by Sam", "b: left early"]).await;
    // Or something goes wrong in the middle.
    let broken = ask(&stage, &sam, "BREAK", "b", "").await;
    assert_eq!(broken, Err(Error::bad_input("text", "on purpose")));
    until(&stage, &["README: hello", "a: by Sam", "b: in pieces"]).await;

    let off = json!({ "user": "sam", "on": false });
    stage.ok(&stage.dana, "turn_avatar", off).await;
    assert_eq!(
        ask(&stage, &sam, "GET", "README", "").await,
        Err(Error::SignedOut)
    );
}

/// Whoever has no access cannot find out which IDs there are.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_node_and_none_at_all_get_the_same_answer() {
    let stage = Stage::new().await;
    let lee = stage.person("Lee").await;
    let there = stage.make("/", "box", "box").await;
    let mut other = there.clone();
    let last = if other.pop() == Some('2') { '3' } else { '2' };
    other.push(last);
    for at in [&there, &other] {
        for method in ["GET", "PUT", "NOTHING"] {
            let ask = Ask {
                method: method.into(),
                path: "README".into(),
                query: String::new(),
                headers: vec![],
                body: Body::empty(),
            };
            let answer = stage.tree.answer(&lee, &at.parse().unwrap(), ask).await;
            let needs = Level::Read;
            assert_eq!(
                answer.err(),
                Some(Error::NoAccess { needs }),
                "{at} {method}"
            );
        }
    }
}

/// Whoever sends something decides how long that takes. What an Admin took away
/// meanwhile counts, in each way there is to do that.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_request_does_not_outlast_access() {
    for how in [
        "nothing",
        "unshare",
        "read",
        "turned off",
        "cut off",
        "trash",
    ] {
        let stage = Stage::new().await;
        let sam = stage.person("Sam").await;
        let at = stage.make("/", "box", "box").await;
        stage.share("/box", "sam", "write").await;
        let (mut send, hear) = tokio::io::duplex(4);
        let put = Ask {
            method: "PUT".into(),
            path: "late".into(),
            query: String::new(),
            headers: vec![],
            body: Body {
                bytes: None,
                from: Box::new(hear),
            },
        };
        let node = "/box".parse().unwrap();
        let slowly = async {
            send.write_all(b"half of it, ").await.unwrap();
            let (who, id, input) = match how {
                "nothing" => (&stage.dana, "get", json!({ "ref": "/box" })),
                "unshare" => (
                    &stage.dana,
                    "unshare",
                    json!({ "ref": "/box", "user": "sam" }),
                ),
                "read" => {
                    let less = json!({ "ref": "/box", "user": "sam", "level": "read" });
                    (&stage.dana, "share", less)
                }
                "turned off" => (
                    &stage.dana,
                    "turn_avatar",
                    json!({ "user": "sam", "on": false }),
                ),
                "cut off" => {
                    let off = json!({ "id": sam.connection, "on": false });
                    (&sam, "set_connection", off)
                }
                _ => (&stage.dana, "trash", json!({ "ref": "/box" })),
            };
            stage.ok(who, id, input).await;
            send.write_all(b"and the rest").await.unwrap();
            drop(send);
        };
        let (answer, ()) = tokio::join!(stage.tree.answer(&sam, &node, put), slowly);
        let folder = stage.path().join("folders");
        let late = folder.join(at.trim_start_matches("node:")).join("late");
        let goes = how == "nothing";
        assert_eq!((answer.is_ok(), late.exists()), (goes, goes), "{how}");
        if !goes {
            let why = answer.err();
            assert!(
                matches!(why, Some(Error::NoAccess { .. })),
                "{how}: {why:?}"
            );
        }
    }
}

/// Something long must not keep those waiting who only want to look, or who
/// speak the protocol.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_looks_does_not_wait_for_a_turn() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    let act = |action: &str| json!({ "ref": "/box", "action": action });
    let holding = stage.ok(&stage.dana, "call", act("hold"));
    let others = async {
        for _ in 0..3 {
            let seen = stage.ok(&stage.dana, "call", act("peek")).await;
            assert_eq!((&seen["reply"], &seen["change"]), (&json!(1), &json!(null)));
            let read = ask(&stage, &stage.dana, "GET", "README", "").await;
            assert_eq!(read.unwrap(), "200 hello");
        }
        // This is what the other one is waiting for.
        ask(&stage, &stage.dana, "PUT", "go", "").await.unwrap();
    };
    let (held, ()) = tokio::join!(holding, others);
    assert_eq!(held["reply"], "held");
    assert_eq!(titles(&stage).await, ["README: hello", "go: "]);
}

/// The records say what is in the folder, also after an action that failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_settled_after_an_action_that_failed() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    let failed = stage.run(&stage.dana, "call", put("a", "halfway")).await;
    assert_eq!(failed, Err(Error::bad_input("text", "on purpose")));
    assert_eq!(titles(&stage).await, ["README: hello", "a: halfway"]);
    assert_eq!(stage.trouble.lock().unwrap().as_slice(), [""; 0]);
}

/// The program died between a push and saying so.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_settled_at_the_start() {
    let stage = Stage::new().await;
    let at = stage.make("/", "box", "box").await;
    let folder = stage
        .path()
        .join("folders")
        .join(at.trim_start_matches("node:"));
    assert!(folder.is_dir(), "looked in the wrong place: {folder:?}");
    std::fs::write(folder.join("late"), "pushed").unwrap();
    let stage = stage.again();
    let tree = stage.tree.clone();
    let tending = tokio::spawn(async move { tree.tend().await });
    until(&stage, &["README: hello", "late: pushed"]).await;
    tending.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn what_happened_in_a_folder_is_taken_back_by_the_driver() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    stage.ok(&stage.dana, "call", put("a", "one")).await;
    let second = stage.ok(&stage.dana, "call", put("a", "two")).await;
    let undo = json!({ "changes": [second["change"]] });
    let undone = stage.ok(&stage.dana, "undo", undo).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(titles(&stage).await, ["README: hello", "a: one"]);
    assert_eq!(
        ask(&stage, &stage.dana, "GET", "a", "").await.unwrap(),
        "200 one"
    );
}

/// The changes of a box, newest first.
async fn changes(stage: &Stage) -> Vec<Value> {
    let history = stage.ok(&stage.dana, "history", json!({ "ref": "/box" }));
    let history = history.await["items"].take();
    let all = history.as_array().unwrap().iter();
    all.map(|item| item["change"].clone()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_can_be_taken_back() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    ask(&stage, &stage.dana, "PUT", "a", "one").await.unwrap();
    let undo = json!({ "changes": [changes(&stage).await[0]] });
    let undone = stage.ok(&stage.dana, "undo", undo).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(titles(&stage).await, ["README: hello"]);
    let gone = ask(&stage, &stage.dana, "GET", "a", "").await;
    assert_eq!(gone.unwrap(), "404 ");
}

/// Undo works out what to put back before it has its turn. What somebody pushes
/// in between has to stay.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_that_is_pushed_during_an_undo_is_lost() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    let mut expected = vec!["README: hello".to_owned()];
    for round in 0..8 {
        let (goes, stays) = (format!("goes{round}"), format!("stays{round}"));
        let done = stage.ok(&stage.dana, "call", put(&goes, "x")).await;
        let undo = json!({ "changes": [done["change"]] });
        let (undone, pushed) = tokio::join!(
            stage.ok(&stage.dana, "undo", undo),
            ask(&stage, &stage.dana, "PUT", &stays, "y"),
        );
        assert_eq!(undone["skipped"], json!([]));
        pushed.unwrap();
        expected.push(format!("{stays}: y"));
        let kept = ask(&stage, &stage.dana, "GET", &stays, "").await;
        assert_eq!(kept.unwrap(), "200 y");
        assert_eq!(titles(&stage).await, expected);
    }
}

/// Or anybody who may write could lift what only an Admin may set.
#[tokio::test(flavor = "multi_thread")]
async fn undo_cannot_do_what_somebody_may_not_do_by_hand() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "box", "box").await;
    stage.share("/box", "sam", "write").await;
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&sam, "call", put("LOCK", "mine")).await, no);

    let locked = stage.ok(&stage.dana, "call", put("LOCK", "on")).await["change"].clone();
    let other = stage.ok(&stage.dana, "call", put("a", "one")).await["change"].clone();
    let undo = json!({ "changes": [locked] });
    let sams = stage.ok(&sam, "undo", undo.clone()).await;
    assert_eq!(sams["skipped"][0]["why"]["why"], "no_access", "{sams}");
    let seen = titles(&stage).await;
    assert!(seen.contains(&"LOCK: on".to_owned()), "{seen:?}");

    // What they could do themselves, they can take back.
    let undone = stage.ok(&sam, "undo", json!({ "changes": [other] })).await;
    assert_eq!(undone["skipped"], json!([]));
    let undone = stage.ok(&stage.dana, "undo", undo).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(titles(&stage).await, ["README: hello"]);
}

/// A driver can use a password and never see it.
#[tokio::test(flavor = "multi_thread")]
async fn a_driver_never_sees_a_secret() {
    let stage = Stage::new().await;
    for name in ["box", "other"] {
        stage.make("/", name, "box").await;
    }
    let login = |at: &str, input: Value| json!({ "ref": at, "action": "login", "input": input });
    let which = |at: &str| json!({ "ref": at, "action": "which" });
    assert_eq!(
        stage.ok(&stage.dana, "call", which("/box")).await["reply"],
        json!(null)
    );

    // One that did not work is not kept.
    let wrong = login("/box", json!({ "password": "swordfish", "fails": "yes" }));
    stage.run(&stage.dana, "call", wrong).await.unwrap_err();
    assert_eq!(
        stage.ok(&stage.dana, "call", which("/box")).await["reply"],
        json!(null)
    );

    let right = login("/box", json!({ "password": "swordfish" }));
    let reply = stage.ok(&stage.dana, "call", right).await["reply"].clone();
    let stand_in = reply["got"].as_str().unwrap();
    assert!(!reply.to_string().contains("swordfish"), "{reply}");
    assert_eq!(
        reply["secret"], stand_in,
        "it cannot be used in the call it came with"
    );
    assert_eq!(
        stage.ok(&stage.dana, "call", which("/box")).await["reply"],
        stand_in
    );

    // Another node has another one, or its driver could send the first's.
    let set = json!({ "ref": "/other", "name": "password", "secret": "hunter2" });
    stage.ok(&stage.dana, "set_secret", set).await;
    let other = stage.ok(&stage.dana, "call", which("/other")).await["reply"].clone();
    assert!(other.is_string() && other != stand_in);

    // Nor is it anywhere that somebody can read it.
    for (id, input) in [
        ("get_settings", json!({ "ref": "/box" })),
        ("history", json!({ "ref": "/box" })),
        ("describe", json!({ "ref": "/box" })),
        ("activity", json!({})),
        ("changes", json!({})),
    ] {
        let answer = stage.ok(&stage.dana, id, input).await.to_string();
        assert!(
            !answer.contains("swordfish") && !answer.contains("hunter2"),
            "{id}: {answer}"
        );
    }
    let forget = json!({ "ref": "/box", "name": "password", "secret": null });
    stage.ok(&stage.dana, "set_secret", forget).await;
    assert_eq!(
        stage.ok(&stage.dana, "call", which("/box")).await["reply"],
        json!(null)
    );
}
