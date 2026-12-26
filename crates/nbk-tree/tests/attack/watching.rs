//! Who is there, who is typing, and what goes on being heard after it should
//! have ended.

use crate::ground::*;
use nbk_core::{Accounts, Caller, Core, Error, Event, Events, op};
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
                ground.ok(dana, "turn_avatar", off).await;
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

/// Something small that acts as Sam names a board it was not given. It hears
/// nothing, and not even whether there is such a board.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_ai_does_not_hear_who_is_there() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "one", "folder").await;
    ground.make("/", "two", "folder").await;
    let board = ground.make("/two", "board", "board").await;
    ground.share("/one", "sam", "read").await;
    ground.share("/two", "sam", "read").await;
    let only = json!({ "name": "x", "kind": "key", "level": "read", "only": ["/one"] });
    let (_, ai) = ground.connect(&sam, only).await.unwrap();
    let missing = "node:nqqqqqqqqqqqqqqq";
    let mut answers = Vec::new();
    for at in [&*board, missing] {
        match watch(&ground, &ai, json!({ "on": [at] })).await {
            Err(e) => answers.push(e),
            Ok(mut events) => {
                dana_is_there(&ground, &board, "zebra").await;
                assert_eq!(has(&heard(&mut events).await, "zebra"), 0, "{at}");
                panic!("{at}: it may listen, which tells that this is there");
            }
        }
    }
    assert_eq!(answers, [NO_READ, NO_READ]);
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
    ground
        .make_as(&sam, "/avatars/sam", "zebra", "folder")
        .await;
    assert_ne!(has(&heard(&mut events).await, "zebra"), 0);
    ground.unshare("/", "kim").await;
    ground
        .make_as(&sam, "/avatars/sam", "okapi", "folder")
        .await;
    assert_eq!(has(&heard(&mut events).await, "okapi"), 0);
}

/// "What is in the trash is gone for everybody who cannot put it back." Sam has
/// Write at the top and "only this folder", so the folders there are closed. One of
/// them went to the trash before Sam came. Dana takes it out to a place that is
/// closed to Sam and to Lee. Lee could have put it back, and hears where it went.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_hears_of_a_folder_in_the_trash_that_is_closed_to_them() {
    let ground = Ground::new().await;
    let (sam, lee) = (ground.person("Sam").await, ground.person("Lee").await);
    let zebra = ground.make("/", "zebra", "folder").await;
    let closed = ground.make("/", "closed", "folder").await;
    ground
        .ok(&ground.dana, "limit", json!({ "ref": closed, "on": true }))
        .await;
    ground
        .ok(&ground.dana, "trash", json!({ "ref": zebra }))
        .await;
    ground.share_only("/", "sam", "write").await;
    ground.share("/", "lee", "write").await;
    for (who, sees) in [(&sam, false), (&lee, true)] {
        let trash = ground.ok(who, "list_trash", json!({})).await.to_string();
        assert_eq!(trash.contains("zebra"), sees, "{trash}");
    }
    let small = json!({ "name": "x", "kind": "key", "level": "write" });
    let (_, ai) = ground.connect(&sam, small).await.unwrap();
    let mut all = Vec::new();
    for (name, who) in [("Sam", &sam), ("Sam's AI", &ai), ("Lee", &lee)] {
        all.push((name, watch(&ground, who, json!({})).await.unwrap()));
    }
    let restore = json!({ "ref": zebra, "to": closed });
    ground.ok(&ground.dana, "restore", restore).await;
    let mut told = Vec::new();
    for (name, events) in &mut all {
        let heard = heard(events).await;
        told.push((*name, has(&heard, "zebra"), has(&heard, "Access")));
    }
    let nothing = |name| (name, 0, 0);
    assert_eq!(told[..2], [nothing("Sam"), nothing("Sam's AI")]);
    assert_eq!((told[2].0, told[2].1), ("Lee", 1));
}

