//! Drivers on the real core, good ones and bad ones.

use crate::stage::{CALLS, Stage};
use nbk_core::{Error, Level};
use nbk_driver::{Value, json};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

async fn list() -> (Stage, String) {
    let stage = Stage::new().await;
    let list = stage.make("/", "things", "list").await;
    (stage, list)
}

fn call(at: &str, action: &str, on: Value, input: Value) -> Value {
    json!({ "ref": at, "action": action, "on": on, "input": input })
}

async fn things(stage: &Stage, list: &str) -> Vec<Value> {
    let query = json!({ "ref": list, "query": { "kind": "thing", "limit": 1000 } });
    let found = stage.ok(&stage.dana, "query", query).await;
    found["items"].as_array().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_driver_hurts_only_its_own_call() {
    let (stage, list) = list().await;
    for (how, expected) in [
        ("panic", "panicked: on purpose"),
        ("wait forever", "is not answering"),
        ("never pause", "is not answering"),
        ("change with read", ""),
        ("unknown record", "has no records called nothing"),
        ("unknown field", "there is no such field"),
        ("unknown line", "no line called invented"),
        ("half a line", "has no value for title"),
        ("contents", "has no contents of its own"),
        ("one good and one bad", "has to be text"),
    ] {
        let input = call(&list, "misbehave", Value::Null, json!({ "how": how }));
        let start = Instant::now();
        let answer = stage.run(&stage.dana, "call", input).await;
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{how} took {:?}",
            start.elapsed()
        );
        match answer {
            Ok(_) => assert_eq!(expected, "", "{how} worked"),
            Err(e) => {
                let said = e.to_string();
                assert!(
                    !expected.is_empty() && said.contains(expected),
                    "{how}: {said}"
                );
            }
        }
        // Everything else goes on.
        let add = call(&list, "add", Value::Null, json!({ "title": how }));
        stage.ok(&stage.dana, "call", add).await;
    }
    let titles: Vec<_> = things(&stage, &list).await;
    let titles: Vec<_> = titles
        .iter()
        .map(|t| t["fields"]["title"].as_str().unwrap())
        .collect();
    assert!(!titles.contains(&"good"), "{titles:?}");
    assert_eq!(titles.len(), 11, "{titles:?}");
}

/// Whoever asked was told that it did not work. So it must not happen after all.
#[tokio::test(flavor = "multi_thread")]
async fn what_comes_too_late_is_not_saved() {
    let (stage, list) = list().await;
    let late = call(
        &list,
        "misbehave",
        Value::Null,
        json!({ "how": "never pause" }),
    );
    assert!(stage.run(&stage.dana, "call", late).await.is_err());
    // Nothing else happens, so nothing else is in the way of saving it.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(things(&stage, &list).await, Vec::<Value>::new());
}

/// Read is enough for an action that says so. It is not enough to change what
/// others see, whatever the driver returns.
#[tokio::test(flavor = "multi_thread")]
async fn read_changes_only_what_is_your_own() {
    let (stage, list) = list().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    for user in ["sam", "lee"] {
        stage.share(&list, user, "read").await;
    }
    let sneaky = call(
        &list,
        "misbehave",
        Value::Null,
        json!({ "how": "change with read" }),
    );
    let no = Err(Error::NoAccess {
        needs: Level::Write,
    });
    assert_eq!(stage.run(&sam, "call", sneaky).await, no);

    let read_to = |at: u32| call(&list, "read_to", Value::Null, json!({ "at": at }));
    for (who, at, before) in [
        (&sam, 5, json!(null)),
        (&lee, 9, json!(null)),
        (&sam, 6, json!(5)),
    ] {
        let answer = stage.ok(who, "call", read_to(at)).await;
        assert_eq!(answer["reply"], before, "somebody else's was found");
    }
    let marks = json!({ "ref": list, "query": { "kind": "mark" } });
    for (who, at) in [
        (&sam, json!([6])),
        (&lee, json!([9])),
        (&stage.dana, json!([])),
    ] {
        let found = stage.ok(who, "query", marks.clone()).await;
        let items = found["items"].as_array().unwrap();
        let ats: Value = items.iter().map(|m| m["fields"]["at"].clone()).collect();
        assert_eq!(ats, at);
        let ours = items
            .iter()
            .all(|m| m["id"] == "here" && m["fields"].get("_owner").is_none());
        assert!(ours, "what the core adds is showing: {items:?}");
        let count = stage.ok(who, "tally", marks.clone()).await;
        assert_eq!(count[0]["count"], items.len());
    }
    // Nor by saying it is somebody else's.
    let other = json!({ "ref": format!("{list}#mark/{}/here", lee.user) });
    let found = stage.run(&sam, "get_record", other).await;
    assert!(matches!(found, Err(Error::NotFound { .. })), "{found:?}");
    // A device may send the same without the action.
    let merge = |kind: &str, fields: Value| json!({ "ref": list, "base": 0, "changes": [{ "put": { "kind": kind, "id": "here", "fields": fields } }] });
    stage
        .ok(&sam, "merge", merge("mark", json!({ "at": 7 })))
        .await;
    assert_eq!(
        stage
            .run(&sam, "merge", merge("thing", json!({ "title": "x" })))
            .await,
        no
    );
}

