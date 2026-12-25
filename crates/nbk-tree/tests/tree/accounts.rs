//! Avatars, and everything that acts as one.

use crate::stage::{Stage, browser, enter};
use nbk_core::op::Write;
use nbk_core::{Accounts, Caller, Core, Error, Level, UserState, WayIn};
use nbk_driver::{Value, json};
use std::time::Duration;

#[tokio::test(flavor = "multi_thread")]
async fn a_key_has_only_what_was_picked() {
    let stage = Stage::new().await;
    stage.make("/", "work", "folder").await;
    stage.make("/work", "deep", "folder").await;
    stage.make("/", "legal", "folder").await;
    let all = |level| stage.key(&stage.dana, level, None);
    let write = all("write").await;
    assert_eq!(
        stage.level(&write, "/legal").await.as_deref(),
        Some("write")
    );
    let share = json!({ "ref": "/work", "user": "dana", "level": "read" });
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&write, "share", share).await, no);
    let read = all("read").await;
    assert_eq!(stage.level(&read, "/legal").await.as_deref(), Some("read"));

    let some = stage.key(&stage.dana, "write", Some(&["/work"])).await;
    assert_eq!(
        stage.level(&some, "/work/deep").await.as_deref(),
        Some("write")
    );
    assert_eq!(stage.level(&some, "/legal").await, None);
    assert_eq!(stage.level(&some, "/").await, None);
    assert_eq!(stage.level(&some, "/avatars/dana").await, None);
    // And it makes nobody who could do more.
    for key in [&read, &some] {
        let new = stage.run(key, "add_avatar", json!({ "name": "New" })).await;
        assert!(matches!(new, Err(Error::NoAccess { .. })), "{new:?}");
    }
}

/// What comes over MCP is the avatar. There is nothing less that somebody could
/// choose, and history does not tell the two apart.
#[tokio::test(flavor = "multi_thread")]
async fn over_mcp_an_ai_can_do_what_the_avatar_can() {
    let stage = Stage::new().await;
    stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    let ai = stage.ai(&stage.dana, None).await;
    for at in ["/", "/work", "/avatars/dana"] {
        assert_eq!(stage.level(&ai, at).await.as_deref(), Some("admin"), "{at}");
    }
    let share = json!({ "ref": "/work", "user": "sam", "level": "write" });
    stage.ok(&ai, "share", share).await;
    stage.ok(&ai, "add_avatar", json!({ "name": "Bot" })).await;
    let off = json!({ "user": "bot", "on": false });
    stage.ok(&ai, "turn_avatar", off).await;
    let gone = json!({ "user": "bot", "to": "sam" });
    stage.ok(&ai, "remove_avatar", gone).await;
    let history = stage.ok(&ai, "history", json!({ "ref": "/work" })).await;
    let who = &history["items"][0]["who"];
    assert_eq!(
        (&who["user"]["name"], &who["through"]),
        (&json!("Dana"), &Value::Null)
    );
    // Nor does it open what is closed to Dana.
    assert_eq!(stage.level(&ai, "/avatars/sam").await, None);

    for (field, value) in [
        ("level", json!("read")),
        ("level", json!("write")),
        ("only", json!(["/work"])),
    ] {
        let mut new = json!({ "name": "x", "kind": "mcp" });
        new[field] = value;
        let answer = stage.run(&stage.dana, "connect", new).await;
        let Err(Error::BadInput { field: wrong, .. }) = answer else {
            panic!("{answer:?}");
        };
        assert_eq!(wrong, field);
        let mut less = json!({ "id": ai.connection });
        less[field] = json!("read");
        if field == "only" {
            less[field] = json!(["/work"]);
        }
        let answer = stage.run(&stage.dana, "set_connection", less).await;
        assert!(matches!(answer, Err(Error::BadInput { .. })), "{answer:?}");
    }
}

/// Whatever lets somebody in takes a person who just showed who they are. An AI or
/// a script that could connect another one, or make itself a key, could never be cut
/// off.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_makes_more_of_itself() {
    let stage = Stage::new().await;
    stage.person("Sam").await;
    let bot = stage.avatar("Bot").await;
    let ai = stage.ai(&stage.dana, None).await;
    let script = stage.key(&stage.dana, "admin", None).await;
    // Whatever the door says, they never showed anything.
    let fresh = |who: &Caller| Caller {
        proved: Some(Duration::ZERO),
        ..who.clone()
    };
    let late = Caller {
        proved: Some(Duration::from_secs(601)),
        ..stage.dana.clone()
    };
    let never = Caller {
        proved: None,
        ..stage.dana.clone()
    };
    for who in [&fresh(&bot), &fresh(&ai), &fresh(&script), &late, &never] {
        for (id, input) in [
            ("connect", json!({ "name": "x", "kind": "key" })),
            ("connect", json!({ "name": "x", "kind": "mcp" })),
            ("take_way_in", json!({ "way": "mcp" })),
        ] {
            let answer = stage.run(who, id, input).await;
            assert_eq!(answer, Err(Error::Prove), "{id}");
        }
        if who.user != bot.user {
            for (id, input) in [
                ("invite", json!({ "user": "sam" })),
                (
                    "connect",
                    json!({ "user": "bot", "name": "x", "kind": "key" }),
                ),
                (
                    "take_way_in",
                    json!({ "user": "bot", "way": "mcp", "to": "dana" }),
                ),
            ] {
                let answer = stage.run(who, id, input).await;
                assert_eq!(answer, Err(Error::Prove), "{id}");
            }
        }
    }
}

