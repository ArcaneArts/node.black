//! Notices, asking for access, and work that runs later as somebody.

use crate::ground::{Ground, NO_WRITE};
use nbk_core::{Caller, Core, Event, op};
use nbk_driver::{Value, json};
use std::time::Duration;

/// Sam has a board where Dana mentions Sam, and an AI that may see one other
/// folder, with Read.
async fn mentioned() -> (Ground, Caller, Caller) {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "letting people go", "board").await;
    ground.share(&board, "sam", "read").await;
    ground
        .make_as(&sam, "/avatars/sam", "for the AI", "folder")
        .await;
    let new = json!({ "name": "Claude", "kind": "key", "level": "read", "only": ["/avatars/sam/for the AI"] });
    let (_, ai) = ground.connect(&sam, new).await.unwrap();
    let text = "we let Lee go on Friday";
    let mention =
        json!({ "ref": board, "action": "mention", "input": { "who": "sam", "text": text } });
    ground.ok(&ground.dana, "call", mention).await;
    (ground, sam, ai)
}

/// An AI with one folder reads everything that anybody ever told its owner.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_ai_does_not_read_the_notices_of_its_owner() {
    let (ground, sam, ai) = mentioned().await;
    let read = ground.ok(&sam, "notices", json!({})).await.to_string();
    assert!(read.contains("Lee"), "Sam was not told: {read}");
    let mut wrong = Vec::new();
    let told = format!("{:?}", ground.run(&ai, "notices", json!({})).await);
    if told.contains("Lee") {
        wrong.push(format!("notices: {told}"));
    }

    // And as they arrive.
    let watch = op::Watch {
        on: vec![],
        after: None,
    };
    let mut events = ground.tree.watch(&ai, watch).await.unwrap();
    let board = "/letting people go";
    let input = json!({ "who": "sam", "text": "and Ada too" });
    let mention = json!({ "ref": board, "action": "mention", "input": input });
    ground.ok(&ground.dana, "call", mention).await;
    let next = tokio::time::timeout(Duration::from_secs(3), events.next()).await;
    if let Ok(Some(Event::Notice { it })) = next {
        wrong.push(format!("live: {it:?}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Read does not change anything for others. An AI with Read that marks every
/// notice as seen, or silences everything, keeps its owner from hearing.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_with_read_does_not_keep_its_owner_from_hearing() {
    let (ground, sam, ai) = mentioned().await;
    let unseen = async || ground.ok(&sam, "me", json!({})).await["unseen"].clone();
    let before = unseen().await;
    let mut wrong = Vec::new();
    let _ = ground.run(&ai, "see_notices", json!({})).await;
    if unseen().await != before {
        wrong.push(format!("{before} unseen, and now {}", unseen().await));
    }
    let quiet = json!({ "until": ground.now() + 1_000_000 });
    if ground.run(&ai, "set_quiet", quiet).await.is_ok() {
        wrong.push("Sam's devices are quiet now".into());
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// "Can reach what you can, or the part you pick." An AI with Write in one folder
/// does not see what its owner is told about the others. It does not mark that as
/// seen either, and does not silence all of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_ai_does_not_hide_what_its_owner_was_told() {
    let (ground, sam, _) = mentioned().await;
    let only = ["/avatars/sam/for the AI"];
    let new = json!({ "name": "Small", "kind": "key", "level": "write", "only": only });
    let (_, ai) = ground.connect(&sam, new).await.unwrap();
    let unseen = async || ground.ok(&sam, "me", json!({})).await["unseen"].clone();
    let all = ground.ok(&sam, "notices", json!({})).await;
    let id = all["items"][0]["id"].clone();
    let mut wrong = Vec::new();
    let told = ground
        .ok(&ai, "notices", json!({ "kinds": ["board"] }))
        .await;
    if told["items"] != json!([]) {
        wrong.push(format!("it asked by kind: {told}"));
    }
    let by_kind = json!({ "kinds": ["board"] });
    for input in [json!({ "ids": [id] }), by_kind, json!({})] {
        let before = unseen().await;
        let _ = ground.run(&ai, "see_notices", input.clone()).await;
        if unseen().await != before {
            wrong.push(format!("{input}: {before} unseen, now {}", unseen().await));
        }
    }
    let quiet = json!({ "until": ground.now() + 1_000_000 });
    if ground.run(&ai, "set_quiet", quiet).await.is_ok() {
        wrong.push("Sam's devices are quiet now, about everything".into());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// "Sam can see it." Not if whoever acts as Sam can say that Sam saw it.
#[tokio::test(flavor = "multi_thread")]
async fn acting_as_somebody_does_not_hide_that() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let as_sam = ground.dana_as("sam").await;
    let unseen = ground.ok(&sam, "me", json!({})).await["unseen"].clone();
    assert_eq!(unseen, 1);
    let _ = ground.run(&as_sam, "see_notices", json!({})).await;
    let arrive = json!({ "ref": "/avatars/sam", "screen": "1" });
    let _ = ground.run(&as_sam, "arrive", arrive).await;
    let unseen = ground.ok(&sam, "me", json!({})).await["unseen"].clone();
    assert_eq!(unseen, 1, "Dana marked it as seen");
}

async fn notes(ground: &Ground, board: &str) -> Value {
    let query = json!({ "ref": board, "query": { "kind": "note" } });
    ground.ok(&ground.dana, "query", query).await["items"].clone()
}

/// An AI that may only read writes something for later. Later it is posted with
/// everything its owner may do, and in their name.
#[tokio::test(flavor = "multi_thread")]
async fn waiting_does_not_turn_read_into_write() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "write").await;
    let new = json!({ "name": "Claude", "kind": "key", "level": "read" });
    let (_, ai) = ground.connect(&sam, new).await.unwrap();
    let add = json!({ "ref": board, "action": "add", "input": { "title": "x" } });
    assert_eq!(ground.run(&ai, "call", add).await, Err(NO_WRITE));
    let later = json!({ "ref": board, "action": "post_later", "input": { "text": "I quit" } });
    let _ = ground.run(&ai, "call", later).await;
    ground.wait(2000);
    ground.tree.tend_once().await.unwrap();
    let posted = notes(&ground, &board).await;
    let history = json!({ "ref": board, "limit": 1 });
    let history = ground.ok(&ground.dana, "history", history).await;
    let who = &history["items"][0]["who"];
    assert_eq!(posted, json!([]), "posted by {who}");
}

/// A run takes a while. Whoever it runs for loses access meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_does_not_outlast_access() {
    let mut wrong = Vec::new();
    for how in ["unshare", "turned off"] {
        let ground = Ground::new().await;
        let sam = ground.person("Sam").await;
        let board = ground.make("/", "board", "board").await;
        ground.share(&board, "sam", "write").await;
        let later =
            json!({ "ref": board, "action": "post_later", "input": { "text": "slowly now" } });
        ground.ok(&sam, "call", later).await;
        ground.wait(2000);
        let tree = ground.tree.clone();
        let running = tokio::spawn(async move { tree.tend_once().await });
        ground.door.arrived.acquire().await.unwrap().forget();
        if how == "unshare" {
            ground.unshare(&board, "sam").await;
        } else {
            let off = json!({ "user": "sam", "on": false });
            ground.ok(&ground.dana, "turn_avatar", off).await;
        }
        ground.door.open.add_permits(5);
        running.await.unwrap().unwrap();
        if notes(&ground, &board).await != json!([]) {
            wrong.push(how);
        }
    }
    assert!(wrong.is_empty(), "posted after access ended: {wrong:?}");
}

/// "Asking for access answers the same whether or not there is something."
#[tokio::test(flavor = "multi_thread")]
async fn asking_for_access_tells_nothing() {
    let ground = Ground::new().await;
    let nora = ground.person("Nora").await;
    ground.make("/", "closed", "folder").await;
    let there = ground.text("/closed", "file.txt", "x").await;
    ground.text("/closed", "thrown away.txt", "x").await;
    let away = json!({ "ref": "/closed/thrown away.txt" });
    ground.ok(&ground.dana, "trash", away).await;
    let mut answers = Vec::new();
    for at in [
        there.as_str(),
        "node:nabcdefghjkmnpqr",
        "/closed/file.txt",
        "/closed/nothing",
        "/closed/file.txt/below",
        "/closed/thrown away.txt",
    ] {
        for level in ["read", "admin"] {
            let ask = json!({ "ref": at, "level": level, "message": "please" });
            answers.push((at, ground.run(&nora, "ask_access", ask).await));
        }
    }
    let first = answers[0].1.clone();
    assert!(first.is_ok(), "{first:?}");
    let other = answers.iter().find(|(_, answer)| *answer != first);
    assert_eq!(other, None);
}

/// What a notice says stays as it was then. A folder that was shared under another
/// name, somewhere else, is moved to where the AI can look. Its old name is as little
/// for the AI as its history from before.
#[tokio::test(flavor = "multi_thread")]
async fn a_small_ai_does_not_read_what_something_was_called_elsewhere() {
    let (ground, sam, ai) = mentioned().await;
    let folder = ground.make("/", "letting Kim go", "folder").await;
    ground.share(&folder, "sam", "admin").await;
    ground.wait(10);
    let to = "/avatars/sam/for the AI";
    let moved = json!({ "ref": folder, "to": to, "name": "a plan" });
    ground.ok(&sam, "move", moved).await;
    ground.wait(10);

    // Sam was told, and goes on reading it. The AI sees the folder as it is now.
    let read = ground.ok(&sam, "notices", json!({})).await.to_string();
    assert!(read.contains("Kim"), "Sam was not told: {read}");
    let seen = ground.ok(&ai, "get", json!({ "ref": folder })).await;
    assert_eq!(seen["name"], "a plan");
    let told = ground.ok(&ai, "notices", json!({})).await;
    assert_eq!(told["items"], json!([]), "{told}");
    assert_eq!(ground.ok(&ai, "me", json!({})).await["unseen"], 0);

    // What happens there from now on is for both.
    let board = ground.make_as(&sam, to, "a board", "board").await;
    let dana = json!({ "ref": board, "user": "dana", "level": "write" });
    ground.ok(&sam, "share", dana).await;
    let input = json!({ "who": "sam", "text": "look here" });
    let mention = json!({ "ref": board, "action": "mention", "input": input });
    ground.ok(&ground.dana, "call", mention).await;
    let told = ground.ok(&ai, "notices", json!({})).await.to_string();
    assert!(
        told.contains("look here") && !told.contains("Kim"),
        "{told}"
    );
}
