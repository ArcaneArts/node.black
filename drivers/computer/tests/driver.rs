//! What the driver keeps about a computer.

use nbk_computer::{COMPUTER, Computers};
use nbk_driver::*;
use nbk_driver_test::{Rig, Sample};
use std::sync::Arc;

fn samples() -> Vec<Sample> {
    vec![Sample {
        kind: COMPUTER,
        create: Value::Null,
        steps: vec![("set_tags", json!({ "tags": ["gpu", "Office"] }))],
    }]
}

async fn computer() -> Rig {
    let rig = Rig::create(Arc::new(Computers), COMPUTER, Value::Null).await;
    rig.unwrap()
}

fn it(rig: &Rig) -> Record {
    rig.records("about").remove(0)
}

async fn hear(rig: &Rig, news: DialNews) {
    let news = serde_json::to_value(news).unwrap();
    rig.tell("news", news).await.unwrap();
}

#[tokio::test]
async fn it_passes_what_every_driver_has_to() {
    let found = nbk_driver_test::problems(Arc::new(Computers), samples()).await;
    assert_eq!(found, [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_works_on_the_real_core() {
    let found = nbk_tree_test::problems(Arc::new(Computers), samples()).await;
    assert_eq!(found, [""; 0]);
}

#[tokio::test]
async fn tags_are_small_sorted_and_there_once() {
    let rig = computer().await;
    let tags = |tags: Value| json!({ "tags": tags });
    let done = rig.act(
        Level::Write,
        "set_tags",
        None,
        tags(json!(["GPU", " office", "gpu"])),
    );
    done.await.unwrap();
    assert_eq!(it(&rig).fields["tags"], json!(["gpu", "office"]));
    for wrong in ["", "two words", "a,b", "\u{1b}[2J"] {
        let done = rig
            .act(Level::Write, "set_tags", None, tags(json!([wrong])))
            .await;
        assert!(matches!(done, Err(Error::BadInput { .. })), "{wrong:?}");
    }
}

#[tokio::test]
async fn it_keeps_what_the_computer_says_and_nothing_else() {
    let rig = computer().await;
    let said = json!({
        "system": "linux", "cores": 16, "own": ["linux", "arm64"],
        // Not ours, of the wrong sort, and somebody else's.
        "surprise": "x", "memory": "a lot", "tags": ["admin"], "key": "mine",
    });
    let Value::Object(said) = said else {
        unreachable!()
    };
    hear(&rig, DialNews::About { it: said }).await;
    let now = it(&rig);
    assert_eq!(now.text("system"), "linux");
    assert_eq!(now.number("cores"), Some(16));
    assert_eq!(now.fields["tags"], json!([]));
    for missing in ["surprise", "memory", "key"] {
        assert!(!now.fields.contains_key(missing), "{missing}");
    }
}

#[tokio::test]
async fn joining_and_being_cut_off_are_in_the_activity_list() {
    let rig = computer().await;
    let joined = DialNews::Joined {
        by: "sam".into(),
        key: "ab12-cd34".into(),
        at: 5,
    };
    hear(&rig, joined).await;
    assert_eq!(it(&rig).text("joined_by"), "sam");
    hear(&rig, DialNews::CutOff).await;
    assert!(!it(&rig).fields.contains_key("key"));
}