/// A device that keeps a copy gets everything once, then what changed, and
/// nothing about how far somebody else has read.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_of_the_records_can_keep_up() {
    let (stage, list) = list().await;
    let lee = stage.person("Lee").await;
    stage.share(&list, "lee", "read").await;
    let merge = |changes: Value| json!({ "ref": list, "base": 0, "changes": changes });
    let put = |id: String, title: &str| json!({ "put": { "kind": "thing", "id": id, "fields": { "title": title } } });
    for n in 0..5 {
        // Three in each step, and a page never ends between them.
        let three = (0..3).map(|m| put(format!("t{n}{m}"), "x"));
        stage.ok(&stage.dana, "merge", merge(three.collect())).await;
    }
    let read_to = json!({ "ref": list, "action": "read_to", "input": { "at": 3 } });
    stage.ok(&lee, "call", read_to).await;

    let changes = async |who: &nbk_core::Caller, after: &Value| {
        let ask = json!({ "ref": list, "after": after, "limit": 4 });
        stage.ok(who, "record_changes", ask).await
    };
    let mut copies = Vec::new();
    for who in [&stage.dana, &lee] {
        let (mut copy, mut rev) = (std::collections::BTreeMap::new(), json!(0));
        loop {
            let page = changes(who, &rev).await;
            for item in page["items"].as_array().unwrap() {
                let key = format!("{} {}", item["kind"], item["id"]);
                assert!(copy.insert(key, item["record"].clone()).is_none());
            }
            rev = page["rev"].clone();
            if page["more"] == false {
                break;
            }
        }
        copies.push((copy, rev));
    }
    let marks = |n: usize| {
        let mine = copies[n].0.iter().filter(|(key, _)| key.contains("mark"));
        mine.map(|(_, record)| record["fields"]["at"].clone())
            .collect::<Vec<_>>()
    };
    assert_eq!((marks(0), marks(1)), (vec![], vec![json!(3)]));
    assert_eq!((copies[0].0.len(), copies[1].0.len()), (15, 16));

    let gone = json!([{ "remove": { "kind": "thing", "id": "t00" } }, put("t01".into(), "y")]);
    stage.ok(&stage.dana, "merge", merge(gone)).await;
    let page = changes(&lee, &copies[1].1).await;
    let mut items: Vec<_> = page["items"].as_array().unwrap().iter().collect();
    items.sort_by_key(|item| item["id"].to_string());
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(
        (&items[0]["id"], &items[0]["record"]),
        (&json!("t00"), &Value::Null)
    );
    assert_eq!(items[1]["record"]["fields"]["title"], "y");
    // From the start there is no need to hear about what is gone.
    let (mut seen, mut rev) = (Vec::new(), json!(0));
    loop {
        let page = changes(&lee, &rev).await;
        seen.extend(page["items"].as_array().unwrap().clone());
        rev = page["rev"].clone();
        if page["more"] == false {
            break;
        }
    }
    assert!(seen.iter().any(|item| item["id"] == "t02"));
}

