//! The contract, and what search gets to see of a file.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_files::Files;
use std::sync::Arc;

#[tokio::test]
async fn keeps_the_contract() {
    let sample = |kind| Sample {
        kind,
        create: Value::Null,
        steps: vec![],
    };
    let mut found = problems(Arc::new(Files), vec![sample("folder"), sample("file")]).await;
    // A new folder or file is empty, and no action changes that. So the kit
    // never gets to ask for text. The next test does.
    found.retain(|one| !one.contains("finds no text anywhere"));
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn a_text_can_be_found_by_what_is_in_it() {
    for (bytes, text) in [
        (&b"The roof is done."[..], "The roof is done."),
        (b"\x89PNG\r\n\0\0", ""),
    ] {
        let rig = Rig::create(Arc::new(Files), "file", Value::Null).await;
        let rig = rig.unwrap();
        let cx = rig.cx("sam", Level::Write);
        let blob = cx.put_blob("", bytes.to_vec()).await.unwrap();
        let wrote = Outcome::default().change(Change::Contents(blob));
        rig.save_for_test(&cx, wrote).await.unwrap();
        let cx = rig.cx("sam", Level::Read);
        let found = Files.scrape(&cx, &Item::Contents).await.unwrap();
        assert_eq!((found.len(), found[0].text.as_str()), (1, text));
        assert_eq!(found[0].title, cx.node.name);
    }
}
