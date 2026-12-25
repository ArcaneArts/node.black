//! Several actions in one step.

use crate::stage::Stage;
use nbk_core::{Core, Error, Level, Op, Request};
use nbk_driver::{Value, json};

async fn titles(stage: &Stage, list: &str) -> Vec<String> {
    let ask = json!({ "ref": list, "query": { "kind": "thing" } });
    let all = stage.ok(&stage.dana, "query", ask).await;
    let all = all["items"].as_array().unwrap().iter();
    let mut all: Vec<_> = all
        .map(|it| {
            let fields = &it["fields"];
            format!("{} {}", fields["title"].as_str().unwrap(), fields["count"])
        })
        .collect();
    all.sort();
    all
}

fn add(title: &str) -> Value {
    json!({ "action": "add", "input": { "title": title, "count": 1 }, "name": title })
}

#[tokio::test(flavor = "multi_thread")]
async fn each_action_finds_what_the_ones_before_did() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    stage.wait(1);
    let more = |on: &str| json!({ "action": "count", "on": on });
    let calls = json!([add("a"), add("b"), more("@a"), more("@a"), more("@b")]);
    let done = stage
        .ok(
            &stage.dana,
            "call_all",
            json!({ "ref": list, "calls": calls }),
        )
        .await;
    assert_eq!(done["replies"].as_array().unwrap().len(), 5);
    assert_eq!(titles(&stage, &list).await, ["a 3", "b 2"]);
    // One line in history, and all of it goes at once.
    let history = stage
        .ok(&stage.dana, "history", json!({ "ref": list }))
        .await;
    assert_eq!(history["items"][0]["change"], done["change"]);
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
    assert_eq!(history["items"][0]["said"].as_array().unwrap().len(), 5);
    let undo = json!({ "changes": [done["change"]] });
    stage.ok(&stage.dana, "undo", undo).await;
    assert!(titles(&stage, &list).await.is_empty());
    // `clear` asks for everything there is, also what is only a moment old.
    let calls = json!([add("a"), add("b"), { "action": "clear" }, add("c")]);
    stage
        .ok(
            &stage.dana,
            "call_all",
            json!({ "ref": list, "calls": calls }),
        )
        .await;
    assert_eq!(titles(&stage, &list).await, ["c 1"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn if_one_does_not_work_nothing_happens() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let list = stage.make("/", "list", "list").await;
    let all = |calls: Value| json!({ "ref": list, "calls": calls });
    for (calls, field) in [
        (
            json!([add("a"), { "action": "add", "input": { "title": 1 } }]),
            "calls[1].title",
        ),
        (json!([add("a"), add("forbidden")]), "calls[1].title"),
        // What reached somebody else cannot be taken back with the rest.
        (json!([add("a"), { "action": "send" }]), "calls[1].action"),
        (json!([]), "calls"),
    ] {
        let answer = stage.run(&stage.dana, "call_all", all(calls)).await;
        let named = matches!(&answer, Err(Error::BadInput { field: f, .. }) if f == field);
        assert!(named, "{field}: {answer:?}");
    }
    let missing = json!([add("a"), { "action": "count", "on": "nothing" }]);
    let missing = stage.run(&stage.dana, "call_all", all(missing)).await;
    assert!(
        matches!(missing, Err(Error::NotFound { .. })),
        "{missing:?}"
    );
    assert!(titles(&stage, &list).await.is_empty());

    // Every action asks for its own level.
    stage.share("/list", "sam", "write").await;
    let calls = json!([add("a"), { "action": "clear" }]);
    let no = stage.run(&sam, "call_all", all(calls)).await;
    assert_eq!(
        no,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    );
    stage.share("/list", "sam", "read").await;
    let own = json!([{ "action": "read_to", "input": { "at": 3 } }, { "action": "read_to", "input": { "at": 5 } }]);
    let replies = stage.ok(&sam, "call_all", all(own)).await;
    assert_eq!(
        replies["replies"],
        json!([null, 3]),
        "it did not see its own mark"
    );
    // What is Sam's own is nobody else's business.
    let history = stage
        .ok(&stage.dana, "history", json!({ "ref": list }))
        .await;
    assert_eq!(history["items"][0]["what"], "access");
    let no = stage.run(&sam, "call_all", all(json!([add("a")]))).await;
    assert_eq!(
        no,
        Err(Error::NoAccess {
            needs: Level::Write
        })
    );
    assert!(titles(&stage, &list).await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_step_that_is_sent_twice_is_done_once() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let input = json!({ "ref": list, "calls": [add("a"), add("b")] });
    let request = Request {
        op: Op::parse("call_all", input).unwrap(),
        id: Some("import-1".into()),
    };
    let one = stage.tree.run(&stage.dana, request.clone()).await.unwrap();
    let two = stage.tree.run(&stage.dana, request).await.unwrap();
    assert_eq!(one, two);
    assert_eq!(titles(&stage, &list).await, ["a 1", "b 1"]);

    // Also if it could not be done again, because it removed what it is about.
    let ask = json!({ "ref": list, "query": { "kind": "thing" } });
    let all = stage.ok(&stage.dana, "query", ask).await;
    let first = all["items"][0]["id"].clone();
    let calls = json!([{ "action": "count", "on": first }, { "action": "clear" }]);
    let request = Request {
        op: Op::parse("call_all", json!({ "ref": list, "calls": calls })).unwrap(),
        id: Some("import-2".into()),
    };
    let one = stage.tree.run(&stage.dana, request.clone()).await.unwrap();
    let two = stage.tree.run(&stage.dana, request).await.unwrap();
    assert_eq!(one, two);
    assert!(titles(&stage, &list).await.is_empty());
}