/// The second AI that connects to an avatar takes the place of the first.
#[tokio::test(flavor = "multi_thread")]
async fn there_is_one_mcp_connection() {
    let stage = Stage::new().await;
    let new = json!({ "name": "Claude", "kind": "mcp" });
    let first = stage.ok(&stage.dana, "connect", new.clone()).await;
    let second = stage.ok(&stage.dana, "connect", new).await;
    let key = |made: &Value| made["key"].as_str().unwrap().to_owned();
    let enter = async |key: String| stage.tree.enter(&key, None).await.map(drop);
    assert_eq!(enter(key(&first)).await, Err(Error::CutOff));
    assert_eq!(enter(key(&second)).await, Ok(()));
    // The first cannot come back beside the second.
    let set = |made: &Value, on: bool| json!({ "id": made["connection"]["id"], "on": on });
    let back = stage.run(&stage.dana, "set_connection", set(&first, true));
    assert!(matches!(back.await, Err(Error::Refused { .. })));
    stage
        .ok(&stage.dana, "set_connection", set(&second, false))
        .await;
    stage
        .ok(&stage.dana, "set_connection", set(&first, true))
        .await;
    assert_eq!(enter(key(&first)).await, Ok(()));
    let back = stage.run(&stage.dana, "set_connection", set(&second, true));
    assert!(matches!(back.await, Err(Error::Refused { .. })));
    // Keys for scripts are not part of this.
    let users = stage.ok(&stage.dana, "avatars", json!({})).await;
    let dana = &users["items"][0];
    assert_eq!(
        (&dana["person"], &dana["mcp"]),
        (&json!(true), &json!(true))
    );
}

/// Anybody can make an avatar for an AI of theirs, with less than they have.
/// Letting people in is for whoever manages avatars.
#[tokio::test(flavor = "multi_thread")]
async fn anybody_makes_an_avatar_and_not_everybody_lets_people_in() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let lee = stage.person("Lee").await;
    stage
        .ok(&sam, "add_avatar", json!({ "name": "Helper" }))
        .await;
    let helper = stage.ai(&sam, Some("helper")).await;
    assert_eq!(
        stage.level(&helper, "/avatars/helper").await.as_deref(),
        Some("admin")
    );
    for (id, input) in [
        (
            "connect",
            json!({ "user": "helper", "name": "x", "kind": "mcp" }),
        ),
        ("take_way_in", json!({ "user": "helper", "way": "mcp" })),
        ("connections", json!({ "user": "helper" })),
    ] {
        let answer = stage.run(&lee, id, input).await;
        assert!(matches!(answer, Err(Error::NoAccess { .. })), "{answer:?}");
    }
    let invite = stage.run(&sam, "invite", json!({ "user": "helper" })).await;
    assert!(matches!(invite, Err(Error::NoAccess { .. })), "{invite:?}");
    // Somebody has to look after it, as long as nobody signs in to it.
    let leave = json!({ "ref": "/avatars/helper", "user": "sam" });
    let answer = stage.run(&sam, "unshare", leave).await;
    assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
}

