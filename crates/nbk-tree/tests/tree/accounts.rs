//! People, AIs, and everything that acts as them.

use crate::stage::{Stage, browser};
use nbk_core::op::Write;
use nbk_core::{Accounts, Caller, Core, Error, Level, UserState, WayIn};
use nbk_driver::{Value, json};
use std::time::Duration;

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_on_an_account_has_only_what_was_picked() {
    let stage = Stage::new().await;
    stage.make("/", "work", "folder").await;
    stage.make("/work", "deep", "folder").await;
    stage.make("/", "legal", "folder").await;
    let all = |level| stage.connected(&stage.dana, None, level, None);

    // Never Admin, whatever was asked for.
    let ai = all("admin").await;
    assert_eq!(stage.level(&ai, "/legal").await.as_deref(), Some("write"));
    let share = json!({ "ref": "/work", "user": "dana", "level": "read" });
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&ai, "share", share).await, no);
    let ai = all("read").await;
    assert_eq!(stage.level(&ai, "/legal").await.as_deref(), Some("read"));

    let ai = stage
        .connected(&stage.dana, None, "write", Some(&["/work"]))
        .await;
    assert_eq!(
        stage.level(&ai, "/work/deep").await.as_deref(),
        Some("write")
    );
    assert_eq!(stage.level(&ai, "/legal").await, None);
    assert_eq!(stage.level(&ai, "/").await, None);
    assert_eq!(stage.level(&ai, "/avatars/dana").await, None);
}

/// An AI that could connect another one, or make itself a key, could never be
/// cut off.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_cannot_make_more_of_itself() {
    let stage = Stage::new().await;
    let bot = stage.avatar("Bot").await;
    let on_dana = stage.connected(&stage.dana, None, "admin", None).await;
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    for ai in [&bot, &on_dana] {
        for user in [Value::Null, json!("bot"), json!("dana")] {
            let new = json!({ "user": user, "name": "x", "kind": "key", "level": "write" });
            assert_eq!(stage.run(ai, "connect", new).await, no, "for {user}");
        }
        let new = json!({ "name": "Another", "avatar": true });
        assert_eq!(stage.run(ai, "add_avatar", new).await, no);
    }
    // Its own folder is there to work in, and not to share.
    assert_eq!(
        stage.level(&bot, "/avatars/bot").await.as_deref(),
        Some("write")
    );
    let share = json!({ "ref": "/avatars/bot", "user": "dana", "level": "read" });
    assert_eq!(stage.run(&bot, "share", share).await, no);
}

#[tokio::test(flavor = "multi_thread")]
async fn cutting_off_works_at_once() {
    let stage = Stage::new().await;
    let new = json!({ "name": "Claude", "kind": "ai", "level": "read" });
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
    let ai = stage.connected(&sam, None, "write", Some(&["/a"])).await;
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
    assert_eq!(who.through.unwrap().name, "Claude");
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
    let new = json!({ "name": "Claude", "kind": "ai", "level": "admin" });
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
    let ai = stage.connected(&sam, None, "write", None).await;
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
            !answer.contains("a hash") && !answer.contains("\"key\""),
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
    let stage = stage.with_a_password(&dana);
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
    assert_eq!(stage.run(dana, "call", open.clone()).await, no);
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
    let ai = stage.connected(dana, None, "write", None).await;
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
