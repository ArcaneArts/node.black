//! Attempts to get something into a repository after the right to do that has
//! ended, by somebody who wrote none of it.

use super::*;
use nbk_driver::Body;
use tokio::io::AsyncWriteExt;

/// What a push sends that moves one branch to a commit that is there already.
fn small_push(name: &str, old: Option<&str>, new: &str) -> Vec<u8> {
    let zeros = "0".repeat(40);
    let old = old.unwrap_or(&zeros);
    let line = format!("{old} {new} {name}\0 report-status delete-refs");
    let mut all = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    all.extend(b"PACK\0\0\0\x02\0\0\0\0");
    all.extend(b"\x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e");
    all
}

/// A push on a line that is slow, or that somebody keeps slow on purpose. In the
/// middle of it, `meanwhile` happens. Returns what Git answered.
async fn slow_push(
    place: &Place,
    who: &Caller,
    push: Vec<u8>,
    meanwhile: impl AsyncFnOnce(),
) -> String {
    let (mut send, hear) = tokio::io::duplex(64);
    let ask = Ask {
        method: "POST".into(),
        path: "git-receive-pack".into(),
        query: String::new(),
        headers: vec![],
        body: Body {
            bytes: None,
            from: Box::new(hear),
        },
    };
    let at: Target = "/code".parse().unwrap();
    let mut answer = place.tree.answer(who, &at, ask).await.unwrap();
    // It has arrived, and its first bytes were read.
    send.write_all(&push[..20]).await.unwrap();
    meanwhile().await;
    let _ = send.write_all(&push[20..]).await;
    drop(send);
    let mut said = Vec::new();
    let _ = answer.body.from.read_to_end(&mut said).await;
    String::from_utf8_lossy(&said).into_owned()
}

/// Sam starts a push, and then may not push any more, in each way there is.
/// Whoever took that away was told that it is done.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_push_does_not_outlast_access() {
    let mut wrong = Vec::new();
    for how in ["unshare", "read", "turned off", "cut off", "trashed"] {
        let place = Place::new().await;
        let sam = place.person("Sam", Some("write")).await;
        let (first, repo) = (place.main().await, place.repo().await);
        let push = small_push("refs/heads/late", None, &first);
        let dana = &place.dana;
        let said = slow_push(&place, &sam, push, async || match how {
            "unshare" => {
                let take = json!({ "ref": "/code", "user": "sam" });
                place.ok(dana, "unshare", take).await;
            }
            "read" => {
                let less = json!({ "ref": "/code", "user": "sam", "level": "read" });
                place.ok(dana, "share", less).await;
            }
            "turned off" => {
                let off = json!({ "user": "sam", "on": false });
                place.ok(dana, "turn_avatar", off).await;
            }
            "cut off" => {
                let off = json!({ "id": sam.connection, "on": false });
                place.ok(&sam, "set_connection", off).await;
            }
            _ => {
                place.ok(dana, "trash", json!({ "ref": "/code" })).await;
            }
        })
        .await;
        if repo.branch("late").unwrap().is_some() {
            wrong.push(format!("{how}: it is in, and Git said {said:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Dana protects a branch while a push that would take commits out of it is on
/// its way. "Whether a push may change a branch is asked after everything has
/// arrived."
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_push_does_not_get_around_a_new_rule() {
    let place = Place::new().await;
    let sam = place.person("Sam", Some("write")).await;
    let first = place.main().await;
    let write = json!({
        "ref": "/code/main/a", "action": "write_file", "input": { "text": "one" },
    });
    place.ok(&place.dana, "call", write).await;
    let second = place.main().await;
    let push = small_push("refs/heads/main", Some(&second), &first);
    let said = slow_push(&place, &sam, push, async || {
        let rule = json!({ "branches": "main", "keep_history": true });
        place.call(&place.dana, "add_rule", rule).await.unwrap();
    })
    .await;
    assert_eq!(place.main().await, second, "Git said {said:?}");
}

/// Which branch is the main one is for an Admin to choose. Sam has Write, and
/// takes back what Dana chose.
#[tokio::test(flavor = "multi_thread")]
async fn undo_with_write_does_not_choose_the_main_branch() {
    let place = Place::new().await;
    let sam = place.person("Sam", Some("write")).await;
    let new = json!({ "name": "next" });
    place.call(&place.dana, "make_branch", new).await.unwrap();
    let set = |to: &str| json!({ "name": to });
    let refused = place.call(&sam, "set_main", set("next")).await;
    assert!(
        matches!(refused, Err(Error::NoAccess { .. })),
        "{refused:?}"
    );
    let chosen = place.call(&place.dana, "set_main", set("next")).await;
    let chosen = chosen.unwrap()["change"].clone();
    let undone = place.undo(&sam, &chosen).await;
    let main = place.repo().await.default_branch().unwrap();
    assert_eq!(main, "next", "{undone}");
}
