//! An avatar goes from one person to another, or whoever let somebody in is gone.
//! What did the one before keep?

use crate::stage::{Stage, enter};
use nbk_core::{Accounts, Caller, Error, WayIn};
use nbk_driver::{Value, json};

fn key(made: &Value) -> String {
    made["key"].as_str().unwrap().to_owned()
}

async fn code(stage: &Stage, who: &Caller, user: &str) -> String {
    let made = stage.ok(who, "invite", json!({ "user": user })).await;
    made["code"].as_str().unwrap().to_owned()
}

/// Sam looks after Helper, with an AI and a key, and then leaves their own avatar to
/// somebody else. Whoever is Sam now looks after Helper, and nobody else does.
#[tokio::test(flavor = "multi_thread")]
async fn keys_to_an_avatar_end_with_whoever_looked_after_it() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    for name in ["Helper", "Next"] {
        stage.ok(&sam, "add_avatar", json!({ "name": name })).await;
    }
    let new = |kind: &str| json!({ "user": "helper", "name": "x", "kind": kind });
    let ai = key(&stage.ok(&sam, "connect", new("mcp")).await);
    let script = key(&stage.ok(&sam, "connect", new("key")).await);
    let to = json!({ "way": "person", "to": "next" });
    stage.ok(&sam, "take_way_in", to).await;
    // Nobody else is Sam yet, and the one who was looks after that avatar.
    for key in [&ai, &script] {
        stage.tree.enter(key, None).await.unwrap();
    }

    let new = enter(&stage.tree, &code(&stage, &stage.dana, "sam").await).await;
    assert_eq!(
        stage.level(&new, "/avatars/helper").await.as_deref(),
        Some("admin")
    );
    for key in [&ai, &script] {
        let still = stage.tree.enter(key, None).await;
        assert!(still.is_err(), "the one before still is Helper");
    }
}

/// Sam comes back to an avatar of theirs. Nobody else was there, so what they
/// connected goes on.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_comes_back_keeps_what_they_connected() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    for name in ["Helper", "Next"] {
        stage.ok(&sam, "add_avatar", json!({ "name": name })).await;
    }
    let new = json!({ "user": "helper", "name": "x", "kind": "key" });
    let script = key(&stage.ok(&sam, "connect", new).await);
    let to = json!({ "way": "person", "to": "next" });
    stage.ok(&sam, "take_way_in", to).await;
    let next = stage.tree.account("next").await.unwrap();
    let (_, in_next) = stage
        .tree
        .admit(&next.id, crate::stage::browser())
        .await
        .unwrap();
    let next = Caller {
        proved: Some(std::time::Duration::ZERO),
        ..stage.tree.enter(&in_next, None).await.unwrap()
    };
    let back = json!({ "way": "person", "to": "sam" });
    stage.ok(&next, "take_way_in", back).await;
    stage.tree.enter(&script, None).await.unwrap();
}

/// Max manages avatars and has made a link for a new one. Max still has it after they
/// were turned off, removed, left, or do not manage avatars any more.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_ends_with_whoever_made_it() {
    for how in ["off", "removed", "less", "moved"] {
        let stage = Stage::new().await;
        let max = stage.person("Max").await;
        stage.share("/avatars", "max", "admin").await;
        for name in ["New", "Other"] {
            stage.ok(&max, "add_avatar", json!({ "name": name })).await;
        }
        let link = code(&stage, &max, "new").await;
        stage.tree.invited(&link).await.unwrap();
        let dana = &stage.dana;
        match how {
            "off" => {
                let off = json!({ "user": "max", "on": false });
                stage.ok(dana, "turn_avatar", off).await;
            }
            "removed" => {
                let gone = json!({ "user": "max", "to": "dana" });
                stage.ok(dana, "remove_avatar", gone).await;
            }
            "less" => {
                let less = json!({ "ref": "/avatars", "user": "max" });
                stage.ok(dana, "unshare", less).await;
            }
            _ => {
                let to = json!({ "way": "person", "to": "other" });
                stage.ok(&max, "take_way_in", to).await;
            }
        }
        let still = stage.tree.invited(&link).await;
        assert_eq!(still.unwrap_err(), Error::SignedOut, "{how}");
        let came = stage
            .tree
            .accept(&link, WayIn::with_codes(vec!["kept".into()]))
            .await;
        assert_eq!(came.unwrap_err(), Error::SignedOut, "{how}");
    }
}