/// Dana makes an avatar for Rosa, and leaves a key, an AI and access for themselves
/// before Rosa comes. All of it ends when Rosa does.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_made_an_avatar_is_out_when_a_person_arrives() {
    let stage = Stage::new().await;
    let max = stage.person("Max").await;
    let dana = &stage.dana;
    stage
        .ok(dana, "add_avatar", json!({ "name": "Rosa" }))
        .await;
    let ai = stage.ai(dana, Some("rosa")).await;
    let new = json!({ "user": "rosa", "name": "x", "kind": "key" });
    let made = stage.ok(dana, "connect", new).await;
    let key = made["key"].as_str().unwrap();
    stage.tree.enter(key, None).await.unwrap();
    stage.share("/avatars/rosa", "max", "read").await;
    // Further ways to stay: something in the folder that is shared with oneself, and a
    // link for anybody, made with the key.
    stage.make("/avatars/rosa", "plans", "folder").await;
    stage.share("/avatars/rosa/plans", "dana", "admin").await;
    stage.share("/avatars/rosa/plans", "max", "write").await;
    let script = stage.tree.enter(key, None).await.unwrap();
    let link = json!({ "ref": "/avatars/rosa" });
    let link = stage.ok(&script, "make_link", link).await["key"].clone();
    let link = link.as_str().unwrap();
    stage.tree.open_link(link).await.unwrap();
    assert_eq!(
        stage.level(dana, "/avatars/rosa").await.as_deref(),
        Some("admin")
    );
    let watch = serde_json::from_value(json!({})).unwrap();
    let mut watching = stage.tree.watch(&ai, watch).await.unwrap();

    let code = stage.ok(dana, "invite", json!({ "user": "rosa" })).await;
    let rosa = enter(&stage.tree, code["code"].as_str().unwrap()).await;
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::CutOff));
    assert_eq!(stage.run(&ai, "me", json!({})).await, Err(Error::SignedOut));
    while watching.next().await.is_some() {}
    assert_eq!(stage.tree.open_link(link).await, Err(Error::SignedOut));
    assert_eq!(
        stage.level(&rosa, "/avatars/rosa/plans").await.as_deref(),
        Some("admin")
    );
    for who in [dana, &max] {
        assert_eq!(stage.level(who, "/avatars/rosa").await, None);
        assert_eq!(stage.level(who, "/avatars/rosa/plans").await, None);
        for (id, input) in [
            (
                "connect",
                json!({ "user": "rosa", "name": "x", "kind": "mcp" }),
            ),
            ("take_way_in", json!({ "user": "rosa", "way": "person" })),
            (
                "take_way_in",
                json!({ "user": "rosa", "way": "person", "to": "max" }),
            ),
        ] {
            let answer = stage.run(who, id, input).await;
            assert!(matches!(answer, Err(Error::NoAccess { .. })), "{answer:?}");
        }
    }
    // Rosa sees what was there, and can let it back in. Then it is Rosa's own.
    let all = stage.ok(&rosa, "connections", json!({})).await;
    let old = all.as_array().unwrap().iter();
    let mut old = old.filter(|one| one["kind"] == "mcp");
    let old = old.next().unwrap();
    assert_eq!(old["on"], false);
    let on = json!({ "id": old["id"], "on": true });
    let now = stage.ok(&rosa, "set_connection", on).await;
    assert_eq!(now["made_by"]["name"], "Rosa");
    stage.ok(&ai, "me", json!({})).await;
}

/// Sam leaves an avatar with an AI, a key and a link on it, and then somebody else
/// signs in to that one. Sam comes back to nothing.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_here_before_is_out_when_somebody_else_arrives() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let key = |made: &Value| made["key"].as_str().unwrap().to_owned();
    let new = |kind: &str| json!({ "name": "x", "kind": kind });
    let ai = key(&stage.ok(&sam, "connect", new("mcp")).await);
    let script = key(&stage.ok(&sam, "connect", new("key")).await);
    let link = json!({ "ref": "/avatars/sam" });
    let link = key(&stage.ok(&sam, "make_link", link).await);
    stage
        .ok(&sam, "add_avatar", json!({ "name": "Next" }))
        .await;
    let to = json!({ "way": "person", "to": "next" });
    stage.ok(&sam, "take_way_in", to).await;
    // All of it goes on for now, because Sam looks after that one.
    for key in [&ai, &script] {
        stage.tree.enter(key, None).await.unwrap();
    }
    stage.tree.open_link(&link).await.unwrap();

    let code = stage
        .ok(&stage.dana, "invite", json!({ "user": "sam" }))
        .await;
    enter(&stage.tree, code["code"].as_str().unwrap()).await;
    for key in [&ai, &script] {
        assert_eq!(stage.tree.enter(key, None).await, Err(Error::CutOff));
    }
    assert_eq!(stage.tree.open_link(&link).await, Err(Error::SignedOut));
    let next = stage.tree.account("next").await.unwrap();
    let access = json!({ "ref": "/avatars/sam" });
    let seen = stage.run(&stage.dana, "get_access", access).await;
    assert!(!format!("{seen:?}").contains(next.id.as_str()), "{seen:?}");
}

