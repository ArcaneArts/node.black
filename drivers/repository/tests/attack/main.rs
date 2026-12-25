//! Attempts to get around what an Admin protected, by somebody who wrote none of
//! it. "The rules hold for pushes and for every action."

use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_repository::Repositories;
use std::sync::Arc;

async fn start(rule: Value) -> Rig {
    let driver = Arc::new(Repositories::default());
    let made = Rig::create(driver, "repository", json!({ "readme": true }));
    let rig = made.await.unwrap();
    for text in ["one", "two"] {
        let write = json!({ "text": text });
        rig.act(Level::Write, "write_file", Some("main/a.txt"), write)
            .await
            .unwrap();
    }
    rig.act(Level::Admin, "add_rule", None, rule).await.unwrap();
    rig
}

fn tip(rig: &Rig, branch: &str) -> Option<String> {
    let name = format!("refs/heads/{branch}");
    let tips = rig.records("tip");
    let tip = tips.iter().find(|tip| tip.text("name") == name);
    tip.map(|tip| tip.text("commit").to_owned())
}

async fn act(rig: &Rig, action: &str, input: Value) -> Result<Value> {
    rig.act(Level::Write, action, None, input).await
}

/// What a file on a branch says.
async fn text(rig: &Rig, at: &str) -> String {
    let driver = Repositories::default();
    let body = driver.read(&rig.cx("sam", Level::Read), at).await;
    let mut out = String::new();
    let mut from = body.unwrap().from;
    tokio::io::AsyncReadExt::read_to_string(&mut from, &mut out)
        .await
        .unwrap();
    out
}

/// "Commits cannot be taken out." Taking back the change that put them there
/// takes them out as well.
#[tokio::test]
async fn undo_takes_no_commits_out_of_a_protected_branch() {
    let rig = start(json!({ "branches": "main", "keep_history": true, "keep": true })).await;
    let write = json!({ "text": "three" });
    rig.act(Level::Write, "write_file", Some("main/a.txt"), write)
        .await
        .unwrap();
    let before = tip(&rig, "main");
    let undone = rig.undo_by_driver().await;
    assert_eq!(tip(&rig, "main"), before, "{undone:?}");
}

/// "It changes only through a pull request." Removing a branch and making it
/// again somewhere else changes it, and so does giving its name to another one.
#[tokio::test]
async fn a_protected_branch_is_not_replaced_by_another() {
    let mut wrong = Vec::new();
    for rule in ["through_pull", "keep_history"] {
        for way in ["remove", "rename"] {
            let rig = start(json!({ "branches": "release", rule: true })).await;
            act(&rig, "make_branch", json!({ "name": "release" }))
                .await
                .unwrap();
            let first = tip(&rig, "release");
            let old = act(&rig, "commits", json!({ "from": ["main"] })).await;
            let old = old.unwrap()["rows"][2]["id"].clone();
            let evil = json!({ "name": "evil", "from": old });
            act(&rig, "make_branch", evil).await.unwrap();
            let edit = json!({ "text": "nobody looked at this" });
            rig.act(Level::Write, "write_file", Some("evil/a.txt"), edit)
                .await
                .unwrap();
            let _ = match way {
                "remove" => act(&rig, "remove_branch", json!({ "name": "release" })).await,
                _ => {
                    let away = json!({ "name": "release", "to": "old" });
                    act(&rig, "rename_branch", away).await
                }
            };
            let take = json!({ "name": "evil", "to": "release" });
            let _ = act(&rig, "rename_branch", take).await;
            if tip(&rig, "release") != first {
                wrong.push(format!("{rule}, by {way}"));
            }
        }
    }
    assert!(wrong.is_empty(), "the branch is another one: {wrong:?}");
}

/// Dana approved a commit, and a new one needs a new approval. Eve merges it,
/// and answers a conflict with something that Dana has never seen.
#[tokio::test]
async fn what_goes_in_with_an_approval_is_what_was_approved() {
    let rule = json!({
        "branches": "main", "through_pull": true, "approvals": 1, "fresh": true,
    });
    let rig = start(json!({ "branches": "nothing", "keep": true })).await;
    act(&rig, "make_branch", json!({ "name": "side" }))
        .await
        .unwrap();
    for (at, text) in [("side/a.txt", "good"), ("main/a.txt", "other")] {
        let write = json!({ "text": text });
        rig.act(Level::Write, "write_file", Some(at), write)
            .await
            .unwrap();
    }
    rig.act(Level::Admin, "add_rule", None, rule).await.unwrap();
    let open = json!({ "title": "Side", "from": "side", "into": "main" });
    act(&rig, "open_pull", open).await.unwrap();
    let pull = rig.records("pull")[0].id.clone();
    let says = json!({ "says": "approved" });
    rig.act_as("dana", Level::Write, "review", Some(&pull), says)
        .await
        .unwrap();
    let solved = json!([{ "files": [{ "path": "a.txt", "text": "a back door" }] }]);
    let merge = json!({ "how": "merge", "solved": solved });
    let merged = rig.act_as("eve", Level::Write, "merge_pull", Some(&pull), merge);
    let merged = merged.await;
    let main = text(&rig, "main/a.txt").await;
    assert!(!main.contains("back door"), "{merged:?}: main has {main}");
}