/// Max manages avatars and is no Admin of Helper, which Sam looks after. What is in
/// there is not Max's to read, also not by letting themselves in.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_manages_avatars_gets_at_nothing_in_them() {
    let stage = Stage::new().await;
    let max = stage.person("Max").await;
    stage.share("/avatars", "max", "admin").await;
    let sam = stage.person("Sam").await;
    stage
        .ok(&sam, "add_avatar", json!({ "name": "Helper" }))
        .await;
    // Empty, it is nothing but a name.
    code(&stage, &max, "helper").await;
    let note = json!({ "in": "/avatars/helper", "name": "secret", "kind": "folder" });
    stage.ok(&sam, "create", note).await;
    assert_eq!(stage.level(&max, "/avatars/helper/secret").await, None);

    let invite = stage.run(&max, "invite", json!({ "user": "helper" })).await;
    assert!(matches!(invite, Err(Error::NoAccess { .. })), "{invite:?}");
}

/// Somebody who runs everything can let a new way in to the avatar of a person. That is
/// for whoever lost theirs, and the person hears of it, as when somebody acts as them.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_hears_that_somebody_came_in_with_an_invitation() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let before = stage.ok(&sam, "notices", json!({})).await;
    let link = code(&stage, &stage.dana, "sam").await;
    enter(&stage.tree, &link).await;
    let after = stage.ok(&sam, "notices", json!({})).await;
    let count = |all: &Value| all["items"].as_array().unwrap().len();
    assert_eq!(count(&after), count(&before) + 1, "{after}");
}

/// Noor is a guest with a little room, and makes avatars to have more of it.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_gets_more_room_by_making_avatars() {
    let stage = Stage::new().await;
    let noor = stage.person("Noor").await;
    let quota = json!({ "ref": "/avatars/noor", "bytes": 5000 });
    stage.ok(&stage.dana, "set_quota", quota).await;
    let new = |at: &str, name: &str, bytes: usize| json!({ "in": format!("/avatars/{at}"), "name": name, "text": "x".repeat(bytes) });
    stage.ok(&noor, "create", new("noor", "a", 2000)).await;
    stage
        .ok(&noor, "add_avatar", json!({ "name": "One" }))
        .await;
    let one = stage.ai(&noor, Some("one")).await;
    // Nor by letting that one make others.
    stage.ok(&one, "add_avatar", json!({ "name": "Two" })).await;
    stage.ok(&noor, "create", new("one", "b", 2000)).await;
    for (who, at) in [(&noor, "one"), (&one, "one"), (&one, "two")] {
        let answer = stage.run(who, "create", new(at, "c", 2000)).await;
        assert!(
            matches!(answer, Err(Error::Full { .. })),
            "{at}: {answer:?}"
        );
    }
    stage.ok(&one, "create", new("two", "d", 500)).await;
    // Nor by moving things there: that takes up as much as before.
    let away = json!({ "ref": "/avatars/noor/a", "to": "/avatars/one" });
    stage.ok(&noor, "move", away).await;
    for at in ["noor", "one"] {
        let answer = stage.run(&noor, "create", new(at, "c", 1000)).await;
        assert!(
            matches!(answer, Err(Error::Full { .. })),
            "{at}: {answer:?}"
        );
    }
    stage.ok(&noor, "create", new("noor", "c", 400)).await;

    // Somebody signs in to it, and has room of their own.
    let link = code(&stage, &stage.dana, "one").await;
    let new_one = enter(&stage.tree, &link).await;
    stage.ok(&new_one, "create", new("one", "e", 6000)).await;
    // Whoever has no limit has none there either.
    let bot = stage.avatar("Bot").await;
    stage.ok(&bot, "create", new("bot", "f", 9000)).await;
}