/// Everybody reads a number and writes one more. If two could start from the
/// same number, some would be missing.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_overwrites_somebody_who_was_first() {
    let (stage, list) = list().await;
    let add = call(
        &list,
        "add",
        Value::Null,
        json!({ "title": "x", "count": 0 }),
    );
    let id = stage.ok(&stage.dana, "call", add).await["reply"].clone();
    let before = CALLS.load(Ordering::SeqCst);
    let count = || {
        stage.ok(
            &stage.dana,
            "call",
            call(&list, "count", id.clone(), json!({})),
        )
    };
    let (a, b, c, d, e, f, g, h) = tokio::join!(
        count(),
        count(),
        count(),
        count(),
        count(),
        count(),
        count(),
        count()
    );
    let mut numbers = Vec::new();
    for answer in [a, b, c, d, e, f, g, h] {
        numbers.push(answer["change"].as_i64().unwrap());
    }
    numbers.sort_unstable();
    numbers.dedup();
    assert_eq!(numbers.len(), 8, "two calls got the same change");
    assert_eq!(things(&stage, &list).await[0]["fields"]["count"], 8);
    assert!(CALLS.load(Ordering::SeqCst) - before >= 8);

    // Whoever says what they looked at would rather know.
    let stale = json!({ "ref": list, "action": "count", "on": id, "base": 1 });
    let answer = stage.run(&stage.dana, "call", stale).await;
    assert!(
        matches!(
            answer,
            Err(Error::Conflict {
                current: Some(9),
                ..
            })
        ),
        "{answer:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn input_may_use_names_and_only_what_you_may_open() {
    let (stage, list) = list().await;
    let sam = stage.person("Sam").await;
    stage.share(&list, "sam", "write").await;
    let secret = stage.make("/", "secret", "folder").await;
    let add = |input: Value| call(&list, "add", Value::Null, input);

    let input = json!({ "title": "a", "who": "sam", "about": "/things" });
    stage.ok(&stage.dana, "call", add(input)).await;
    let made = &things(&stage, &list).await[0]["fields"];
    assert_eq!(
        (&made["who"], &made["about"]),
        (&json!(sam.user), &json!(list))
    );

    for about in ["/secret", "/not/there", secret.as_str()] {
        let answer = stage
            .run(&sam, "call", add(json!({ "title": "a", "about": about })))
            .await;
        assert_eq!(
            answer,
            Err(Error::NoAccess { needs: Level::Read }),
            "{about}"
        );
    }
    let answer = stage
        .run(&sam, "call", add(json!({ "title": "a", "who": "nobody" })))
        .await;
    assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    let answer = stage
        .run(&sam, "call", add(json!({ "title": "forbidden" })))
        .await;
    assert_eq!(answer, Err(Error::bad_input("title", "is forbidden")));
}

