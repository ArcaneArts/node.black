//! Making, naming, moving and reading.

use crate::stage::Stage;
use nbk_core::{Core, Error, Op, op};
use nbk_driver::{Value, json};
use std::io::Read;

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_listed_page_by_page() {
    let stage = Stage::new().await;
    stage.make("/", "many", "folder").await;
    for n in 0..25 {
        stage.make("/many", &format!("{n:02}"), "file").await;
    }
    let (mut names, mut after) = (Vec::new(), Value::Null);
    loop {
        let ask = json!({ "ref": "/many", "limit": 10, "after": after });
        let page = stage.ok(&stage.dana, "list", ask).await;
        let items = page["items"].as_array().unwrap();
        names.extend(
            items
                .iter()
                .map(|it| it["name"].as_str().unwrap().to_owned()),
        );
        after = page["next"].clone();
        if after.is_null() {
            break;
        }
    }
    let expected: Vec<_> = (0..25).map(|n| format!("{n:02}")).collect();
    assert_eq!(names, expected);
}

/// Something that is older than this place, such as a photo from another service.
#[tokio::test(flavor = "multi_thread")]
async fn what_comes_from_elsewhere_keeps_its_day() {
    let stage = Stage::new().await;
    let dana = &stage.dana;
    let long_ago = 1_200_000_000_000_i64;
    let new =
        |name: &str, dated: i64| json!({ "in": "/", "name": name, "text": "x", "dated": dated });
    let made = stage.ok(dana, "create", new("old.txt", long_ago)).await;
    let entry = &made["entry"];
    assert_eq!(
        (&entry["made"], &entry["changed"]),
        (&json!(long_ago), &json!(long_ago))
    );
    // Its history does not pretend, and says who it was.
    let history = json!({ "ref": "/old.txt" });
    let history = stage.ok(dana, "history", history).await;
    assert_eq!(history["items"][0]["at"], stage.now());
    assert_eq!(history["items"][0]["who"]["user"]["name"], "Dana");
    // A change is one of today.
    let write = json!({ "ref": "/old.txt", "text": "y" });
    let written = stage.ok(dana, "write", write).await;
    assert_eq!(written["changed"], stage.now());
    assert_eq!(written["made"], long_ago);
    // Nothing is from a time to come, or from before there were days.
    let ahead = new("ahead.txt", stage.now() + 1_000_000);
    let ahead = stage.ok(dana, "create", ahead).await;
    assert_eq!(ahead["entry"]["changed"], stage.now());
    let before = stage.ok(dana, "create", new("before.txt", i64::MIN)).await;
    assert_eq!(before["entry"]["changed"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_is_used_once_and_makes_sense() {
    let stage = Stage::new().await;
    let new =
        |name: &str, rename| json!({ "in": "/", "name": name, "rename": rename, "text": "x" });
    stage
        .ok(&stage.dana, "create", new("plan.txt", false))
        .await;
    let taken = Err(Error::Taken {
        name: "plan.txt".into(),
    });
    assert_eq!(
        stage
            .run(&stage.dana, "create", new("plan.txt", false))
            .await,
        taken
    );
    let made = stage.ok(&stage.dana, "create", new("plan.txt", true)).await;
    assert_eq!(made["entry"]["name"], "plan 2.txt");
    let onto = json!({ "ref": "/plan 2.txt", "name": "plan.txt" });
    assert_eq!(stage.run(&stage.dana, "move", onto).await, taken);
    for name in ["", "a/b", "..", &"x".repeat(256)] {
        let answer = stage.run(&stage.dana, "create", new(name, false)).await;
        assert!(
            matches!(answer, Err(Error::BadInput { .. })),
            "{name:?}: {answer:?}"
        );
    }
    // On a Mac these would be one file.
    let shout = stage
        .run(&stage.dana, "create", new("PLAN.txt", false))
        .await;
    assert_eq!(shout, taken);
    let found = stage
        .ok(&stage.dana, "get", json!({ "ref": "/PLAN.TXT" }))
        .await;
    assert_eq!(found["name"], "plan.txt");
    let long = "ä".repeat(127);
    stage.ok(&stage.dana, "create", new(&long, false)).await;
    let found = stage
        .ok(&stage.dana, "get", json!({ "ref": format!("/{long}") }))
        .await;
    assert_eq!(found["name"], long);
}

/// A device makes nodes without a connection, and knows contents by their hash.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_brings_its_own_ids_and_knows_hashes() {
    let stage = Stage::new().await;
    let new = |id: &str, name: &str| json!({ "in": "/", "id": id, "name": name, "text": "hello" });
    let made = stage
        .ok(&stage.dana, "create", new("from-a-phone-number-1", "a.txt"))
        .await;
    assert_eq!(made["entry"]["ref"], "node:from-a-phone-number-1");
    let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    assert_eq!(made["entry"]["hash"], hash);
    let list = stage.ok(&stage.dana, "list", json!({ "ref": "/" })).await;
    let file = list["items"].as_array().unwrap().iter();
    let file = file.clone().find(|one| one["name"] == "a.txt").unwrap();
    assert_eq!(file["hash"], hash);
    let again = stage
        .run(&stage.dana, "create", new("from-a-phone-number-1", "b.txt"))
        .await;
    assert!(matches!(again, Err(Error::Refused { .. })), "{again:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_where_it_cannot_be() {
    let stage = Stage::new().await;
    stage.make("/", "a", "folder").await;
    stage.make("/a", "b", "folder").await;
    stage.make("/", "note.txt", "text").await;
    for (what, to) in [
        ("/a", "/a"),
        ("/a", "/a/b"),
        ("/a", "/note.txt"),
        ("/a", "/avatars"),
        ("/", "/a"),
        ("/avatars", "/a"),
        ("/avatars/dana", "/a"),
    ] {
        let answer = stage
            .run(&stage.dana, "move", json!({ "ref": what, "to": to }))
            .await;
        assert!(
            matches!(answer, Err(Error::Refused { .. })),
            "{what} to {to}: {answer:?}"
        );
    }
    let new = json!({ "in": "/avatars", "name": "x", "kind": "folder" });
    let answer = stage.run(&stage.dana, "create", new).await;
    assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
    let new = json!({ "in": "/", "name": "x", "kind": "person" });
    let answer = stage.run(&stage.dana, "create", new).await;
    assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
}

/// Two folders move into each other at the same moment. If both could, neither
/// would be in the tree any more.
#[tokio::test(flavor = "multi_thread")]
async fn two_folders_cannot_swallow_each_other() {
    let stage = Stage::new().await;
    for round in 0..10 {
        let (a, b) = (format!("a{round}"), format!("b{round}"));
        stage.make("/", &a, "folder").await;
        stage.make("/", &b, "folder").await;
        let into =
            |what: &str, to: &str| json!({ "ref": format!("/{what}"), "to": format!("/{to}") });
        let (one, two) = tokio::join!(
            stage.run(&stage.dana, "move", into(&a, &b)),
            stage.run(&stage.dana, "move", into(&b, &a))
        );
        assert!(one.is_ok() != two.is_ok(), "{one:?} {two:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn contents_come_and_go_as_they_are() {
    let stage = Stage::new().await;
    let bytes: Vec<u8> = (0..3_000_000_u32).map(|n| (n * 7 % 251) as u8).collect();
    let new = Op::parse("create", json!({ "in": "/", "name": "film.bin" })).unwrap();
    let from = Box::new(std::io::Cursor::new(bytes.clone()));
    let made = stage
        .tree
        .send(&stage.dana, new.into(), from)
        .await
        .unwrap();
    let made = serde_json::to_value(made).unwrap();
    assert_eq!(
        (&made["entry"]["kind"], &made["entry"]["bytes"]),
        (&json!("file"), &json!(3_000_000))
    );

    let read = |more: Value| {
        let mut input = json!({ "ref": "/film.bin" });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        serde_json::from_value::<op::Read>(input).unwrap()
    };
    let part = read(json!({ "from": 1_000_000, "to": 1_000_100 }));
    let (about, mut from) = stage.tree.open(&stage.dana, part).await.unwrap();
    let mut got = Vec::new();
    from.read_to_end(&mut got).unwrap();
    assert_eq!(
        (about.bytes, got.as_slice()),
        (Some(100), &bytes[1_000_000..1_000_100])
    );

    let first = made["entry"]["rev"].clone();
    let write = |text: &str, base: Value| json!({ "ref": "/film.bin", "text": text, "base": base });
    let second = stage
        .ok(&stage.dana, "write", write("short", first.clone()))
        .await;
    let stale = stage
        .run(&stage.dana, "write", write("late", first.clone()))
        .await;
    let current = second["rev"].as_i64();
    assert!(
        matches!(&stale, Err(Error::Conflict { current: c, .. }) if *c == current),
        "{stale:?}"
    );
    let now = stage
        .ok(&stage.dana, "read", json!({ "ref": "/film.bin" }))
        .await;
    assert_eq!(now["text"], "short");
    let old = read(json!({ "rev": first }));
    let (about, mut from) = stage.tree.open(&stage.dana, old).await.unwrap();
    got.clear();
    from.read_to_end(&mut got).unwrap();
    assert!(
        got == bytes && about.bytes == Some(3_000_000),
        "the first version is different"
    );
}

/// A client that never heard back sends the same request again.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_request_twice_is_done_once() {
    let stage = Stage::new().await;
    let lee = stage.person("Lee").await;
    let list = stage.make("/", "list", "list").await;
    let send = |who: &nbk_core::Caller, title: &str| {
        let input = json!({ "ref": list, "action": "add", "input": { "title": title } });
        let op = Op::parse("call", input).unwrap();
        let request = nbk_core::Request {
            op,
            id: Some("r1".into()),
        };
        let (tree, who) = (stage.tree.clone(), who.clone());
        async move { serde_json::to_value(tree.run(&who, request).await.unwrap()).unwrap() }
    };
    let first = send(&stage.dana, "once").await;
    let again = send(&stage.dana, "once").await;
    assert_eq!(first["reply"], again["reply"]);
    // Somebody else may have picked the same ID, and gets their own answer.
    stage.share(&list, "lee", "write").await;
    let other = send(&lee, "twice").await;
    assert_ne!(other["reply"], first["reply"]);
    let count = json!({ "ref": list, "query": { "kind": "thing" } });
    assert_eq!(stage.ok(&stage.dana, "tally", count).await[0]["count"], 2);
}

/// A device picks the ID of what it makes. If the answer gets lost, it asks again
/// with the same request, and must hear that it worked.
#[tokio::test(flavor = "multi_thread")]
async fn making_something_twice_with_one_request_makes_one() {
    let stage = Stage::new().await;
    let lee = stage.person("Lee").await;
    stage.make("/", "work", "folder").await;
    stage.share("/work", "lee", "write").await;
    let send = |who: &nbk_core::Caller, request: &str, name: &str| {
        let id = "a-file-of-a-device";
        let input = json!({ "in": "/work", "id": id, "name": name, "text": "hi" });
        let request = nbk_core::Request {
            op: Op::parse("create", input).unwrap(),
            id: Some(request.into()),
        };
        let (tree, who) = (stage.tree.clone(), who.clone());
        async move {
            let made = tree.run(&who, request).await?;
            nbk_core::Result::Ok(serde_json::to_value(made).unwrap())
        }
    };
    let first = send(&stage.dana, "r1", "a.txt").await.unwrap();
    // Somebody can have done something with it before the second try.
    let rename = json!({ "ref": "/work/a.txt", "name": "b.txt" });
    stage.ok(&lee, "move", rename).await;
    let again = send(&stage.dana, "r1", "a.txt").await.unwrap();
    assert_eq!(first["entry"]["ref"], again["entry"]["ref"]);
    assert_eq!(again["entry"]["name"], "b.txt");
    let list = stage.ok(&lee, "list", json!({ "ref": "/work" })).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    // Another request with that ID is about something else, and so is the same
    // one from somebody else.
    for (who, request) in [(&stage.dana, "r2"), (&lee, "r1")] {
        let no = send(who, request, "c.txt").await.unwrap_err();
        assert!(matches!(no, nbk_core::Error::Refused { .. }), "{no}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn everything_is_there_after_a_restart() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    stage.share("/work", "sam", "write").await;
    stage
        .ok(
            &sam,
            "create",
            json!({ "in": "/work", "name": "a.txt", "text": "hi" }),
        )
        .await;
    let limit = json!({ "ref": "/work", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    let stage = stage.again();
    assert!(!stage.tree.is_new());
    let read = stage
        .ok(&sam, "read", json!({ "ref": "/work/a.txt" }))
        .await;
    assert_eq!(read["text"], "hi");
    let entry = stage.ok(&sam, "get", json!({ "ref": "/work" })).await;
    assert_eq!(
        (&entry["limited"], &entry["level"]),
        (&json!(true), &json!("write"))
    );
}

/// The line of the history has a button for this.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_version_can_be_brought_back() {
    let stage = Stage::new().await;
    let (dana, sam) = (stage.dana.clone(), stage.person("Sam").await);
    let make = |name: &str, text: &str| json!({ "in": "/", "name": name, "text": text });
    let first = stage.ok(&dana, "create", make("prices", "first")).await;
    let closed = stage
        .ok(&dana, "create", make("closed", "nobody else"))
        .await;
    stage.share("/prices", "sam", "write").await;
    let write = |text: &str| json!({ "ref": "/prices", "text": text });
    stage.ok(&dana, "write", write("second")).await;
    let blob_of = async |at: &str, rev: &Value| {
        let read = json!({ "ref": at, "rev": rev });
        stage.ok(&dana, "read", read).await["blob"]["id"].clone()
    };
    let old = blob_of("/prices", &first["entry"]["rev"]).await;
    // Somebody else did not upload it, and may still take it back.
    let back = stage
        .ok(&sam, "write", json!({ "ref": "/prices", "blob": old }))
        .await;
    assert_ne!(back["rev"], first["entry"]["rev"]);
    let now = stage.ok(&sam, "read", json!({ "ref": "/prices" })).await;
    assert_eq!(now["text"], "first");
    // What is not a version of this file has to be uploaded, whoever knows its
    // hash.
    let other = blob_of("/closed", &closed["entry"]["rev"]).await;
    let no = stage
        .run(&sam, "write", json!({ "ref": "/prices", "blob": other }))
        .await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
    let new = json!({ "in": "/", "name": "copy", "blob": old });
    let no = stage.run(&dana, "create", new).await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
}
