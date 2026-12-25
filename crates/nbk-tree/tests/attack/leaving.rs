//! Somebody is removed. Nothing they had is a way in any more, for them or for
//! whoever comes after them.

use crate::ground::*;
use nbk_core::{Accounts, Core, op};
use nbk_driver::{Value, json};
use std::time::Duration;

/// Removes Sam. Dana gets what Sam had.
async fn remove(ground: &Ground) -> Value {
    let remove = json!({ "user": "sam", "to": "dana" });
    ground.ok(&ground.dana, "remove_avatar", remove).await
}

/// Sam has a browser, a script, an AI on an avatar, and listens. None of it works
/// after that.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_removed_has_no_way_in() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "sam", "write").await;
    ground.avatar("Claude").await;
    ground.share("/avatars/claude", "sam", "admin").await;
    ground.share("/work", "claude", "read").await;
    let script = json!({ "name": "x", "kind": "key", "level": "write" });
    let (script_key, script) = ground.connect(&sam, script).await.unwrap();
    let ai = json!({ "name": "y", "kind": "ai", "level": "write", "user": "claude" });
    let (ai_key, ai) = ground.connect(&sam, ai).await.unwrap();
    let on = op::Watch {
        on: vec![],
        after: None,
    };
    let mut events = ground.tree.watch(&sam, on).await.unwrap();

    remove(&ground).await;
    ground.text("/work", "zebra.txt", "x").await;
    let mut wrong = Vec::new();
    for (who, name) in [(&sam, "browser"), (&script, "script"), (&ai, "AI")] {
        let list = ground.run(who, "list", json!({ "ref": "/work" })).await;
        if list.is_ok() {
            wrong.push(format!("Sam's {name} still lists /work"));
        }
    }
    for (key, name) in [(&script_key, "script"), (&ai_key, "AI")] {
        if ground.tree.enter(key, None).await.is_ok() {
            wrong.push(format!("the key of Sam's {name} still opens the door"));
        }
    }
    let quiet = Duration::from_millis(1000);
    while let Ok(Some(event)) = tokio::time::timeout(quiet, events.next()).await {
        if format!("{event:?}").contains("zebra") {
            wrong.push("Sam still hears of it".into());
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Another Sam comes and gets the same name in `/avatars`. They have nothing of
/// what the first one had, and find nothing of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_person_with_the_same_name_has_nothing_of_the_old_one() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "write").await;
    let draft = json!({ "ref": board, "action": "draft", "input": { "text": "my okapi" } });
    ground.ok(&sam, "call", draft).await;
    ground
        .make_as(&sam, "/avatars/sam", "zebra", "folder")
        .await;
    remove(&ground).await;
    let other = ground.person("Sam").await;
    assert_ne!(other.user, sam.user);
    let mut told = Vec::new();
    for (op, input) in [
        ("list", json!({ "ref": "/avatars/sam" })),
        ("get", json!({ "ref": board })),
        ("shared", json!({})),
        ("notices", json!({})),
        ("activity", json!({})),
        ("list_trash", json!({})),
        ("connections", json!({})),
    ] {
        let answer = ground.run(&other, op, input).await;
        let text = format!("{answer:?}");
        if text.contains("zebra") || text.contains("okapi") || text.contains(&board) {
            told.push(format!("{op}: {text}"));
        }
    }
    // And what was only Sam's own stays that, also with access.
    ground.share(&board, "sam", "read").await;
    for who in [&other, &ground.dana] {
        let drafts = json!({ "ref": board, "query": { "kind": "draft" } });
        let found = ground.ok(who, "query", drafts).await;
        if found.to_string().contains("okapi") {
            told.push(format!("a draft of the first Sam: {found}"));
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// "From Sam is limited, so it does not open to those with whom the new person
/// shares their own folder."
#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_had_does_not_open_to_friends_of_the_next() {
    let ground = Ground::new().await;
    let (sam, lee) = (ground.person("Sam").await, ground.person("Lee").await);
    ground.share("/avatars/dana", "lee", "read").await;
    let diary = ground
        .make_as(&sam, "/avatars/sam", "diary", "folder")
        .await;
    remove(&ground).await;
    assert_eq!(
        ground.level(&ground.dana, &diary).await.as_deref(),
        Some("admin")
    );
    assert_eq!(ground.level(&lee, &diary).await, None);
}

/// Taking a removal back lets somebody in again, with all they had. Kim manages
/// users, and does not run everything.
#[tokio::test(flavor = "multi_thread")]
async fn only_whoever_runs_everything_brings_somebody_back() {
    let ground = Ground::new().await;
    let (sam, kim) = (ground.person("Sam").await, ground.person("Kim").await);
    ground.make("/", "closed", "folder").await;
    ground.share("/closed", "sam", "write").await;
    ground.share("/avatars", "kim", "admin").await;
    let remove = json!({ "user": "sam", "to": "dana" });
    let sent = ground.send(&ground.dana, "remove_avatar", remove, Some("bye"));
    sent.await.unwrap();
    let history = ground
        .ok(&ground.dana, "activity", json!({ "limit": 100 }))
        .await;
    let mut numbers: Vec<i64> = (0..200).collect();
    numbers.extend(
        history["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|it| it["change"].as_i64()),
    );
    let undone = ground
        .run(&kim, "undo", json!({ "changes": numbers }))
        .await;
    let users = ground
        .ok(&ground.dana, "avatars", json!({}))
        .await
        .to_string();
    assert!(
        !users.contains(&sam.user.to_string()),
        "Kim did: {undone:?}"
    );
}
