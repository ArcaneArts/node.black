//! The contract, and what is particular to notes.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_example_note::Notes;
use std::sync::Arc;

fn sample() -> Sample {
    let steps = vec![
        ("append", json!({ "line": "Buy milk" })),
        ("append", json!({ "line": "Call Lee" })),
    ];
    Sample {
        kind: "example_note",
        create: Value::Null,
        steps,
    }
}

#[tokio::test]
async fn keeps_the_contract() {
    let found = problems(Arc::new(Notes), vec![sample()]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn lives_on_the_real_core() {
    let found = nbk_tree_test::problems(Arc::new(Notes), vec![sample()]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn storage_is_measured_without_asking_the_driver() {
    let rig = Rig::create(Arc::new(Notes), "example_note", Value::Null)
        .await
        .unwrap();
    rig.act(Level::Write, "append", None, json!({ "line": "four" }))
        .await
        .unwrap();
    assert_eq!(rig.storage(), [("text".to_owned(), 5)].into());
    rig.undo();
    assert!(rig.storage().is_empty());
}
