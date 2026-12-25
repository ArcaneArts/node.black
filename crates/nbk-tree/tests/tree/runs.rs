//! Work with nobody looking.

use crate::stage::Stage;
use nbk_core::Caller;
use nbk_driver::{Value, json};
use std::time::Duration;

async fn titles(stage: &Stage, list: &str) -> Vec<String> {
    let query = json!({ "ref": list, "query": { "kind": "thing", "limit": 1000 } });
    let found = stage.ok(&stage.dana, "query", query).await;
    let all = found["items"].as_array().unwrap().iter();
    let titles = all.map(|it| it["fields"]["title"].as_str().unwrap().to_owned());
    let mut titles: Vec<_> = titles.collect();
    // What is made in the same millisecond has no order.
    titles.sort();
    titles
}

async fn later(
    stage: &Stage,
    who: &Caller,
    list: &str,
    runner: &str,
    at: i64,
    mine: bool,
) -> Value {
    let input = json!({ "runner": runner, "at": at, "mine": mine });
    let call = json!({ "ref": list, "action": "later", "input": input });
    stage.ok(who, "call", call).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_runner_runs_at_its_time_and_once() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let at = stage.now() + 60_000;
    later(&stage, &stage.dana, &list, "later", at, false).await;
    stage.tree.tend_once().await.unwrap();
    assert!(titles(&stage, &list).await.is_empty(), "it was too early");
    // It survives the end of the program.
    let stage = stage.again();
    stage.wait(60_000);
    for _ in 0..3 {
        stage.tree.tend_once().await.unwrap();
    }
    assert_eq!(titles(&stage, &list).await, [" None 1"]);
    // It remembers what it left for itself.
    later(&stage, &stage.dana, &list, "later", 0, false).await;
    stage.tree.tend_once().await.unwrap();
    assert_eq!(titles(&stage, &list).await, [" None 1", " None 2"]);
    // What a runner does was nobody, so everybody hears of it.
    let unseen = stage
        .ok(&stage.dana, "notices", json!({ "unseen": true }))
        .await;
    assert_eq!(unseen["items"].as_array().unwrap().len(), 2);
    let history = stage
        .ok(&stage.dana, "history", json!({ "ref": list }))
        .await;
    let last = &history["items"][0];
    assert_eq!(
        (&last["who"]["user"], &last["who"]["through"]),
        (&json!(null), &json!(null))
    );
    assert_eq!(last["can_undo"], false);
}

/// Something that waits for one person sees what is theirs, with the access they
/// have by then.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_for_somebody_is_theirs() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Leaver").await);
    let list = stage.make("/", "list", "list").await;
    for (who, user, at) in [(&sam, "sam", 5), (&lee, "leaver", 9)] {
        stage.share(&list, user, "write").await;
        let mark = json!({ "ref": list, "action": "read_to", "input": { "at": at } });
        stage.ok(who, "call", mark).await;
        later(&stage, who, &list, "later", 0, true).await;
    }
    stage
        .ok(
            &stage.dana,
            "unshare",
            json!({ "ref": list, "user": "leaver" }),
        )
        .await;
    for _ in 0..2 {
        stage.tree.tend_once().await.unwrap();
    }
    assert_eq!(titles(&stage, &list).await, ["Sam Some(5) 1"]);
    // The driver was not even asked. It could have sent something.
    let ran = crate::stage::RAN_FOR.lock().unwrap().clone();
    assert!(!ran.contains(&"Leaver".to_owned()));
    let for_sam = ran.iter().filter(|name| *name == "Sam").count();
    assert_eq!(for_sam, 1, "it was asked for once");

    // With Read they can ask for one, and it can do no more than they can.
    stage.share(&list, "leaver", "read").await;
    later(&stage, &lee, &list, "later", 0, true).await;
    stage.tree.tend_once().await.unwrap();
    assert_eq!(titles(&stage, &list).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_can_save_on_the_way() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    later(&stage, &stage.dana, &list, "careful", 0, false).await;
    stage.tree.tend_once().await.unwrap();
    assert_eq!(titles(&stage, &list).await, ["sent"]);
    let history = stage
        .ok(&stage.dana, "history", json!({ "ref": list }))
        .await;
    let changes = history["items"].as_array().unwrap().len();
    assert_eq!(changes, 3, "made, sending, sent");
}

