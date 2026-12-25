//! Who is there, who is typing, and what goes on being heard after it should
//! have ended.

use crate::ground::*;
use nbk_core::{Accounts, Caller, Core, Event, Events, op};
use nbk_driver::{Value, json};
use std::time::Duration;

async fn watch(ground: &Ground, who: &Caller, input: Value) -> Result<Box<dyn Events>> {
    let watch = serde_json::from_value::<op::Watch>(input).unwrap();
    ground.tree.watch(who, watch).await
}

/// Everything heard until it is quiet, or until it is over.
async fn heard(events: &mut Box<dyn Events>) -> Vec<Event> {
    let mut out = Vec::new();
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(1000), events.next()).await
    {
        out.push(event);
    }
    out
}

/// Dana is at a board, and types.
async fn dana_is_there(ground: &Ground, board: &str, word: &str) {
    let arrive = json!({ "ref": board, "screen": "1", "place": { "at": word } });
    ground.ok(&ground.dana, "arrive", arrive).await;
    let signal = json!({ "ref": board, "message": "typing", "values": { "text": word } });
    ground.ok(&ground.dana, "signal", signal).await;
}

fn has(events: &[Event], word: &str) -> usize {
    let all = events.iter().map(|event| format!("{event:?}"));
    all.filter(|event| event.contains(word)).count()
}

/// Sam watches a board and hears who is there and what they type. Then Sam's
/// access ends, in each way there is, and the connection stays open.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_hears_who_is_there_after_access_ended() {
    let mut wrong = Vec::new();
    for how in [
        "unshare",
        "time",
        "limited",
        "moved",
        "turned off",
        "cut off",
    ] {
        let ground = Ground::new().await;
        let browser = ground.person("Sam").await;
        ground.make("/", "work", "folder").await;
        ground.make("/", "closed", "folder").await;
        ground.make("/work", "inner", "folder").await;
        let board = ground.make("/work/inner", "board", "board").await;
        let until = (how == "time").then(|| ground.now() + 1000);
        let share = json!({ "ref": "/work", "user": "sam", "level": "read", "until": until });
        ground.ok(&ground.dana, "share", share).await;
        let new = json!({ "name": "x", "kind": "key", "level": "write" });
        let made = ground.ok(&browser, "connect", new).await;
        let key = made["key"].as_str().unwrap();
        let sam = ground.tree.enter(key, None).await.unwrap();
        let mut events = watch(&ground, &sam, json!({ "on": [board] }))
            .await
            .unwrap();
        dana_is_there(&ground, &board, "zebra").await;
        assert_eq!(has(&heard(&mut events).await, "zebra"), 2);

        let dana = &ground.dana;
        match how {
            "unshare" => ground.unshare("/work", "sam").await,
            "limited" => {
                let limit = json!({ "ref": "/work/inner", "on": true });
                ground.ok(dana, "limit", limit).await;
            }
            "moved" => {
                let away = json!({ "ref": "/work/inner", "to": "/closed" });
                ground.ok(dana, "move", away).await;
            }
            "turned off" => {
                let off = json!({ "user": "sam", "on": false });
                ground.ok(dana, "turn_user", off).await;
            }
            "cut off" => {
                let off = json!({ "id": made["connection"]["id"], "on": false });
                ground.ok(&browser, "set_connection", off).await;
            }
            _ => ground.wait(1000),
        }
        dana_is_there(&ground, &board, "okapi").await;
        if has(&heard(&mut events).await, "okapi") > 0 {
            wrong.push(how);
        }
    }
    assert!(wrong.is_empty(), "Sam still hears it after: {wrong:?}");
}

/// "Acting as somebody ends when your own rights do." Kim listens as Sam, and
/// then runs nothing any more.
#[tokio::test(flavor = "multi_thread")]
async fn listening_as_somebody_ends_with_ones_own_rights() {
    let ground = Ground::new().await;
    let (sam, kim) = (ground.person("Sam").await, ground.person("Kim").await);
    ground.share("/", "kim", "admin").await;
    let (_, key) = ground.tree.admit(&kim.user, browser()).await.unwrap();
    let as_sam = ground.tree.enter(&key, Some("sam")).await.unwrap();
    let mut events = watch(&ground, &as_sam, json!({})).await.unwrap();
    ground.make_as(&sam, "/users/sam", "zebra", "folder").await;
    assert_ne!(has(&heard(&mut events).await, "zebra"), 0);
    ground.unshare("/", "kim").await;
    ground.make_as(&sam, "/users/sam", "okapi", "folder").await;
    assert_eq!(has(&heard(&mut events).await, "okapi"), 0);
}
