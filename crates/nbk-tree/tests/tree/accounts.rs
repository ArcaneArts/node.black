//! People, AIs, and everything that acts as them.

use crate::stage::{Stage, browser};
use nbk_core::op::Write;
use nbk_core::{Accounts, Caller, Core, Error, Level, UserState};
use nbk_driver::{Value, json};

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
    assert_eq!(stage.level(&ai, "/users/dana").await, None);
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
        assert_eq!(stage.run(ai, "add_user", new).await, no);
    }
    // Its own folder is there to work in, and not to share.
    assert_eq!(
        stage.level(&bot, "/users/bot").await.as_deref(),
        Some("write")
    );
    let share = json!({ "ref": "/users/bot", "user": "dana", "level": "read" });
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

    // An account that is turned off cuts off everything on it. Lee has a way to
    // sign in, or the account would wait for an invitation again after that.
    let (user, hash) = (&lee.user, json!("a hash"));
    stage.tree.set_secret(user, "password", hash).await.unwrap();
    let new = json!({ "user": "lee", "name": "x", "kind": "device", "level": "admin" });
    let made = stage.ok(&lee, "connect", new).await;
    let key = made["key"].as_str().unwrap();
    stage.tree.enter(key, None).await.unwrap();
    let turn = |on| json!({ "user": "lee", "on": on });
    stage.ok(&stage.dana, "turn_user", turn(false)).await;
    assert_eq!(stage.tree.enter(key, None).await, Err(Error::CutOff));
    stage.ok(&stage.dana, "turn_user", turn(true)).await;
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
    stage.ok(&stage.dana, "turn_user", turn).await;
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
    stage.share("/users", "max", "admin").await;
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
    let new = json!({ "in": "/users/sam", "name": "a", "kind": "folder" });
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
        .ok(&stage.dana, "add_user", json!({ "name": "Mika Holm" }))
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
    stage.share("/users", "max", "admin").await;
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
    let hash = json!("a hash of a password");
    stage
        .tree
        .set_secret(&sam.user, "password", hash.clone())
        .await
        .unwrap();
    let ai = stage.connected(&sam, None, "write", None).await;
    let stage = stage.again();
    assert_eq!(stage.tree.secret(&sam.user, "password").await, Ok(hash));
    stage.ok(&ai, "me", json!({})).await;

    // Nothing anybody can ask for has the secret or the hash of a key in it.
    for (id, input) in [
        ("get", json!({ "ref": "/users/sam" })),
        ("get_settings", json!({ "ref": "/users/sam" })),
        ("describe", json!({ "ref": "/users/sam" })),
        ("connections", json!({})),
        ("me", json!({})),
        ("users", json!({})),
        ("get_access", json!({ "ref": "/users/sam" })),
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
        .run(&stage.dana, "add_user", json!({ "name": "Sam" }))
        .await;
    assert!(matches!(again, Err(Error::Taken { .. })), "{again:?}");
    let users = stage
        .ok(&stage.dana, "users", json!({ "text": "sa" }))
        .await;
    assert_eq!(users["items"].as_array().unwrap().len(), 1);
}