/// It is tried again, later each time, and says so. Everything else goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_runner_that_fails_waits_and_says_so() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    later(&stage, &stage.dana, &list, "broken", 0, false).await;
    later(&stage, &stage.dana, &list, "later", 0, false).await;
    for _ in 0..4 {
        stage.tree.tend_once().await.unwrap();
        stage.wait(20_000);
    }
    assert_eq!(titles(&stage, &list).await.len(), 1);
    let status = stage
        .ok(&stage.dana, "get_status", json!({ "ref": list }))
        .await;
    let why = &status["health"]["stuck"]["why"];
    assert_eq!(why, "not supported: anything", "{status}");
    let trouble = stage.trouble.lock().unwrap().clone();
    assert_eq!(
        trouble
            .iter()
            .filter(|t| t.contains("keeps failing"))
            .count(),
        1,
        "{trouble:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn runners_go_by_the_clock_and_by_what_changed() {
    let stage = Stage::new().await;
    let list = stage.make("/", "busy", "busy").await;
    let count = async |title: &str| {
        let all = titles(&stage, &list).await;
        all.into_iter()
            .find(|t| t.starts_with(title))
            .unwrap_or_default()
    };
    // One of them runs all the time, so the round does not end by itself.
    let round = async || {
        let round = stage.tree.tend_once();
        let _ = tokio::time::timeout(Duration::from_millis(700), round).await;
    };
    round().await;
    assert_eq!(count("clock").await, "clock 1");
    stage.wait(30_000);
    round().await;
    assert_eq!(count("clock").await, "clock 1", "it ran too often");
    // That was a change, and not one of its own.
    assert_eq!(count("after").await, "after 1");
    stage.wait(2_000);
    round().await;
    assert_eq!(
        count("after").await,
        "after 1",
        "it answers to itself forever"
    );
    let add = json!({ "ref": list, "action": "add", "input": { "title": "x" } });
    for _ in 0..3 {
        stage.ok(&stage.dana, "call", add.clone()).await;
    }
    stage.wait(2_000);
    round().await;
    assert_eq!(
        count("after").await,
        "after 2",
        "three changes at once are one run"
    );
    stage.wait(60_000);
    round().await;
    assert_eq!(count("clock").await, "clock 2");
    // In the trash it rests.
    stage.ok(&stage.dana, "trash", json!({ "ref": list })).await;
    stage.wait(120_000);
    round().await;
    stage
        .ok(&stage.dana, "restore", json!({ "ref": list }))
        .await;
    assert_eq!(count("clock").await, "clock 2");
}

/// The program ends, whatever a runner is doing.
#[tokio::test(flavor = "multi_thread")]
async fn runs_end_with_the_program() {
    let stage = Stage::new().await;
    stage.make("/", "busy", "busy").await;
    let tree = stage.tree.clone();
    let tending = tokio::spawn(async move { tree.tend().await });
    tokio::time::sleep(Duration::from_millis(1500)).await;
    tending.abort();
    let _ = tending.await;
    // If one was still running, the runtime would wait for it here forever, and
    // the store would still be open.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let stage = stage.again();
    stage.ok(&stage.dana, "me", json!({})).await;
}

/// A request that comes again gets the answer it got, and the driver is left
/// alone. Otherwise a mail could go out twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_repeated_request_does_not_reach_the_driver() {
    use nbk_core::{Core, Op, Request};
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let send = |action: &str, input: Value| {
        let call = json!({ "ref": list, "action": action, "input": input });
        let op = Op::parse("call", call).unwrap();
        let id = Some("send-1".to_owned());
        stage.tree.run(&stage.dana, Request { op, id })
    };
    let first = send("send", json!({})).await.unwrap();
    // If this reached the driver, it would panic.
    let again = send("misbehave", json!({ "how": "panic" })).await.unwrap();
    let (first, again) = (
        serde_json::to_value(first).unwrap(),
        serde_json::to_value(again).unwrap(),
    );
    assert_eq!(first["change"], again["change"]);
    assert_eq!(titles(&stage, &list).await, ["sent"]);
}