/// What passes by is short: 64 KB, which a message is held to. Where somebody is
/// goes to everybody who watches as well.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_floods_everybody_who_watches() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    let board = ground.make("/work", "board", "board").await;
    ground.share("/work", "sam", "read").await;
    let much = "x".repeat(4 << 20);
    let signal = json!({ "ref": board, "message": "typing", "values": { "text": much } });
    let refused = ground.run(&sam, "signal", signal).await;
    assert!(matches!(refused, Err(Error::BadInput { .. })));
    let arrive = json!({ "ref": board, "screen": "1", "place": much });
    let place = ground.run(&sam, "arrive", arrive).await;
    let arrive = json!({ "ref": board, "screen": much });
    let screen = ground.run(&sam, "arrive", arrive).await;
    let taken = [("place", place.is_ok()), ("screen", screen.is_ok())];
    assert_eq!(taken, [("place", false), ("screen", false)], "4 MB taken");
}

/// Sam runs one folder and nothing in it. The folder above goes to the trash, and
/// what is in there is gone for whoever cannot put that very thing back. So Sam
/// hears neither what it is called, nor that somebody did something to it.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_in_the_trash_is_not_told_to_whoever_runs_the_folder_around_it() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    let inner = ground.make("/work", "inner", "folder").await;
    ground.share_only("/work/inner", "sam", "admin").await;
    let limited = ground.make("/work/inner", "deep", "folder").await;
    let limit = |on: bool| json!({ "ref": limited, "on": on });
    let set = ground.ok(&ground.dana, "limit", limit(true)).await;
    assert!(!set.is_null());
    let history = json!({ "ref": limited, "limit": 1 });
    let last = ground.ok(&ground.dana, "history", history).await;
    let changed = last["items"][0]["change"].clone();
    let zebra = json!({ "ref": limited, "name": "zebra" });
    ground.ok(&ground.dana, "move", zebra).await;
    let work = json!({ "ref": "/work" });
    ground.ok(&ground.dana, "trash", work).await;
    assert_eq!(ground.level(&sam, &inner).await.as_deref(), Some("admin"));
    let list = ground.ok(&sam, "list", json!({ "ref": inner })).await;
    assert!(!list.to_string().contains("zebra"), "{list}");

    // Sam comes back after a while.
    let mut late = watch(&ground, &sam, json!({ "on": [], "after": 0 }))
        .await
        .unwrap();
    let told = heard(&mut late).await;
    assert_eq!(has(&told, "zebra"), 0, "{told:?}");
    // Dana can do this in the trash, by taking it back.
    let mut now = watch(&ground, &sam, json!({ "on": [] })).await.unwrap();
    let back = json!({ "changes": [changed] });
    let undone = ground.ok(&ground.dana, "undo", back).await;
    assert_eq!(undone["changes"].as_array().unwrap().len(), 1, "{undone}");
    let deep = json!({ "ref": limited });
    ground.ok(&ground.dana, "trash", deep).await;
    let told = heard(&mut now).await;
    assert!(told.is_empty(), "{told:?}");
}

/// Whoever may only read has nothing in the trash. Dana takes back a new name of a
/// folder there. Not even that their access could be another one now is said.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_name_in_the_trash_is_no_news_for_whoever_only_reads() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.share("/", "sam", "read").await;
    let folder = ground.make("/", "plan", "folder").await;
    let zebra = json!({ "ref": folder, "name": "zebra" });
    ground.ok(&ground.dana, "move", zebra).await;
    let history = json!({ "ref": folder, "limit": 1 });
    let last = ground.ok(&ground.dana, "history", history).await;
    let renamed = json!({ "changes": [last["items"][0]["change"]] });
    ground
        .ok(&ground.dana, "trash", json!({ "ref": folder }))
        .await;
    let mut events = watch(&ground, &sam, json!({})).await.unwrap();
    let undone = ground.ok(&ground.dana, "undo", renamed).await;
    assert_eq!(undone["changes"].as_array().unwrap().len(), 1, "{undone}");
    let told = heard(&mut events).await;
    assert!(told.is_empty(), "{told:?}");
    // Out of the trash it is there for Sam, and Sam hears of it.
    ground
        .ok(&ground.dana, "restore", json!({ "ref": folder }))
        .await;
    let told = heard(&mut events).await;
    assert!(
        has(&told, "plan") > 0 && has(&told, "Access") > 0,
        "{told:?}"
    );
}
