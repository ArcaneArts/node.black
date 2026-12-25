//! The contract.

use nbk_driver::Value;
use nbk_driver_test::{Sample, problems};
use nbk_files::Files;
use std::sync::Arc;

#[tokio::test]
async fn keeps_the_contract() {
    let sample = |kind| Sample {
        kind,
        create: Value::Null,
        steps: vec![],
    };
    let found = problems(Arc::new(Files), vec![sample("folder"), sample("file")]).await;
    assert_eq!(found, Vec::<String>::new());
}
