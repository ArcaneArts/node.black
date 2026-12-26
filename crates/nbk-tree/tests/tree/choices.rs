//! What somebody chose for themselves: on all of their devices, and for nobody
//! else.

use crate::stage::Stage;
use nbk_core::{Caller, Core, Error, Event, Level, op};
use nbk_driver::{Value, json};
use std::time::Duration;

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;

async fn has(stage: &Stage, who: &Caller) -> Value {
    stage.ok(who, "get_choices", json!({})).await["values"].clone()
}

async fn choose(stage: &Stage, who: &Caller, values: Value) -> Value {
    let input = json!({ "values": values });
    stage.ok(who, "set_choices", input).await["values"].clone()
}

/// The same, for something that waited for a connection.
async fn late(stage: &Stage, who: &Caller, values: Value, ago: i64) -> Value {
    let input = json!({ "values": values, "ago": ago });
    stage.ok(who, "set_choices", input).await["values"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_choice_stays_with_the_account() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    assert_eq!(has(&stage, &sam).await, json!({}));
    choose(
        &stage,
        &sam,
        json!({ "contrast": true, "open/json": "code" }),
    )
    .await;
    // What is left out stays, and null takes one back.
    let now = choose(
        &stage,
        &sam,
        json!({ "open/yaml": "form", "contrast": null }),
    )
    .await;
    let all = json!({ "open/json": "code", "open/yaml": "form" });
    assert_eq!((&now, &has(&stage, &sam).await), (&all, &all));
    // Nobody else, also not whoever runs everything.
    assert_eq!(has(&stage, &lee).await, json!({}));
    assert_eq!(has(&stage, &stage.dana).await, json!({}));
    // It leaves no trace that others could find.
    for who in [&stage.dana, &lee] {
        for (op, input) in [
            ("activity", json!({ "user": "sam" })),
            ("history", json!({ "ref": "/users/sam" })),
            ("changes", json!({ "after": 0 })),
            ("users", json!({})),
        ] {
            if let Ok(said) = stage.run(who, op, input).await {
                let said = said.to_string();
                assert!(
                    !said.contains("open/json") && !said.contains("contrast"),
                    "{op}: {said}"
                );
            }
        }
    }
    let stage = stage.again();
    assert_eq!(has(&stage, &sam).await, all);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_devices_that_were_away_both_bring_what_they_have() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.wait(10 * DAY);
    // Different names never get in each other's way.
    late(&stage, &sam, json!({ "pin/a": 1 }), 3 * HOUR).await;
    late(&stage, &sam, json!({ "pin/b": 2 }), 5 * HOUR).await;
    assert_eq!(has(&stage, &sam).await, json!({ "pin/a": 1, "pin/b": 2 }));
    // For the same one, the later choice stays, in whatever order they arrive.
    late(&stage, &sam, json!({ "pin/a": 7 }), 4 * HOUR).await;
    assert_eq!(has(&stage, &sam).await["pin/a"], 1);
    late(&stage, &sam, json!({ "pin/a": 8 }), 2 * HOUR).await;
    assert_eq!(has(&stage, &sam).await["pin/a"], 8);
    // One of several can be too late, and the others count.
    let now = late(&stage, &sam, json!({ "pin/a": 9, "pin/c": 3 }), 3 * HOUR).await;
    assert_eq!(now, json!({ "pin/a": 8, "pin/b": 2, "pin/c": 3 }));
    // What was taken back since does not come back.
    choose(&stage, &sam, json!({ "pin/b": null })).await;
    late(&stage, &sam, json!({ "pin/b": 5 }), HOUR).await;
    assert_eq!(has(&stage, &sam).await, json!({ "pin/a": 8, "pin/c": 3 }));
    // Choosing the same thing again is a choice, and makes it the later one.
    stage.wait(HOUR);
    choose(&stage, &sam, json!({ "pin/c": 3 })).await;
    late(&stage, &sam, json!({ "pin/c": 4 }), 1).await;
    assert_eq!(has(&stage, &sam).await["pin/c"], 3);
}

/// The clock of a server can be set back, such as after it was moved.
#[tokio::test(flavor = "multi_thread")]
async fn a_choice_made_now_counts_whatever_the_clock_says() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.wait(DAY);
    choose(&stage, &sam, json!({ "contrast": true })).await;
    stage.wait(-DAY);
    choose(&stage, &sam, json!({ "contrast": false })).await;
    assert_eq!(has(&stage, &sam).await, json!({ "contrast": false }));
    late(&stage, &sam, json!({ "contrast": true }), i64::MAX).await;
    assert_eq!(has(&stage, &sam).await, json!({ "contrast": false }));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_ones_own_devices_hear_of_it() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let small = stage.connected(&sam, None, "write", Some(&["/users/sam"]));
    let small = small.await;
    let watch = async |who: &Caller| {
        let all = op::Watch {
            on: vec![],
            after: None,
        };
        stage.tree.watch(who, all).await.unwrap()
    };
    let mut own = watch(&sam).await;
    let mut others = [
        watch(&lee).await,
        watch(&stage.dana).await,
        watch(&small).await,
    ];
    choose(&stage, &sam, json!({ "contrast": true })).await;
    let heard = async { while own.next().await != Some(Event::Choices) {} };
    let heard = tokio::time::timeout(Duration::from_secs(20), heard).await;
    assert!(heard.is_ok(), "Sam's other device was not told");
    // Something that everybody hears comes after it.
    stage.ok(&sam, "set_status", json!({ "text": "Hi" })).await;
    for watching in &mut others {
        loop {
            let next = tokio::time::timeout(Duration::from_secs(20), watching.next());
            match next.await.expect("nobody heard of the status") {
                Some(Event::People) => break,
                Some(Event::Choices) => panic!("somebody else heard of a choice"),
                _ => {}
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_with_some_folders_neither_sees_nor_makes_choices() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    choose(&stage, &sam, json!({ "pin/secret": 1 })).await;
    let small = stage.connected(&sam, None, "write", Some(&["/users/sam"]));
    let small = small.await;
    let reads = stage.connected(&sam, None, "read", None).await;
    let writes = stage.connected(&sam, None, "write", None).await;
    let set = json!({ "values": { "contrast": true } });
    let no = |needs| Err(Error::NoAccess { needs });
    let seen = stage.run(&small, "get_choices", json!({})).await;
    assert_eq!(seen, no(Level::Read));
    for ai in [&small, &reads] {
        let done = stage.run(ai, "set_choices", set.clone()).await;
        assert_eq!(done, no(Level::Write));
    }
    assert_eq!(has(&stage, &reads).await, json!({ "pin/secret": 1 }));
    // One with everything can do what Sam can do on a screen.
    stage.ok(&writes, "set_choices", set).await;
    assert_eq!(has(&stage, &sam).await["contrast"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_choice_is_small_and_has_a_plain_name() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let many: serde_json::Map<_, _> = (0..501).map(|n| (format!("n{n}"), json!(n))).collect();
    for wrong in [
        json!({ "": 1 }),
        json!({ "Contrast": 1 }),
        json!({ "with space": 1 }),
        json!({ "x".repeat(101): 1 }),
        json!({ "fine": 1, "large": "x".repeat(5000) }),
        Value::from(many),
    ] {
        let done = stage.run(&sam, "set_choices", json!({ "values": wrong }));
        let done = done.await;
        assert!(matches!(done, Err(Error::BadInput { .. })), "{done:?}");
    }
    // All or none.
    assert_eq!(has(&stage, &sam).await, json!({}));
}