/// Knowing the hash of a file is not the same as having it.
#[tokio::test(flavor = "multi_thread")]
async fn a_blob_belongs_to_whoever_uploaded_it() {
    let (stage, list) = list().await;
    let sam = stage.person("Sam").await;
    stage.share(&list, "sam", "write").await;
    let new = json!({ "in": "/", "name": "secret.txt", "text": "the secret" });
    let secret = stage.ok(&stage.dana, "create", new).await;
    let read = json!({ "ref": secret["entry"]["ref"] });
    let blob = stage.ok(&stage.dana, "read", read).await["blob"]["id"].clone();

    let add = |blob: &Value| {
        call(
            &list,
            "add",
            Value::Null,
            json!({ "title": "a", "file": blob }),
        )
    };
    let answer = stage.run(&sam, "call", add(&blob)).await;
    assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    let new = json!({ "in": "/avatars/sam", "name": "mine.txt", "blob": blob });
    let answer = stage.run(&sam, "create", new).await;
    assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    let merge = json!({ "ref": list, "base": 0, "changes": [
        { "put": { "kind": "thing", "id": "t", "fields": { "title": "a", "file": blob } } }
    ] });
    let answer = stage.run(&sam, "merge", merge).await;
    // A device sends the file again when it hears this.
    let missing = matches!(&answer, Err(Error::BadInput { field, .. }) if field == "blob");
    assert!(missing, "{answer:?}");

    // Uploading it works, and so does reading it back from where it is used.
    use nbk_core::{Core, Op};
    let upload = Op::parse("upload", json!({})).unwrap();
    let bytes = Box::new(&b"a picture"[..]);
    let sent = stage.tree.send(&sam, upload.into(), bytes).await.unwrap();
    let mine = serde_json::to_value(sent).unwrap()["id"].clone();
    let made = stage.ok(&sam, "call", add(&mine)).await;
    let record = format!("{list}#thing/{}", made["reply"].as_str().unwrap());
    let read = |blob: &Value| json!({ "ref": record, "blob": blob });
    assert_eq!(
        stage.ok(&stage.dana, "read", read(&mine)).await["text"],
        "a picture"
    );
    let other = stage.run(&sam, "read", read(&blob)).await;
    assert!(matches!(other, Err(Error::NotFound { .. })), "{other:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn people_define_the_fields_of_a_grid() {
    let stage = Stage::new().await;
    let grid = stage.make("/", "grid", "grid").await;
    let merge = |changes: Value| json!({ "ref": grid, "base": 0, "changes": changes });
    let put = |kind: &str, id: &str, fields: Value| json!({ "put": { "kind": kind, "id": id, "fields": fields } });
    let row = |id: &str, size: Value| put("row", id, json!({ "size": size }));
    let answer = stage
        .run(&stage.dana, "merge", merge(json!([row("a", json!(1))])))
        .await;
    assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");

    // A column and a row that uses it, at once and in the wrong order.
    let column = put("column", "size", json!({ "holds": "number" }));
    let both = json!([row("a", json!(1)), column]);
    stage.ok(&stage.dana, "merge", merge(both)).await;
    let answer = stage
        .run(
            &stage.dana,
            "merge",
            merge(json!([row("b", json!("large"))])),
        )
        .await;
    assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    let about = stage
        .ok(&stage.dana, "describe", json!({ "ref": grid }))
        .await;
    let rows = &about["kind"]["records"][1];
    assert_eq!(rows["fields"][0]["holds"], "number");

    let text = put("column", "size", json!({ "holds": "text" }));
    stage.ok(&stage.dana, "merge", merge(json!([text]))).await;
    stage
        .ok(
            &stage.dana,
            "merge",
            merge(json!([row("b", json!("large"))])),
        )
        .await;
}

/// Two devices changed the same record while they were apart.
#[tokio::test(flavor = "multi_thread")]
async fn changes_made_apart_come_together() {
    let (stage, list) = list().await;
    let put = json!([{ "put": { "kind": "thing", "id": "t", "fields": { "title": "Boat", "count": 1 } } }]);
    let merge =
        |base: Value, changes: Value| json!({ "ref": list, "base": base, "changes": changes });
    let patch =
        |fields: Value| json!([{ "patch": { "kind": "thing", "id": "t", "fields": fields } }]);
    let first = stage.ok(&stage.dana, "merge", merge(json!(0), put)).await;
    let base = &first["rev"];
    stage
        .ok(
            &stage.dana,
            "merge",
            merge(base.clone(), patch(json!({ "count": 2 }))),
        )
        .await;
    let other = stage.ok(
        &stage.dana,
        "merge",
        merge(base.clone(), patch(json!({ "title": "Ship" }))),
    );
    assert_eq!(
        other.await["replaced"],
        json!([]),
        "they changed different fields"
    );
    let late = merge(base.clone(), patch(json!({ "title": "Raft" })));
    let late = stage.ok(&stage.dana, "merge", late).await;
    assert_eq!(late["replaced"][0]["was"], "Ship");
    assert_eq!(late["replaced"][0]["by"]["user"]["name"], "Dana");
    let fields = json!({ "title": "Raft", "count": 2, "double": 4 });
    assert_eq!(things(&stage, &list).await[0]["fields"], fields);

    // One removed it, the other went on writing. The writing is worth more.
    let remove = json!([{ "remove": { "kind": "thing", "id": "t" } }]);
    stage
        .ok(
            &stage.dana,
            "merge",
            merge(late["rev"].clone(), remove.clone()),
        )
        .await;
    stage
        .ok(&stage.dana, "merge", merge(late["rev"].clone(), remove))
        .await;
    assert!(things(&stage, &list).await.is_empty());
    let edit = merge(late["rev"].clone(), patch(json!({ "title": "Canoe" })));
    stage.ok(&stage.dana, "merge", edit).await;
    assert_eq!(
        things(&stage, &list).await[0]["fields"],
        json!({ "title": "Canoe", "count": 2, "double": 4 })
    );
}

/// The two example drivers, used through the front door.
#[tokio::test(flavor = "multi_thread")]
async fn the_examples_work() {
    let stage = Stage::new().await;
    let at = stage.make("/", "launch", "example_calendar").await;
    let start = stage.now();
    let event = json!({ "title": "Launch call", "start": start, "end": start + 60_000 });
    let made = stage
        .ok(&stage.dana, "call", call(&at, "add", Value::Null, event))
        .await;
    let id = &made["reply"]["id"];
    let to = json!({ "start": start + 60_000 });
    stage
        .ok(&stage.dana, "call", call(&at, "move", id.clone(), to))
        .await;
    let record = format!("{at}#event/{}", id.as_str().unwrap());
    let found = stage
        .ok(&stage.dana, "get_record", json!({ "ref": record }))
        .await;
    assert_eq!(found["record"]["fields"]["end"], start + 120_000);

    // On disk it is a file. Editing that is editing the event.
    let file = stage
        .ok(&stage.dana, "read", json!({ "ref": record }))
        .await;
    assert!(file["name"].as_str().unwrap().ends_with(".ics"), "{file}");
    let text = file["text"]
        .as_str()
        .unwrap()
        .replace("Launch call", "Launch party");
    stage
        .ok(&stage.dana, "write", json!({ "ref": record, "text": text }))
        .await;
    let found = stage
        .ok(&stage.dana, "get_record", json!({ "ref": record }))
        .await;
    assert_eq!(found["record"]["fields"]["title"], "Launch party");
    let status = stage
        .ok(&stage.dana, "get_status", json!({ "ref": at }))
        .await;
    assert_eq!(status["stats"][0]["count"], 1);

    let new = json!({ "in": "/", "name": "shopping.note", "text": "Milk\n" });
    let made = stage.ok(&stage.dana, "create", new).await;
    assert_eq!(made["entry"]["kind"], "example_note");
    let at = made["entry"]["ref"].as_str().unwrap();
    let line = call(at, "append", Value::Null, json!({ "line": "Bread" }));
    stage.ok(&stage.dana, "call", line).await;
    let read = stage.ok(&stage.dana, "read", json!({ "ref": at })).await;
    assert_eq!(read["text"], "Milk\nBread\n");
}

/// What the driver works out is added on the way out, and is nowhere else.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_worked_out_is_only_shown() {
    let (stage, list) = list().await;
    let add = call(
        &list,
        "add",
        Value::Null,
        json!({ "title": "x", "count": 21 }),
    );
    stage.ok(&stage.dana, "call", add).await;
    let expected = json!({ "title": "x", "count": 21, "double": 42 });
    assert_eq!(things(&stage, &list).await[0]["fields"], expected);
    let put =
        json!([{ "put": { "kind": "thing", "id": "a", "fields": { "title": "a", "double": 1 } } }]);
    let merge = json!({ "ref": list, "base": 0, "changes": put });
    let answer = stage.run(&stage.dana, "merge", merge).await;
    assert!(
        matches!(&answer, Err(Error::BadInput { field, .. }) if field == "double"),
        "{answer:?}"
    );
    let only = json!([{ "none": [{ "field": "double", "is": "equal", "value": 42 }] }]);
    let query = json!({ "ref": list, "query": { "kind": "thing", "only": only } });
    let answer = stage.run(&stage.dana, "query", query).await;
    assert!(
        matches!(&answer, Err(Error::BadInput { field, .. }) if field == "double"),
        "{answer:?}"
    );
}