/// Sam works on one avatar together with an AI, and gives the AI one of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_moved_mcp_connection_is_the_other_avatar() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    stage.share("/work", "sam", "write").await;
    let new = json!({ "name": "Claude", "kind": "mcp" });
    let key = stage.ok(&sam, "connect", new).await["key"].clone();
    let key = key.as_str().unwrap();
    let before = stage.tree.enter(key, None).await.unwrap();
    assert_eq!(before.user, sam.user);
    let watch = serde_json::from_value(json!({})).unwrap();
    let mut watching = stage.tree.watch(&before, watch).await.unwrap();

    stage
        .ok(&sam, "add_avatar", json!({ "name": "Helper" }))
        .await;
    // Only to one that Sam looks after, and that has none.
    let to = |to: &str| json!({ "way": "mcp", "to": to });
    let theirs = stage.run(&sam, "take_way_in", to("dana")).await;
    assert!(matches!(theirs, Err(Error::NoAccess { .. })), "{theirs:?}");
    let same = stage.run(&sam, "take_way_in", to("sam")).await;
    assert!(matches!(same, Err(Error::BadInput { .. })), "{same:?}");
    let left = stage.ok(&sam, "take_way_in", to("helper")).await;
    assert_eq!(
        (&left["mcp"], &left["person"]),
        (&json!(false), &json!(true))
    );

    // The same key, and another avatar. What was open as Sam is closed at once.
    while watching.next().await.is_some() {}
    assert_eq!(
        stage.run(&before, "me", json!({})).await,
        Err(Error::SignedOut)
    );
    let after = stage.tree.enter(key, None).await.unwrap();
    assert_ne!(after.user, sam.user);
    assert_eq!(stage.level(&after, "/work").await, None);
    assert_eq!(stage.level(&after, "/avatars/sam").await, None);
    // What stayed behind is only a name, and nobody switches it on again.
    let all = stage.ok(&sam, "connections", json!({})).await;
    let mut all = all.as_array().unwrap().iter();
    assert!(!all.any(|one| one["kind"] == "mcp"));
    let on = json!({ "id": before.connection, "on": true });
    let back = stage.run(&sam, "set_connection", on).await;
    assert!(matches!(back, Err(Error::Refused { .. })), "{back:?}");
    // The other has one now, so a second does not fit.
    stage.ai(&sam, None).await;
    let full = stage.run(&sam, "take_way_in", to("helper")).await;
    assert!(matches!(full, Err(Error::Refused { .. })), "{full:?}");
    let ends = json!({ "user": "helper", "way": "mcp" });
    stage.ok(&sam, "take_way_in", ends.clone()).await;
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::SignedOut));
    // Taken off for good. Nobody lets it back in, as with one that was cut off.
    let all = json!({ "user": "helper" });
    assert_eq!(stage.ok(&sam, "connections", all).await, json!([]));
    let on = json!({ "id": after.connection, "on": true });
    let back = stage.run(&sam, "set_connection", on).await;
    assert!(matches!(back, Err(Error::Refused { .. })), "{back:?}");
    let none = stage.run(&sam, "take_way_in", ends).await;
    assert!(matches!(none, Err(Error::Refused { .. })), "{none:?}");
}

/// Sam signs in to another avatar from now on. The one before is still there, and
/// nothing that was signed in to it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_moves_signs_in_to_the_other_avatar() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let tree = &stage.tree;
    tree.change_way_in(&sam.user, passkey("a", "k1"))
        .await
        .unwrap();
    // Lee is Admin of Sam's folder, which is not being Sam.
    let share = json!({ "ref": "/avatars/sam", "user": "lee", "level": "admin" });
    stage.ok(&sam, "share", share).await;
    let (_, second) = tree.admit(&sam.user, browser()).await.unwrap();
    let script = stage.key(&sam, "write", None).await;
    let watch = serde_json::from_value(json!({})).unwrap();
    let mut watching = tree.watch(&sam, watch).await.unwrap();

    stage
        .ok(&sam, "add_avatar", json!({ "name": "Work" }))
        .await;
    let mine = stage.ai(&sam, Some("work")).await;
    let go = json!({ "way": "person", "to": "work" });
    let left = stage.ok(&sam, "take_way_in", go).await;
    assert_eq!(left["person"], false);
    // Every browser is out, also the one that did it.
    while watching.next().await.is_some() {}
    assert_eq!(
        stage.run(&sam, "me", json!({})).await,
        Err(Error::SignedOut)
    );
    assert_eq!(tree.enter(&second, None).await, Err(Error::CutOff));
    stage.ok(&script, "me", json!({})).await;

    // The same passkey opens the other one, and only that.
    let now = tree.with_way_in("a").await.unwrap();
    assert_eq!(now.handle, "work");
    assert_eq!(tree.way_in(&sam.user).await.unwrap(), WayIn::default());
    let (_, key) = tree.admit(&now.id, browser()).await.unwrap();
    let work = tree.enter(&key, None).await.unwrap();
    // The AI that Sam had connected there is still Sam's, under the new name.
    stage.ok(&mine, "me", json!({})).await;
    // Sam looks after the old one. Lee keeps what is in it, and cannot be Sam.
    let old = json!({ "user": "sam" });
    stage.ok(&work, "connections", old.clone()).await;
    let answer = stage.run(&lee, "connections", old).await;
    assert!(matches!(answer, Err(Error::NoAccess { .. })), "{answer:?}");
    let steal = json!({ "user": "sam", "name": "x", "kind": "mcp" });
    let answer = stage.run(&lee, "connect", steal).await;
    assert!(matches!(answer, Err(Error::NoAccess { .. })), "{answer:?}");
    assert_eq!(
        stage.level(&lee, "/avatars/sam").await.as_deref(),
        Some("write")
    );
    // Whoever is the last Admin cannot walk away from that.
    let go = json!({ "way": "person" });
    let last = stage.run(&stage.dana, "take_way_in", go).await;
    assert!(matches!(last, Err(Error::Refused { .. })), "{last:?}");
}

