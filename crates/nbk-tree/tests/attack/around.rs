//! Ways around what was repaired.

use crate::ground::*;
use nbk_driver::{Value, json};

async fn undo(ground: &Ground, who: &nbk_core::Caller, change: &Value) -> Result<Value> {
    let undo = json!({ "changes": [change] });
    ground.run(who, "undo", undo).await
}

/// Carries something home as Sam and takes that back at once. Gives the change
/// that took it back.
async fn there_and_back(ground: &Ground, sam: &nbk_core::Caller, at: &str) -> Value {
    let home = json!({ "ref": at, "to": "/users/sam" });
    let moved = ground.send(sam, "move", home, Some("carry")).await;
    moved.unwrap();
    let undo = json!({ "changes": [], "requests": ["carry"] });
    let undone = ground.ok(sam, "undo", undo).await;
    assert_eq!(undone["skipped"], json!([]), "{undone}");
    undone["by"][0].clone()
}

/// Sam is Admin of a folder for a while. In that time they carry something in it
/// home, and take that back at once. Then Dana leaves them Write. Taking back the
/// taking back must not make them Admin again.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_bring_back_what_was_taken() {
    let mut wrong = Vec::new();
    for left in ["write", "read"] {
        let ground = Ground::new().await;
        let sam = ground.person("Sam").await;
        ground.make("/", "team", "folder").await;
        let plans = ground.make("/team", "plans", "folder").await;
        ground.share("/team", "sam", "admin").await;
        let back = there_and_back(&ground, &sam, &plans).await;
        assert_eq!(ground.at("/team/plans").await, plans);

        ground.share("/team", "sam", left).await;
        ground.text("/team/plans", "new.txt", "for the team").await;
        assert_eq!(ground.level(&sam, &plans).await.as_deref(), Some(left));
        let again = undo(&ground, &sam, &back).await;
        let now = ground.level(&sam, &plans).await;
        if now.as_deref() != Some(left) {
            wrong.push(format!("from {left} to {now:?}: {again:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same with a share that has run out. What ended does not come back.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_outlast_a_share_that_ran_out() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "team", "folder").await;
    let plans = ground.make("/team", "plans", "folder").await;
    ground.share("/team", "sam", "write").await;
    let end = ground.now() + 1000;
    let more = json!({ "ref": plans, "user": "sam", "level": "admin", "until": end });
    ground.ok(&ground.dana, "share", more).await;
    let back = there_and_back(&ground, &sam, &plans).await;
    ground.wait(1000);
    assert_eq!(ground.level(&sam, &plans).await.as_deref(), Some("write"));
    let again = undo(&ground, &sam, &back).await;
    let now = ground.level(&sam, &plans).await;
    assert_eq!(now.as_deref(), Some("write"), "{again:?}");
}

/// "There can be 250 folders in each other." Not more by moving one chain of them
/// to the end of another.
#[tokio::test(flavor = "multi_thread")]
async fn moving_makes_nothing_deeper_than_allowed() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let mut below: Option<String> = None;
    let mut refused = None;
    for chain in 0..3 {
        let first = ground
            .make_as(&sam, "/users/sam", &format!("chain {chain}"), "folder")
            .await;
        let mut last = first.clone();
        for _ in 0..200 {
            last = ground.make_as(&sam, &last, "x", "folder").await;
        }
        if let Some(rest) = below {
            let to = json!({ "ref": rest, "to": last });
            if let Err(e) = ground.run(&sam, "move", to).await {
                refused = Some(e);
                break;
            }
        }
        below = Some(first);
    }
    assert!(refused.is_some(), "about 600 folders in each other");
}