/// Everybody sees a vote, and with Read each may change their own.
#[tokio::test(flavor = "multi_thread")]
async fn a_vote_is_for_whoever_it_is_of() {
    let (stage, list) = list().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    for user in ["sam", "lee"] {
        stage.share(&list, user, "read").await;
    }
    let merge = |change: Value| json!({ "ref": list, "base": 0, "changes": [change] });
    let put = |id: &str, by: &nbk_core::Caller| {
        merge(
            json!({ "put": { "kind": "vote", "id": id, "fields": { "by": by.user, "yes": true } } }),
        )
    };
    let patch = |id: &str, fields: Value| {
        merge(json!({ "patch": { "kind": "vote", "id": id, "fields": fields } }))
    };
    let remove = |id: &str| merge(json!({ "remove": { "kind": "vote", "id": id } }));
    stage.ok(&sam, "merge", put("s", &sam)).await;
    stage.ok(&lee, "merge", put("l", &lee)).await;
    stage
        .ok(&sam, "merge", patch("s", json!({ "yes": false })))
        .await;
    let no = Err(Error::NoAccess {
        needs: Level::Write,
    });
    for (what, change) in [
        ("for somebody else", put("x", &lee)),
        ("somebody else's", patch("l", json!({ "yes": false }))),
        ("taking it over", put("l", &sam)),
        ("giving it away", patch("s", json!({ "by": lee.user }))),
        ("removing it", remove("l")),
    ] {
        assert_eq!(stage.run(&sam, "merge", change).await, no, "{what}");
    }
    stage.ok(&sam, "merge", remove("s")).await;
    let votes = json!({ "ref": list, "query": { "kind": "vote" } });
    let left = stage.ok(&stage.dana, "query", votes).await;
    assert_eq!(left["items"].as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_adds_what_follows_from_a_device() {
    let (stage, list) = list().await;
    let put = json!([{ "put": { "kind": "thing", "id": "p", "fields": { "title": "a pair" } } }]);
    stage
        .ok(
            &stage.dana,
            "merge",
            json!({ "ref": list, "base": 0, "changes": put }),
        )
        .await;
    assert_eq!(things(&stage, &list).await.len(), 2);
}

/// Attaching a file from the tree is naming it. It has to be one you can open.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_in_the_tree_can_be_attached() {
    let (stage, list) = list().await;
    let sam = stage.person("Sam").await;
    stage.share(&list, "sam", "write").await;
    let new = |name: &str| json!({ "in": "/", "name": name, "text": name });
    stage.ok(&stage.dana, "create", new("open.txt")).await;
    stage.ok(&stage.dana, "create", new("closed.txt")).await;
    stage.share("/open.txt", "sam", "read").await;
    let add = |at: &str| {
        call(
            &list,
            "add",
            Value::Null,
            json!({ "title": "a", "file": at }),
        )
    };
    let made = stage.ok(&sam, "call", add("/open.txt")).await;
    let closed = stage.run(&sam, "call", add("/closed.txt")).await;
    assert_eq!(closed, Err(Error::NoAccess { needs: Level::Read }));
    let blob = things(&stage, &list).await[0]["fields"]["file"].clone();
    let record = format!("{list}#thing/{}", made["reply"].as_str().unwrap());
    let read = stage
        .ok(&stage.dana, "read", json!({ "ref": record, "blob": blob }))
        .await;
    assert_eq!(read["text"], "open.txt");
}

/// A link leads to a file in a repository or an archive as well, and what is at
/// its end has to be found without having looked into the folder before.
#[tokio::test(flavor = "multi_thread")]
async fn something_a_driver_lists_can_be_asked_for() {
    let (stage, list) = list().await;
    let get = async |at: &str| stage.run(&stage.dana, "get", json!({ "ref": at })).await;
    // On the third page of its folder, by path and by ref.
    let found = get("/things/old/years/2345.txt").await.unwrap();
    assert_eq!(found["ref"], format!("{list}/old/years/2345.txt"));
    assert_eq!(
        (&found["name"], &found["kind"], &found["level"]),
        (&json!("2345.txt"), &json!("file"), &json!("admin"))
    );
    let above = found["above"].as_array().unwrap().iter();
    let above: Vec<_> = above.map(|one| one["name"].as_str().unwrap()).collect();
    assert_eq!(above[above.len() - 3..], ["things", "old", "years"]);
    let folder = get(&format!("{list}/old/years")).await.unwrap();
    assert_eq!(folder["holds_nodes"], true);
    // What a list says about it is the same.
    let years = stage
        .ok(&stage.dana, "list", json!({ "ref": format!("{list}/old") }))
        .await;
    assert_eq!(years["items"][0], folder);

    for missing in [
        "/things/old/years/9999.txt",
        "/things/new",
        "/things/old/years/2345.txt/a",
    ] {
        let no = get(missing).await.unwrap_err();
        assert!(matches!(no, Error::NotFound { .. }), "{missing}: {no}");
    }
    let sam = stage.person("Sam").await;
    let closed = stage
        .run(&sam, "get", json!({ "ref": format!("{list}/old") }))
        .await;
    assert_eq!(closed, Err(Error::NoAccess { needs: Level::Read }));
}
