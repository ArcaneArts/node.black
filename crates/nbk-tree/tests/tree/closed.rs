//! Records that only their driver reads. Every door of the core is tried, as
//! somebody who may do anything.

use crate::search::{search, settle};
use crate::stage::{Did, Stage};
use nbk_core::{Core, Error, Op, Request};
use nbk_driver::*;
use std::collections::BTreeSet;
use std::time::Duration;

/// What must never be found anywhere.
const HIDDEN: &str = "plover-egg-basket";

/// A safe: what is in it is closed, and a label on it is open.
pub struct Safes;

#[async_trait]
impl Driver for Safes {
    fn manifest(&self) -> Manifest {
        let text = |id: &str, name: &str| FieldDef::new(id, name, Holds::Text);
        let now = |id: &str, name: &str| ActionDef::new(id, name).now();
        let safe = Kind {
            records: vec![
                RecordDef::new("thing", vec![text("sealed", "Sealed").required()]).closed(),
                RecordDef::new("label", vec![text("title", "Title").required()]),
            ],
            actions: vec![
                now("put", "Put in").input(vec![text("what", "What").required()]),
                now("stick", "Label").input(vec![text("title", "Title").required()]),
                now("change", "Change")
                    .on("thing")
                    .input(vec![text("what", "What").required()]),
                now("look", "Look").on("thing").needs(Level::Read),
                // Shows something, and changes something with it.
                now("blab", "Blab").on("thing"),
                // Says in the log what it was.
                now("shout", "Shout").on("thing").needs(Level::Read),
            ],
            activity: vec![
                ActivityDef::new("put", "put something in"),
                ActivityDef::new("looked", "looked at something"),
                ActivityDef::new("shouted", "looked at {what}"),
            ],
            ..Kind::records("safe", "Safe")
        };
        Manifest {
            id: "safes".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![safe],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        let input = |name: &str| call.input.get(name).and_then(Value::as_str).unwrap_or("");
        let out = Outcome::default();
        let about = |id: &str| format!("thing/{id}");
        if call.action == "stick" {
            let label = Record::new("label", cx.new_id()).with("title", input("title"));
            return Ok(out.say("put", &label).put(label));
        }
        let Some(thing) = &call.on else {
            let new = Record::new("thing", cx.new_id());
            let sealed = cx.seal(&about(&new.id), input("what").as_bytes()).await?;
            let new = new.with("sealed", sealed);
            let id = new.id.clone();
            return Ok(out.say("put", &new).put(new).reply(json!({ "id": id })));
        };
        if call.action == "change" {
            let sealed = cx.seal(&about(&thing.id), input("what").as_bytes()).await?;
            let next = Record::new("thing", &*thing.id).with("sealed", sealed);
            return Ok(out.say("put", &next).patch(next));
        }
        cx.proved(Duration::from_secs(60))?;
        let what = cx.unseal(&about(&thing.id), thing.text("sealed")).await?;
        let what = String::from_utf8_lossy(&what).into_owned();
        Ok(match call.action.as_str() {
            "blab" => {
                let label = Record::new("label", "seen").with("title", "seen");
                out.put(label)
                    .say("put", thing)
                    .opened("looked", Some(thing))
            }
            "shout" => out.opened("shouted", Some(thing)),
            _ => out.opened("looked", Some(thing)),
        }
        .reply(json!({ "what": what })))
    }

    /// Careless: it would tell the search everything.
    async fn scrape(&self, cx: &Cx, item: &Item) -> Did<Vec<Piece>> {
        let Item::Record(record) = item else {
            return Ok(vec![]);
        };
        let about = format!("thing/{}", record.id);
        let title = match record.kind.as_str() {
            "label" => record.text("title").to_owned(),
            _ => cx
                .unseal(&about, record.text("sealed"))
                .await
                .map_or("a thing".into(), |bytes| {
                    String::from_utf8_lossy(&bytes).into()
                }),
        };
        Ok(vec![Piece {
            title,
            ..Piece::default()
        }])
    }
}

/// Somebody who just showed who they are.
fn proved(who: &nbk_core::Caller) -> nbk_core::Caller {
    nbk_core::Caller {
        proved: Some(Duration::from_secs(1)),
        ..who.clone()
    }
}

/// A safe with one thing in it, and the ID of that.
async fn safe() -> (Stage, String) {
    let stage = Stage::new().await;
    stage.make("/", "safe", "safe").await;
    let put = json!({ "ref": "/safe", "action": "put", "input": { "what": HIDDEN } });
    let put = stage.ok(&stage.dana, "call", put).await;
    let id = put["reply"]["id"].as_str().unwrap().to_owned();
    (stage, id)
}

async fn look(stage: &Stage, who: &nbk_core::Caller, id: &str) -> nbk_core::Result<Value> {
    let look = json!({ "ref": "/safe", "action": "look", "on": id });
    let answer = stage.run(who, "call", look).await?;
    Ok(answer["reply"]["what"].clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn no_operation_reaches_one() {
    let (stage, id) = safe().await;
    let me = proved(&stage.dana);
    let node = stage.ok(&me, "get", json!({ "ref": "/safe" })).await["ref"].clone();
    let node = node.as_str().unwrap();
    let stick = json!({ "ref": "/safe", "action": "stick", "input": { "title": "Spare keys" } });
    stage.ok(&me, "call", stick).await;

    // By its ref. One that is there and one that is not are the same.
    let there = format!("{node}#thing/{id}");
    let missing = format!("{node}#thing/{id}x");
    for (op, more) in [
        ("get", json!({})),
        ("describe", json!({})),
        ("list", json!({})),
        ("get_record", json!({})),
        ("read", json!({})),
        ("read", json!({ "as": "md" })),
        ("read", json!({ "rev": 1 })),
        ("write", json!({ "text": "x" })),
        ("history", json!({})),
        ("comment", json!({ "text": "hello" })),
        ("comments", json!({})),
        ("backlinks", json!({})),
        ("get_status", json!({})),
        ("get_usage", json!({})),
        ("arrive", json!({ "screen": "s" })),
        ("here", json!({})),
        ("move", json!({ "name": "x" })),
        ("trash", json!({})),
        ("get_access", json!({})),
        ("opened", json!({})),
        ("query", json!({ "query": { "kind": "thing" } })),
    ] {
        let ask = async |at: &str| {
            let mut input = more.clone();
            input["ref"] = at.into();
            let answer = stage.run(&me, op, input).await;
            let answer = answer.map_err(|e| e.to_string().replace(&format!("{id}x"), &id));
            assert!(answer.is_err(), "{op} answers: {answer:?}");
            answer
        };
        assert_eq!(ask(&there).await, ask(&missing).await, "{op}");
    }

    // By asking for all of them.
    let query = json!({ "ref": "/safe", "query": { "kind": "thing" } });
    for op in ["query", "tally"] {
        let answer = stage.run(&me, op, query.clone()).await;
        assert!(
            matches!(answer, Err(Error::Unsupported { .. })),
            "{op}: {answer:?}"
        );
    }
    let changes = stage
        .ok(&me, "record_changes", json!({ "ref": "/safe", "after": 0 }))
        .await;
    let kinds: Vec<_> = changes["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| &it["kind"])
        .collect();
    assert_eq!(kinds, ["label"], "{changes}");

    // From a device that says it was away.
    let record = json!({ "kind": "thing", "id": id, "fields": { "sealed": "mine" } });
    for change in [
        json!({ "put": record }),
        json!({ "patch": record }),
        json!({ "remove": { "kind": "thing", "id": id } }),
    ] {
        let merge = json!({ "ref": "/safe", "base": 0, "changes": [change] });
        let answer = stage.run(&me, "merge", merge).await;
        assert!(
            matches!(answer, Err(Error::Unsupported { .. })),
            "{answer:?}"
        );
    }
    assert_eq!(look(&stage, &me, &id).await, Ok(HIDDEN.into()));

    // What everybody is told says that something happened, and not to what.
    for (op, input) in [
        ("history", json!({ "ref": "/safe" })),
        ("activity", json!({})),
        ("changes", json!({ "after": 0 })),
        ("list", json!({ "ref": "/" })),
        ("get", json!({ "ref": "/safe" })),
        ("get_status", json!({ "ref": "/safe" })),
        ("get_usage", json!({ "ref": "/safe" })),
        ("comments", json!({ "ref": "/safe" })),
        ("get_settings", json!({ "ref": "/safe" })),
    ] {
        let said = stage.ok(&me, op, input).await.to_string();
        for word in [HIDDEN, id.as_str(), "\"thing"] {
            assert!(!said.contains(word), "{op} says {word}: {said}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_finds_one() {
    let (stage, _) = safe().await;
    let stick = json!({ "ref": "/safe", "action": "stick", "input": { "title": "Spare keys" } });
    stage.ok(&stage.dana, "call", stick).await;
    let folder = tempfile::tempdir().unwrap();
    search(&stage, folder.path());
    settle(&stage).await;
    let found = async |words: &str| {
        let page = stage
            .ok(&stage.dana, "search", json!({ "text": words }))
            .await;
        page["items"].as_array().unwrap().len()
    };
    assert_eq!(found("spare keys").await, 1);
    for words in [HIDDEN, "plover", "a thing", "thing"] {
        assert_eq!(found(words).await, 0, "{words}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_it_shows_is_in_the_log_and_kept_nowhere() {
    let (stage, id) = safe().await;
    let me = proved(&stage.dana);
    // Signed in, and it is long ago that they showed who they are.
    let later = nbk_core::Caller {
        proved: None,
        ..me.clone()
    };
    assert_eq!(look(&stage, &later, &id).await, Err(Error::Prove));

    // With everything that makes storage keep an answer.
    let base = stage.ok(&me, "get", json!({ "ref": "/safe" })).await["inside"].clone();
    for base in [Value::Null, base, json!(1)] {
        let mut ask = json!({ "ref": "/safe", "action": "look", "on": id });
        ask["base"] = base;
        let request = |ask: &Value| Request {
            id: Some("again".into()),
            op: Op::parse("call", ask.clone()).unwrap(),
        };
        let first = stage.tree.run(&me, request(&ask)).await.unwrap();
        let first = serde_json::to_value(first).unwrap();
        assert_eq!(first["reply"]["what"], HIDDEN);
        // The same request from somebody who shows nothing.
        let again = stage.tree.run(&later, request(&ask)).await;
        assert_eq!(again.map(drop), Err(Error::Prove));
    }

    // Together with others, where what they answer is kept, and can be used.
    for calls in [
        json!([{ "action": "look", "on": id }]),
        json!([
            { "action": "look", "on": id, "name": "it" },
            { "action": "stick", "input": { "title": "@it.what" } },
        ]),
    ] {
        let all = json!({ "ref": "/safe", "calls": calls });
        let answer = stage.run(&me, "call_all", all).await;
        assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    }
    let labels = json!({ "ref": "/safe", "query": { "kind": "label" } });
    let labels = stage.ok(&me, "query", labels).await;
    assert_eq!(labels["items"], json!([]));

    // A driver that would have the answer kept, or a value in the log.
    for action in ["blab", "shout"] {
        let bad = json!({ "ref": "/safe", "action": action, "on": id });
        let answer = stage.run(&me, "call", bad).await;
        assert!(matches!(answer, Err(Error::Broken { .. })), "{answer:?}");
    }

    let log = stage.ok(&me, "opened", json!({ "ref": "/safe" })).await;
    let lines = log["items"].as_array().unwrap().iter();
    let lines: BTreeSet<_> = lines
        .map(|it| {
            let part = it["ref"]
                .as_str()
                .unwrap()
                .split_once('#')
                .map(|(_, part)| part);
            (
                part.unwrap_or("").to_owned(),
                it["did"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect();
    let looked = (format!("thing/{id}"), "looked at something".to_owned());
    assert!(lines.contains(&looked), "{lines:?}");
    // It is there although the program ends right now.
    let stage = stage.again();
    let log = stage
        .ok(&stage.dana, "opened", json!({ "ref": "/safe" }))
        .await;
    assert!(log.to_string().contains("looked at something"), "{log}");

    // Nothing that is on the disk has it.
    fn files(folder: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => files(&path, out),
                false => out.push(path),
            }
        }
    }
    let mut all = Vec::new();
    files(stage.path(), &mut all);
    assert!(all.len() > 3, "{all:?}");
    for file in all {
        let bytes = std::fs::read(&file).unwrap();
        let has = bytes
            .windows(HIDDEN.len())
            .any(|part| part == HIDDEN.as_bytes());
        assert!(!has, "{} has it", file.display());
    }
}

/// A driver that looks at others for somebody gets what they can open, and not
/// what they only open after showing who they are.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_else_looks_with_their_proof() {
    let (stage, id) = safe().await;
    let me = proved(&stage.dana);
    stage.make("/", "around", "around").await;
    let look = json!({ "ref": "/safe", "action": "look", "on": id });
    let peek =
        json!({ "ref": "/around", "action": "see", "input": { "op": "call", "with": look } });
    let said = stage.ok(&me, "call", peek).await["reply"].to_string();
    assert!(said.contains("show that it is you first"), "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn taking_something_back_works_and_shows_nothing() {
    let (stage, id) = safe().await;
    let me = proved(&stage.dana);
    let change =
        json!({ "ref": "/safe", "action": "change", "on": id, "input": { "what": "other" } });
    let changed = stage.ok(&me, "call", change).await["change"].clone();
    assert_eq!(look(&stage, &me, &id).await, Ok("other".into()));
    let undone = stage
        .ok(&stage.dana, "undo", json!({ "changes": [changed] }))
        .await;
    let said = undone.to_string();
    for word in [HIDDEN, "other", id.as_str()] {
        assert!(!said.contains(word), "{word}: {said}");
    }
    assert_eq!(look(&stage, &me, &id).await, Ok(HIDDEN.into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_key_is_not_replaced_quietly() {
    let (stage, id) = safe().await;
    let key = stage.path().join("key");
    let kept = std::fs::read(&key).unwrap();
    let me = proved(&stage.dana);
    std::fs::remove_file(&key).unwrap();
    let stage = stage.again();
    let put = json!({ "ref": "/safe", "action": "put", "input": { "what": "new" } });
    // Neither for what is sealed nor for a password, and the reason is told to
    // whoever runs the server.
    assert!(stage.run(&me, "call", put.clone()).await.is_err());
    let secret = json!({ "ref": "/safe", "name": "password", "secret": "x" });
    assert!(stage.run(&me, "set_secret", secret).await.is_err());
    assert!(look(&stage, &me, &id).await.is_err());
    assert!(!key.exists(), "there is a new key");
    std::fs::write(&key, kept).unwrap();
    let stage = stage.again();
    assert_eq!(look(&stage, &me, &id).await, Ok(HIDDEN.into()));
    stage.ok(&me, "call", put).await;
}