/// Nobody signs in, and nothing is connected. It is there, and nothing opens it.
#[tokio::test(flavor = "multi_thread")]
async fn an_avatar_without_a_way_in_is_only_a_name() {
    let stage = Stage::new().await;
    stage
        .ok(&stage.dana, "add_avatar", json!({ "name": "Empty" }))
        .await;
    let all = stage
        .ok(&stage.dana, "avatars", json!({ "text": "empty" }))
        .await;
    let empty = &all["items"][0];
    assert_eq!(
        (&empty["person"], &empty["mcp"], &empty["state"]),
        (&json!(false), &json!(false), &json!("new"))
    );
    assert_eq!(empty["connects"][0]["name"], "Dana");
    let ends = json!({ "user": "empty", "way": "person" });
    let none = stage.run(&stage.dana, "take_way_in", ends).await;
    assert!(matches!(none, Err(Error::Refused { .. })), "{none:?}");
    for nothing in ["", "empty"] {
        assert_eq!(stage.tree.enter(nothing, None).await, Err(Error::SignedOut));
        assert_eq!(
            stage.tree.with_way_in(nothing).await.unwrap_err(),
            Error::SignedOut
        );
    }
}

/// Somebody chose for an AI once that it only sees one folder. That cannot be kept,
/// and it must not turn into everything by itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_with_limits_from_before_is_out() {
    let stage = Stage::new().await;
    let new = json!({ "name": "Claude", "kind": "mcp" });
    let made = stage.ok(&stage.dana, "connect", new).await;
    let key = made["key"].as_str().unwrap().to_owned();
    let dana = stage.dana.user.clone();
    let stage = stage.with_a_password(&dana, |account| {
        account["connections"][1]["kind"] = json!("ai");
        account["connections"][1]["limits"] = json!({ "level": "read", "only": [] });
        account["avatar"] = json!(false);
    });
    assert_eq!(stage.tree.enter(&key, None).await, Err(Error::SignedOut));
}

