//! The contract, and what is particular to notes.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_notes::Notes;
use std::sync::Arc;

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    let steps = vec![
        (
            "add",
            json!({ "text": "# Plan\n\n- [ ] Buy rope\n- [ ] Call [Lee](node:lee)" }),
        ),
        (
            "add",
            json!({ "text": "- [ ] Paint the raft", "under": "Plan" }),
        ),
        ("tick", json!({ "item": "buy rope" })),
        ("tick", json!({ "item": "Buy rope", "done": false })),
        ("replace", json!({ "old": "Paint", "new": "Mend" })),
        ("replace", json!({ "old": " the raft" })),
    ];
    let sample = Sample {
        kind: "note",
        create: Value::Null,
        steps,
    };
    assert_eq!(
        problems(Arc::new(Notes), vec![sample.clone()]).await,
        Vec::<String>::new()
    );
    let found = nbk_tree_test::problems(Arc::new(Notes), vec![sample]).await;
    assert_eq!(found, Vec::<String>::new());
}

async fn note(steps: &[(&str, Value)]) -> Result<Rig> {
    let rig = Rig::create(Arc::new(Notes), "note", Value::Null).await?;
    for (action, input) in steps {
        rig.act(Level::Write, action, None, input.clone()).await?;
    }
    Ok(rig)
}

async fn says(steps: &[(&str, Value)]) -> String {
    let rig = note(steps).await.unwrap();
    String::from_utf8(
        rig.cx("sam", Level::Read)
            .contents()
            .await
            .unwrap()
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn adding_leaves_the_rest_alone() {
    let start = "# Boats\n\n* one\n* two\n\n\n## Later  \n\nWords *here*\n";
    let begin = ("add", json!({ "text": start }));
    let add = |input| [begin.clone(), ("add", input)];
    assert_eq!(
        says(&add(json!({ "text": "More." }))).await,
        "# Boats\n\n* one\n* two\n\n\n## Later  \n\nWords *here*\n\nMore.\n"
    );
    assert_eq!(
        says(&add(json!({ "text": "Soon", "under": "later" }))).await,
        "# Boats\n\n* one\n* two\n\n\n## Later  \n\nWords *here*\n\nSoon\n"
    );
    assert_eq!(
        says(&add(json!({ "text": "- milk", "under": "Shopping" }))).await,
        "# Boats\n\n* one\n* two\n\n\n## Later  \n\nWords *here*\n\n## Shopping\n\n- milk\n"
    );
}

#[tokio::test]
async fn one_more_thing_in_a_list_goes_right_below_it() {
    let start = "## Shopping\n\n- rope\n- [ ] paint\n\n## Later\n\n1. rest\n";
    let begin = ("add", json!({ "text": start }));
    let add = |input| [begin.clone(), ("add", input)];
    assert_eq!(
        says(&add(json!({ "text": "- milk", "under": "shopping" }))).await,
        "## Shopping\n\n- rope\n- [ ] paint\n- milk\n\n## Later\n\n1. rest\n"
    );
    assert_eq!(
        says(&add(json!({ "text": "2. sleep" }))).await,
        "## Shopping\n\n- rope\n- [ ] paint\n\n## Later\n\n1. rest\n2. sleep\n"
    );
    assert_eq!(
        says(&add(json!({ "text": "Words.", "under": "## Shopping" }))).await,
        "## Shopping\n\n- rope\n- [ ] paint\n\nWords.\n\n## Later\n\n1. rest\n"
    );
}

#[tokio::test]
async fn ticking_finds_the_task_that_is_meant() {
    let begin = (
        "add",
        json!({ "text": "- [ ] Rope\n  - [ ] Red rope\n- [x] Rope\n- [ ] Paint **now**" }),
    );
    let tick = |input| [begin.clone(), ("tick", input)];
    assert_eq!(
        says(&tick(json!({ "item": "rope" }))).await,
        "- [x] Rope\n  - [ ] Red rope\n- [x] Rope\n- [ ] Paint **now**\n"
    );
    assert_eq!(
        says(&tick(json!({ "item": "paint now" }))).await,
        "- [ ] Rope\n  - [ ] Red rope\n- [x] Rope\n- [x] Paint **now**\n"
    );
    let wrong = note(&tick(json!({ "item": "sail" }))).await.err().unwrap();
    assert!(wrong.to_string().contains("no task"), "{wrong}");
    let many = note(&tick(json!({ "item": "p" }))).await.err().unwrap();
    assert!(many.to_string().contains("Red rope"), "{many}");
}

#[tokio::test]
async fn words_are_replaced_only_where_that_is_clear() {
    let begin = ("add", json!({ "text": "one two one" }));
    let replace = |input| [begin.clone(), ("replace", input)];
    let twice = note(&replace(json!({ "old": "one", "new": "1" }))).await;
    assert!(twice.err().unwrap().to_string().contains("2 times"));
    let gone = note(&replace(json!({ "old": "three", "new": "3" }))).await;
    assert!(gone.err().unwrap().to_string().contains("not in this note"));
    assert_eq!(
        says(&replace(json!({ "old": "one", "new": "1", "all": true }))).await,
        "1 two 1\n"
    );
}

#[tokio::test]
async fn the_search_sees_words_links_and_tags() {
    let text = "---\ntitle: x\ntags: [Boats, 'on water']\n---\n# The **raft**\n\nSee [the plan](node:k29x) and \
                ![Harbor](node:c4l), again [here](node:k29x). #ideas/new, not #1.\n\n```sh\n#!/bin/sh # no tag\n```\n\n\
                | Boat | People |\n| --- | --- |\n| Raft | 2 |\n\n- [ ] one\n  - [x] two\n\n![](https://example.org/a.png)";
    let rig = note(&[("add", json!({ "text": text }))]).await.unwrap();
    let found = Notes
        .scrape(&rig.cx("sam", Level::Read), &Item::Contents)
        .await
        .unwrap();
    let [piece] = &found[..] else {
        panic!("{found:?}")
    };
    assert_eq!(piece.links, ["node:k29x", "node:c4l"]);
    assert_eq!(
        piece.facts["tag"],
        json!(["boats", "on water", "ideas/new"])
    );
    assert_eq!(piece.facts["has"], json!(["link", "picture"]));
    assert_eq!(piece.facts["done"], json!(false));
    assert_eq!(
        piece.text,
        "The raft\nSee the plan and Harbor, again here. #ideas/new, not #1.\n#!/bin/sh # no tag\n\
         Boat People\nRaft 2\none\ntwo"
    );
    let stats = Notes.stats(&rig.cx("sam", Level::Read)).await.unwrap();
    let of = |id: &str| {
        stats
            .iter()
            .find(|stat| stat.id == id)
            .map(|stat| stat.count)
    };
    assert_eq!((of("open"), of("done")), (Some(1), Some(1)));
}

/// The screens are made for one manifest. This keeps the copy they have in step
/// with the driver.
#[test]
fn the_screens_know_this_manifest() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/web/stand-in/manifest.json");
    let now = serde_json::to_string_pretty(&Notes.manifest()).unwrap() + "\n";
    if std::env::var_os("UPDATE").is_some() {
        std::fs::write(path, &now).unwrap();
    }
    assert!(
        std::fs::read_to_string(path).unwrap_or_default() == now,
        "run this again with UPDATE=1 to give the screens the new manifest"
    );
}
