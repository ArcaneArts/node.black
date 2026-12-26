//! What watchers hear, and what they must not.

use crate::stage::Stage;
use nbk_core::{Caller, Core, Event, Events, op};
use nbk_driver::{Value, json};
use std::time::Duration;

pub async fn watch(stage: &Stage, who: &Caller, input: Value) -> Box<dyn Events> {
    let watch = serde_json::from_value::<op::Watch>(input).unwrap();
    stage.tree.watch(who, watch).await.unwrap()
}

/// Everything heard until it is quiet, in short.
pub async fn heard(events: &mut Box<dyn Events>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(next) = tokio::time::timeout(Duration::from_millis(400), events.next()).await {
        let Some(event) = next else {
            out.push("the end".into());
            break;
        };
        out.push(match event {
            Event::Changed { it, .. } => {
                let who = it.who.user.map_or("nobody".into(), |user| user.name);
                format!("{who} {:?} {}", it.what, it.name)
            }
            Event::Here { who, .. } => {
                let all: Vec<_> = who.into_iter().map(|p| p.user.name).collect();
                format!("here: {}", all.join(", "))
            }
            Event::Live { message, .. } => message,
            Event::Call { call, .. } => {
                let who = call.map(|call| call.who).unwrap_or_default();
                let all: Vec<_> = who.into_iter().map(|one| one.user.name).collect();
                format!("call: {}", all.join(", "))
            }
            Event::Notice { it } => format!("told {}", it.said.id),
            other => format!("{other:?}"),
        });
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn watchers_hear_what_they_may_open_and_nothing_else() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    stage.make("/", "secret", "folder").await;
    let list = stage.make("/work", "list", "list").await;
    stage.share("/work", "sam", "read").await;
    let mut all = watch(&stage, &stage.dana, json!({})).await;
    let mut sams = watch(&stage, &sam, json!({})).await;
    let mut narrow = watch(&stage, &sam, json!({ "on": ["/work/list"] })).await;

    stage.make("/secret", "plan.txt", "text").await;
    stage.make("/work", "a.txt", "text").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "x" } });
    stage.ok(&stage.dana, "call", add).await;
    assert_eq!(
        heard(&mut all).await,
        ["Dana Made plan.txt", "Dana Made a.txt", "Dana Records list"]
    );
    assert_eq!(
        heard(&mut sams).await,
        ["Dana Made a.txt", "Dana Records list"]
    );
    assert_eq!(heard(&mut narrow).await, ["Dana Records list"]);

    // It goes where Sam cannot follow. The new name stays secret.
    let away = json!({ "ref": "/work/a.txt", "to": "/secret", "name": "hidden.txt" });
    stage.ok(&stage.dana, "move", away).await;
    assert_eq!(heard(&mut sams).await, ["Dana Place a.txt"]);
    // From now on it is none of Sam's business.
    let write = json!({ "ref": "/secret/hidden.txt", "text": "x" });
    stage.ok(&stage.dana, "write", write).await;
    assert_eq!(heard(&mut sams).await, [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn losing_access_ends_the_news_at_once() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    let mut events = watch(&stage, &sam, json!({})).await;
    stage.share("/work", "sam", "read").await;
    assert_eq!(
        heard(&mut events).await,
        ["Dana Access work", "Access", "told shared"]
    );
    stage
        .ok(
            &stage.dana,
            "unshare",
            json!({ "ref": "/work", "user": "sam" }),
        )
        .await;
    stage.make("/work", "late", "folder").await;
    assert_eq!(heard(&mut events).await, ["Access"]);

    let off = json!({ "user": "sam", "on": false });
    stage.ok(&stage.dana, "turn_avatar", off).await;
    assert_eq!(heard(&mut events).await, ["the end"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watcher_catches_up_first() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let add = |title: &str| json!({ "ref": list, "action": "add", "input": { "title": title } });
    let first = stage.ok(&stage.dana, "call", add("a")).await;
    stage.ok(&stage.dana, "call", add("b")).await;
    stage.make("/", "later", "folder").await;
    let after = json!({ "after": first["change"] });
    let mut events = watch(&stage, &stage.dana, after).await;
    stage.make("/", "last", "folder").await;
    let expected = ["Dana Records list", "Dana Made later", "Dana Made last"];
    assert_eq!(heard(&mut events).await, expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn people_see_who_is_here_and_typing() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "read").await;
    let mut events = watch(&stage, &sam, json!({ "on": [list] })).await;

    let arrive = json!({ "ref": list, "screen": "1" });
    stage.ok(&stage.dana, "arrive", arrive.clone()).await;
    let here = stage.ok(&sam, "arrive", arrive.clone()).await;
    assert_eq!(here.as_array().unwrap().len(), 2);
    // Saying it again is not news.
    stage.ok(&sam, "arrive", arrive.clone()).await;
    let typing = json!({ "ref": list, "message": "typing", "values": { "for": 3 } });
    stage.ok(&stage.dana, "signal", typing.clone()).await;
    stage.ok(&stage.dana, "leave", arrive.clone()).await;
    assert_eq!(
        heard(&mut events).await,
        ["here: Dana", "here: Dana, Sam", "typing", "here: Sam"]
    );
    // Read is not enough to say something, and nobody hears more than they may.
    assert!(stage.run(&sam, "signal", typing).await.is_err());
    assert!(
        stage
            .run(&lee, "here", json!({ "ref": list }))
            .await
            .is_err()
    );
}

/// How far you have read is yours. Nobody else hears about it, or sees in a
/// folder that you were there.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_yours_alone_makes_no_noise() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "read").await;
    let before = stage.ok(&stage.dana, "get", json!({ "ref": list })).await;
    let mut danas = watch(&stage, &stage.dana, json!({})).await;
    let mut sams = watch(&stage, &sam, json!({})).await;
    stage.wait(60_000);
    let read = json!({ "ref": list, "action": "read_to", "input": { "at": 3 } });
    stage.ok(&sam, "call", read).await;
    // Sam's other devices want to know.
    assert_eq!(heard(&mut sams).await, ["Sam Records list"]);
    assert_eq!(heard(&mut danas).await, [""; 0]);
    let after = stage.ok(&stage.dana, "get", json!({ "ref": list })).await;
    for field in ["changed", "changed_by"] {
        assert_eq!(after[field], before[field], "{field} gives it away");
    }
}