#[tokio::test(flavor = "multi_thread")]
async fn cutting_off_works_at_once() {
    let stage = Stage::new().await;
    let new = json!({ "name": "Claude", "kind": "key", "level": "read" });
    let made = stage.ok(&stage.dana, "connect", new).await;
    let key = made["key"].as_str().unwrap();
    let id = &made["connection"]["id"];
    let ai = stage.tree.enter(key, None).await.unwrap();
    stage.ok(&ai, "me", json!({})).await;

    let set = |on| json!({ "id": id, "on": on });
    stage.ok(&stage.dana, "set_connection", set(false)).await;
    let out = Err(Error::SignedOut);
    assert_eq!(stage.run(&ai, "me", json!({})).await, out);
    // Whoever has the key may know that somebody did this. Nobody else.
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::CutOff));
    let other = stage.tree.enter("never one of ours", None).await;
    assert_eq!(other, Err(Error::SignedOut));
    stage.ok(&stage.dana, "set_connection", set(true)).await;
    stage.ok(&ai, "me", json!({})).await;

    // Nobody else can, or finds out that it is there.
    let lee = stage.person("Lee").await;
    let answer = stage.run(&lee, "set_connection", set(false)).await;
    assert!(matches!(answer, Err(Error::NotFound { .. })), "{answer:?}");

    let new = json!({ "name": "x", "kind": "key", "level": "read", "until": stage.now() + 1000 });
    let made = stage.ok(&stage.dana, "connect", new).await;
    let key = made["key"].as_str().unwrap();
    stage.tree.enter(key, None).await.unwrap();
    stage.wait(1000);
    // It ended by itself.
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::SignedOut));

    // An account that is turned off cuts off everything on it.
    let new = json!({ "user": "lee", "name": "x", "kind": "device", "level": "admin" });
    let made = stage.ok(&lee, "connect", new).await;
    let key = made["key"].as_str().unwrap();
    stage.tree.enter(key, None).await.unwrap();
    let turn = |on| json!({ "user": "lee", "on": on });
    stage.ok(&stage.dana, "turn_avatar", turn(false)).await;
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::CutOff));
    stage.ok(&stage.dana, "turn_avatar", turn(true)).await;
    stage.tree.enter(key, None).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_typed_before_a_connection_ended_is_still_its_own() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    for name in ["a", "b"] {
        stage.make("/", name, "folder").await;
        stage.share(&format!("/{name}"), "sam", "write").await;
        stage.make(&format!("/{name}"), "x.txt", "file").await;
    }
    let ai = stage.key(&sam, "write", Some(&["/a"])).await;
    let write = async |caller: &Caller, at: &str, id: &str| {
        let write = Write {
            r#ref: at.parse().unwrap(),
            text: None,
            blob: None,
            base: None,
        };
        let bytes = Box::new(std::io::Cursor::new(id.to_owned()));
        let done = stage.tree.write_late(caller, write, id.into(), bytes);
        done.await.map(|entry| entry.changed_by.unwrap())
    };
    let off = json!({ "id": ai.connection, "on": false });
    stage.ok(&sam, "set_connection", off).await;
    let text = json!({ "ref": "/a/x.txt", "text": "x" });
    let now = stage.run(&ai, "write", text).await;
    assert_eq!(now, Err(Error::SignedOut));

    let who = write(&ai, "/a/x.txt", "1").await.unwrap();
    assert_eq!(who.user.unwrap().name, "Sam");
    assert_eq!(who.through.unwrap().name, "A script");
    // Its limits go on counting, and so does what Sam may do now.
    let needs = Level::Write;
    let no = Err(Error::NoAccess { needs });
    assert!(write(&ai, "/b/x.txt", "2").await.is_err());
    stage.share("/a", "sam", "read").await;
    assert_eq!(write(&ai, "/a/x.txt", "3").await.map(|_| ()), no);
    // Nor does it bring an account back that was turned off.
    stage.share("/a", "sam", "write").await;
    let turn = json!({ "user": "sam", "on": false });
    stage.ok(&stage.dana, "turn_avatar", turn).await;
    let out = Err(Error::SignedOut);
    assert_eq!(write(&ai, "/a/x.txt", "4").await.map(|_| ()), out);
    // And whoever never had this connection has nothing.
    let made_up = Caller {
        connection: Some("c-of-nobody".into()),
        ..stage.dana.clone()
    };
    assert_eq!(write(&made_up, "/a/x.txt", "5").await.map(|_| ()), out);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_somebody_who_runs_everything_acts_as_others() {
    let stage = Stage::new().await;
    stage.person("Sam").await;
    let max = stage.person("Max").await;
    stage.share("/avatars", "max", "admin").await;
    stage.make("/", "x", "folder").await;
    let key = |who: &nbk_core::Caller| {
        let user = who.user.clone();
        let tree = stage.tree.clone();
        async move { tree.admit(&user, browser()).await.unwrap().1 }
    };
    let as_sam = stage
        .tree
        .enter(&key(&stage.dana).await, Some("sam"))
        .await
        .unwrap();
    let me = stage.ok(&as_sam, "me", json!({})).await;
    assert_eq!(
        (&me["user"]["name"], &me["really"]["name"]),
        (&json!("Sam"), &json!("Dana"))
    );
    let new = json!({ "in": "/avatars/sam", "name": "a", "kind": "folder" });
    stage.ok(&as_sam, "create", new).await;
    // They have what Sam has, and not both.
    assert_eq!(stage.level(&as_sam, "/x").await, None);

    // Managing accounts is not enough, and an AI never may.
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.tree.enter(&key(&max).await, Some("sam")).await, no);
    let new = json!({ "name": "Claude", "kind": "mcp" });
    let ai = stage.ok(&stage.dana, "connect", new).await;
    let ai = ai["key"].as_str().unwrap();
    assert_eq!(stage.tree.enter(ai, Some("sam")).await, no);
    // Not even whether there is such an account.
    assert_eq!(stage.tree.enter(ai, Some("nobody")).await, no);

    // It ends when their own rights do.
    stage.share("/", "sam", "admin").await;
    let down = json!({ "ref": "/", "user": "dana" });
    stage.ok(&stage.dana, "unshare", down).await;
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&as_sam, "me", json!({})).await, no);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_works_once_and_not_forever() {
    let stage = Stage::new().await;
    stage
        .ok(&stage.dana, "add_avatar", json!({ "name": "Mika Holm" }))
        .await;
    let invite = |days: u32| json!({ "user": "mika-holm", "days": days });
    let first = stage.ok(&stage.dana, "invite", invite(1)).await;
    let first = first["code"].as_str().unwrap().to_owned();
    let second = stage.ok(&stage.dana, "invite", invite(1)).await;
    let second = second["code"].as_str().unwrap();
    // The second replaced the first.
    assert_eq!(
        stage
            .tree
            .accept(&first, nbk_core::WayIn::with_codes(vec!["kept".into()]))
            .await
            .unwrap_err(),
        Error::SignedOut
    );
    assert_eq!(stage.tree.invited(second).await.unwrap().name, "Mika Holm");
    let mika = stage
        .tree
        .accept(second, nbk_core::WayIn::with_codes(vec!["kept".into()]))
        .await
        .unwrap();
    assert_eq!(mika.state, UserState::On);
    assert_eq!(
        stage
            .tree
            .accept(second, nbk_core::WayIn::with_codes(vec!["kept".into()]))
            .await
            .unwrap_err(),
        Error::SignedOut
    );

    // From now on a link would open everything Mika has.
    let max = stage.person("Max").await;
    stage.share("/avatars", "max", "admin").await;
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&max, "invite", invite(1)).await, no);
    let third = stage.ok(&stage.dana, "invite", invite(1)).await;
    stage.wait(24 * 60 * 60 * 1000);
    let third = third["code"].as_str().unwrap();
    assert_eq!(
        stage
            .tree
            .accept(third, nbk_core::WayIn::with_codes(vec!["kept".into()]))
            .await
            .unwrap_err(),
        Error::SignedOut
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn accounts_survive_a_restart_and_secrets_stay_secret() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let known = json!("a hash of a browser");
    let tree = &stage.tree;
    let kept = tree.set_secret(&sam.user, "browsers", known.clone());
    kept.await.unwrap();
    let way = app("a hash of nothing");
    tree.change_way_in(&sam.user, way).await.unwrap();
    let way = tree.way_in(&sam.user).await.unwrap();
    let ai = stage.key(&sam, "write", None).await;
    let stage = stage.again();
    assert_eq!(stage.tree.secret(&sam.user, "browsers").await, Ok(known));
    assert_eq!(stage.tree.way_in(&sam.user).await, Ok(way));
    stage.ok(&ai, "me", json!({})).await;

    // Nothing anybody can ask for has the secret or the hash of a key in it.
    for (id, input) in [
        ("get", json!({ "ref": "/avatars/sam" })),
        ("get_settings", json!({ "ref": "/avatars/sam" })),
        ("describe", json!({ "ref": "/avatars/sam" })),
        ("connections", json!({})),
        ("me", json!({})),
        ("avatars", json!({})),
        ("get_access", json!({ "ref": "/avatars/sam" })),
    ] {
        let answer = stage.ok(&sam, id, input).await.to_string();
        assert!(
            !answer.contains("a hash") && !answer.contains("\"key\":"),
            "{id}: {answer}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn two_people_never_share_a_handle() {
    let stage = Stage::new().await;
    stage.person("Sam").await;
    let again = stage
        .run(&stage.dana, "add_avatar", json!({ "name": "Sam" }))
        .await;
    assert!(matches!(again, Err(Error::Taken { .. })), "{again:?}");
    let users = stage
        .ok(&stage.dana, "avatars", json!({ "text": "sa" }))
        .await;
    assert_eq!(users["items"].as_array().unwrap().len(), 1);
}

/// Adds an authenticator app with this secret.
fn app(secret: &str) -> nbk_core::ChangeWayIn {
    let secret = nbk_core::Hidden::new(secret);
    Box::new(move |way| {
        way.authenticator = Some(nbk_core::Authenticator {
            secret,
            made: 1,
            used: 0,
            wrong: 0,
        });
        Ok(())
    })
}

/// Takes every way in away.
fn nothing() -> nbk_core::ChangeWayIn {
    Box::new(|way| {
        *way = WayIn::default();
        Ok(())
    })
}

fn passkey(way_id: &str, id: &str) -> nbk_core::ChangeWayIn {
    let (way_id, id) = (way_id.to_owned(), id.to_owned());
    Box::new(move |way| {
        way.id = way_id;
        way.passkeys.push(nbk_core::Passkey {
            id,
            name: "Phone".into(),
            made: 1,
            key: json!({}),
        });
        Ok(())
    })
}

/// Somebody has the code from the terminal, and names the organization and
/// themselves. Then nobody can do that again.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_person_names_everything_once() {
    let stage = Stage::empty();
    assert!(stage.tree.is_new());
    let first = stage.tree.found("Home", "admin").await.unwrap().code;
    let code = stage.tree.found("Home", "admin").await.unwrap().code;
    assert_ne!(first, code);
    assert!(Accounts::is_new(&stage.tree).await);
    let begin = |code: String, organization: &'static str, name: &'static str| {
        let tree = stage.tree.clone();
        async move { tree.begin(&code, organization, name).await }
    };
    let gone = begin(first, "Harbor", "Eve").await;
    assert_eq!(gone.unwrap_err(), Error::SignedOut);
    for (organization, name, field) in [
        ("", "Dana", "organization"),
        ("a/b", "Dana", "organization"),
        ("Harbor", " ", "name"),
    ] {
        let answer = begin(code.clone(), organization, name).await;
        let Err(Error::BadInput { field: wrong, .. }) = answer else {
            panic!("{answer:?}");
        };
        assert_eq!(wrong, field);
    }
    // However somebody types it.
    let typed = code.to_uppercase().replace('-', " ");
    begin(typed.clone(), "Tidewater", "Mika").await.unwrap();
    let dana = begin(typed, "Harbor", "Dana Whitcombe").await.unwrap();
    assert_eq!(
        (&*dana.name, &*dana.handle),
        ("Dana Whitcombe", "dana-whitcombe")
    );
    let user = stage.tree.accept(&code, app("x")).await.unwrap();
    assert_eq!(user.id, dana.id);
    assert!(!Accounts::is_new(&stage.tree).await);
    let late = begin(code, "Mine", "Eve").await;
    assert_eq!(late.unwrap_err(), Error::SignedOut);

    let (_, key) = stage.tree.admit(&user.id, browser()).await.unwrap();
    let caller = stage.tree.enter(&key, None).await.unwrap();
    let me = stage.ok(&caller, "me", json!({})).await;
    assert_eq!(
        (&me["top"]["name"], &me["level"]),
        (&json!("Harbor"), &json!("admin"))
    );
    let refused = stage.tree.found("Home", "admin").await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
}

/// An organization from when there were passwords: there is an Admin, and nobody
/// can sign in. Whoever starts the server gets a link for them, and nobody else
/// gets one from that.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_runs_the_server_lets_an_admin_back_in() {
    let stage = Stage::new().await;
    stage.person("Sam").await;
    let refused = stage.tree.found("x", "x").await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
    let dana = stage.dana.user.clone();
    let stage = stage.with_a_password(&dana, |_| {});
    let old = &stage.tree;
    let made = old.found("x", "x").await.unwrap();
    assert_eq!(made.user.name, "Dana");
    old.accept(&made.code, app("x")).await.unwrap();
    let refused = old.found("x", "x").await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
    // For one person, whoever they are.
    assert_eq!(old.let_in("sam").await.unwrap().user.name, "Sam");
    assert!(matches!(
        old.let_in("nobody").await,
        Err(Error::NotFound { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_admin_keeps_a_way_in() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let (dana, tree) = (&stage.dana.user, &stage.tree);
    let refused = |answer: Result<(), Error>| {
        assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
    };
    refused(tree.change_way_in(dana, nothing()).await);
    // Sam is nobody's last Admin.
    tree.change_way_in(&sam.user, nothing()).await.unwrap();
    // An Admin who cannot sign in does not count.
    stage.share("/", "sam", "admin").await;
    refused(tree.change_way_in(dana, nothing()).await);
    let away = json!({ "ref": "/", "user": "dana" });
    let answer = stage.run(&stage.dana, "unshare", away).await;
    refused(answer.map(drop));
    tree.change_way_in(&sam.user, app("x")).await.unwrap();
    tree.change_way_in(dana, nothing()).await.unwrap();
}

/// Two accounts with the same passkey would both open with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_passkey_opens_one_account() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let tree = &stage.tree;
    tree.change_way_in(&sam.user, passkey("a", "k1"))
        .await
        .unwrap();
    for (way, id) in [("b", "k1"), ("a", "k2")] {
        let answer = tree.change_way_in(&lee.user, passkey(way, id)).await;
        assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
    }
    tree.change_way_in(&lee.user, passkey("b", "k2"))
        .await
        .unwrap();
    assert_eq!(tree.with_way_in("a").await.unwrap().id, sam.user);
    assert_eq!(tree.with_way_in("b").await.unwrap().id, lee.user);
    // Neither an empty one nor one that nobody has finds anybody.
    for nobody in ["", "c"] {
        assert_eq!(
            tree.with_way_in(nobody).await.unwrap_err(),
            Error::SignedOut
        );
    }
    let gone = json!({ "user": "sam", "to": "dana" });
    stage.ok(&stage.dana, "remove_avatar", gone).await;
    assert_eq!(tree.with_way_in("a").await.unwrap_err(), Error::SignedOut);
}

/// A driver asks whether somebody showed a moment ago who they are.
#[tokio::test(flavor = "multi_thread")]
async fn a_driver_can_ask_for_somebody_who_just_showed_who_they_are() {
    let stage = Stage::new().await;
    stage.make("/", "box", "box").await;
    let open = json!({ "ref": "/box", "action": "open_up" });
    let ago = |who: &Caller, seconds: u64| Caller {
        proved: Some(Duration::from_secs(seconds)),
        ..who.clone()
    };
    let dana = &stage.dana;
    let no = Err(Error::Prove);
    let never = Caller {
        proved: None,
        ..dana.clone()
    };
    assert_eq!(stage.run(&never, "call", open.clone()).await, no);
    for (seconds, opens) in [
        (0, true),
        (59, true),
        (60, true),
        (61, false),
        (3600, false),
    ] {
        let answer = stage.run(&ago(dana, seconds), "call", open.clone()).await;
        assert_eq!(answer.is_ok(), opens, "after {seconds} s: {answer:?}");
    }
    // Whatever a door says, an AI and a script never showed anything.
    let ai = stage.ai(dana, None).await;
    let new = json!({ "name": "x", "kind": "key", "level": "write" });
    let made = stage.ok(dana, "connect", new).await;
    let key = made["key"].as_str().unwrap();
    let script = stage.tree.enter(key, None).await.unwrap();
    for who in [&ai, &script] {
        let answer = stage.run(&ago(who, 0), "call", open.clone()).await;
        assert_eq!(answer, no);
    }
    // Dana showed that they are Dana, and not that they are Sam.
    stage.person("Sam").await;
    stage.share("/box", "sam", "write").await;
    let (_, key) = stage.tree.admit(&dana.user, browser()).await.unwrap();
    let as_sam = stage.tree.enter(&key, Some("sam")).await.unwrap();
    let answer = stage.run(&ago(&as_sam, 0), "call", open).await;
    assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
}
