//! Bytes that go with a record, and records as they were.

use crate::stage::Stage;
use nbk_core::{Caller, Core, Error, Level, Op};
use nbk_driver::{Value, json};
use std::io::Read;

async fn upload(stage: &Stage, who: &Caller, bytes: &'static [u8]) -> Value {
    let op = Op::parse("upload", json!({})).unwrap();
    let answer = stage.tree.send(who, op.into(), Box::new(bytes)).await;
    serde_json::to_value(answer.unwrap()).unwrap()["id"].clone()
}

async fn open(stage: &Stage, who: &Caller, read: Value) -> nbk_core::Result<Vec<u8>> {
    let Op::Read(read) = Op::parse("read", read).unwrap() else {
        unreachable!()
    };
    let whole = read.from.is_none() && read.to.is_none();
    let (contents, mut bytes) = stage.tree.open(who, read).await?;
    let mut all = Vec::new();
    bytes.read_to_end(&mut all).unwrap();
    // A door has to say how much there will be before it sends any of it.
    assert_eq!(contents.bytes, Some(all.len() as u64));
    let size = contents.blob.map(|blob| blob.bytes);
    assert!(size == Some(all.len() as u64) || !whole);
    Ok(all)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_attachment_is_read_through_what_it_goes_with() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    stage.share("/list", "sam", "read").await;
    let blob = upload(&stage, &stage.dana, b"0123456789").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "a", "file": blob } });
    let made = stage.ok(&stage.dana, "call", add).await;
    let id = made["reply"].as_str().unwrap().to_owned();
    let record = format!("{list}#thing/{id}");

    let part =
        |from: Value, to: Value| json!({ "ref": record, "blob": blob, "from": from, "to": to });
    for (from, to, then) in [
        (json!(null), json!(null), &b"0123456789"[..]),
        (json!(3), json!(6), b"345"),
        (json!(8), json!(null), b"89"),
        (json!(null), json!(2), b"01"),
        (json!(8), json!(99), b"89"),
        (json!(10), json!(null), b""),
        (json!(99), json!(null), b""),
    ] {
        let read = open(&stage, &sam, part(from.clone(), to.clone())).await;
        assert_eq!(read.unwrap(), then, "{from} to {to}");
    }

    // Knowing the hash is not enough, whoever asks and wherever they ask.
    let no = Err(Error::NoAccess { needs: Level::Read });
    assert_eq!(open(&stage, &lee, part(json!(null), json!(null))).await, no);
    let secret = json!({ "in": "/", "name": "secret.txt", "text": "the secret" });
    let secret = stage.ok(&stage.dana, "create", secret).await["entry"]["ref"].clone();
    let hash = stage
        .ok(&stage.dana, "read", json!({ "ref": secret }))
        .await["blob"]["id"]
        .clone();
    for at in [
        json!(record),
        json!(list),
        json!("/avatars/sam"),
        json!(format!("{list}/{id}")),
    ] {
        let ask = json!({ "ref": at, "blob": hash });
        let answer = open(&stage, &sam, ask).await;
        assert!(
            matches!(answer, Err(Error::NotFound { .. })),
            "{at}: {answer:?}"
        );
    }
    let ask = json!({ "ref": secret, "blob": hash });
    assert_eq!(open(&stage, &sam, ask.clone()).await, no);
    assert_eq!(
        open(&stage, &stage.dana, ask.clone()).await.unwrap(),
        b"the secret"
    );
    // A comment on the file changes nothing about that.
    let talk = json!({ "ref": secret, "text": "hm" });
    stage.ok(&stage.dana, "comment", talk).await;
    let write = json!({ "ref": secret, "text": "another" });
    stage.ok(&stage.dana, "write", write).await;
    assert_eq!(open(&stage, &stage.dana, ask).await.unwrap(), b"the secret");

    // Once it is taken off, only the earlier version has it.
    let rev = stage
        .ok(&stage.dana, "get_record", json!({ "ref": record }))
        .await["rev"]
        .clone();
    let take = json!({ "ref": list, "base": rev, "changes": [
        { "patch": { "kind": "thing", "id": id, "fields": { "file": null } } }
    ] });
    stage.ok(&stage.dana, "merge", take).await;
    let now = open(&stage, &sam, part(json!(null), json!(null))).await;
    assert!(matches!(now, Err(Error::NotFound { .. })), "{now:?}");
    let then = json!({ "ref": record, "blob": blob, "rev": rev });
    assert_eq!(
        open(&stage, &stage.dana, then.clone()).await.unwrap(),
        b"0123456789"
    );
    // Dana took it off for a reason, so nobody else gets it that way.
    let sams = open(&stage, &sam, then).await;
    assert!(matches!(sams, Err(Error::NotFound { .. })), "{sams:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_record_can_be_read_as_it_was() {
    let stage = Stage::new().await;
    let at = stage.make("/", "launch", "example_calendar").await;
    let start = stage.now();
    let event = json!({ "title": "Launch call", "start": start, "end": start + 60_000 });
    let add = json!({ "ref": at, "action": "add", "input": event });
    let made = stage.ok(&stage.dana, "call", add).await;
    let id = made["reply"]["id"].as_str().unwrap();
    let record = format!("{at}#event/{id}");
    let first = made["rev"].as_i64().unwrap();
    let change = |fields: Value| {
        json!({ "ref": at, "base": first, "changes": [
            { "patch": { "kind": "event", "id": id, "fields": fields } }
        ] })
    };
    let second = change(json!({ "title": "Launch party" }));
    let second = stage.ok(&stage.dana, "merge", second).await["rev"].clone();
    let gone = json!({ "ref": at, "base": second, "changes": [
        { "remove": { "kind": "event", "id": id } }
    ] });
    let third = stage.ok(&stage.dana, "merge", gone).await["rev"].clone();

    let read = async |rev: Value| {
        let read = json!({ "ref": record, "rev": rev });
        let file = stage.run(&stage.dana, "read", read).await?;
        assert!(file["name"].as_str().unwrap().ends_with(".ics"));
        nbk_core::Result::Ok(file["text"].as_str().unwrap().to_owned())
    };
    assert!(read(json!(first)).await.unwrap().contains("Launch call"));
    assert!(read(second).await.unwrap().contains("Launch party"));
    for none in [json!(first - 1), third, json!(null)] {
        let answer = read(none.clone()).await;
        assert!(
            matches!(answer, Err(Error::NotFound { .. })),
            "{none}: {answer:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_something_does_not_show_what_its_records_were() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "closed", "folder").await;
    stage.make("/", "work", "folder").await;
    stage.share("/work", "sam", "write").await;
    let list = stage.make("/closed", "list", "list").await;
    let blob = upload(&stage, &stage.dana, b"the secret").await;
    let add = json!({ "ref": list, "action": "add",
        "input": { "title": "let Lee go", "file": blob } });
    let made = stage.ok(&stage.dana, "call", add).await;
    let id = made["reply"].as_str().unwrap().to_owned();
    let change = |base: &Value, title: &str| {
        json!({ "ref": list, "base": base, "changes": [
            { "patch": { "kind": "thing", "id": id, "fields": { "title": title, "file": null } } }
        ] })
    };
    let first = made["rev"].clone();
    let harmless = stage
        .ok(&stage.dana, "merge", change(&first, "a party"))
        .await;
    let to = json!({ "ref": list, "to": "/work" });
    stage.ok(&stage.dana, "move", to).await;
    let late = stage
        .ok(&sam, "merge", change(&harmless["rev"], "a late party"))
        .await;

    let record = format!("{list}#thing/{id}");
    let read = async |who: &Caller, rev: &Value, blob: &Value| {
        open(
            &stage,
            who,
            json!({ "ref": record, "rev": rev, "blob": blob }),
        )
        .await
    };
    let none = Value::Null;
    for (who, rev, blob, may) in [
        (&stage.dana, &first, &blob, true),
        (&stage.dana, &first, &none, true),
        (&sam, &first, &none, false),
        (&sam, &first, &blob, false),
        // As it was when it came, and until Sam changed it.
        (&sam, &harmless["rev"], &none, true),
        (&sam, &harmless["rev"], &blob, false),
        (&sam, &late["rev"], &none, true),
    ] {
        match read(who, rev, blob).await {
            // A list has no files for its records. It says so after it found one.
            Ok(_) | Err(Error::Unsupported { .. }) => assert!(may, "{rev} {blob} was given"),
            Err(Error::NotFound { .. }) => assert!(!may, "{rev} {blob} was not found"),
            Err(e) => panic!("{rev} {blob}: {e}"),
        }
    }
}

/// Somebody takes something out of a record because it is not for everybody.
/// Asking for how it was must not bring it back, also not for an Admin.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_taken_out_of_a_record_stays_out() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let at = stage.make("/", "launch", "example_calendar").await;
    stage.share("/launch", "sam", "write").await;
    stage.share("/launch", "lee", "read").await;
    let start = stage.now();
    let event = json!({ "title": "okapi lawyer", "start": start, "end": start + 60_000 });
    let add = json!({ "ref": at, "action": "add", "input": event });
    let made = stage.ok(&sam, "call", add).await;
    let id = made["reply"]["id"].as_str().unwrap().to_owned();
    let change = |base: &Value, title: &str| {
        json!({ "ref": at, "base": base, "changes": [
            { "patch": { "kind": "event", "id": id, "fields": { "title": title } } }
        ] })
    };
    let first = made["rev"].clone();
    let busy = stage.ok(&sam, "merge", change(&first, "Busy")).await["rev"].clone();
    let last = stage.ok(&stage.dana, "merge", change(&busy, "Lunch")).await["rev"].clone();

    let record = format!("{at}#event/{id}");
    let read = async |who: &Caller, rev: &Value| {
        let ask = json!({ "ref": record, "rev": rev });
        let file = stage.run(who, "read", ask).await;
        file.map(|file| file["text"].as_str().unwrap().to_owned())
    };
    for (name, who) in [("Lee", &lee), ("an Admin", &stage.dana)] {
        for rev in 0..=last.as_i64().unwrap() {
            if let Ok(text) = read(who, &json!(rev)).await {
                assert!(!text.contains("okapi"), "{name} got revision {rev}");
            }
        }
        assert!(read(who, &last).await.unwrap().contains("Lunch"));
    }
    // Whoever wrote it knows it, and so does whoever put something else there.
    assert!(read(&sam, &first).await.unwrap().contains("okapi"));
    assert!(read(&stage.dana, &busy).await.unwrap().contains("Busy"));
    let lees = read(&lee, &busy).await;
    assert!(matches!(lees, Err(Error::NotFound { .. })), "{lees:?}");
}
