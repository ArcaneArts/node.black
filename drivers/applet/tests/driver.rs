//! The contract, and what is particular to apps. Running one takes the whole
//! program: `crates/nbk-cli/tests/mcp.rs`.

use nbk_applet::{Applets, GUIDE};
use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;

#[tokio::test]
async fn keeps_the_contract() {
    let sample = Sample {
        kind: "applet",
        create: Value::Null,
        steps: vec![("guide", json!({}))],
    };
    let found = problems(Arc::new(Applets::default()), vec![sample]).await;
    // Trying one needs the process that runs it, which a test of one driver has
    // not got.
    let known = |problem: &String| problem.contains("try");
    let others: Vec<_> = found.into_iter().filter(|one| !known(one)).collect();
    assert_eq!(others, Vec::<String>::new());
}

#[tokio::test]
async fn an_ai_gets_the_guide_with_read() {
    let driver = Arc::new(Applets::default());
    let rig = Rig::create(driver, "applet", Value::Null).await.unwrap();
    let said = rig
        .act(Level::Read, "guide", None, json!({}))
        .await
        .unwrap();
    assert_eq!(said["guide"], GUIDE);
    // It pays for every word. This is about 3,500 of its tokens.
    assert!(GUIDE.split_whitespace().count() < 1_900);
    let tried = rig.act(Level::Read, "try", None, json!({})).await;
    assert!(
        matches!(tried, Err(Error::Unsupported { .. })),
        "without a process of its own nothing may run: {tried:?}"
    );
}

/// What an app could do in here is decided by these two lines.
#[test]
fn an_app_can_only_be_looked_at() {
    let kind = &Applets::default().manifest().kinds[0];
    assert_eq!(kind.sync, SyncWay::File);
    for action in &kind.actions {
        assert_eq!(action.needs, Level::Read, "{}", action.id);
        assert!(!action.can_wait && !action.anyone, "{}", action.id);
    }
    let around: Vec<_> = kind.actions.iter().filter(|a| a.looks_around).collect();
    assert_eq!(around.len(), 1);
    assert_eq!(around[0].id, "try");
}
