//! Searching on the real core. What the index itself does is tested in
//! `nbk-search`. This is about what the tree tells it, and what it answers.

use crate::stage::Stage;
use nbk_core::{Caller, Error};
use nbk_driver::{Value, json};
use nbk_search::Index;
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;

/// A stage that can be searched, with a few things on it.
async fn stage() -> (Stage, TempDir) {
    let stage = Stage::new().await;
    let folder = tempfile::tempdir().unwrap();
    search(&stage, folder.path());
    stage.make("/", "Projects", "folder").await;
    let plan = stage
        .make("/Projects", "Harbor plan.md", "example_note")
        .await;
    let text = "Paint the pier.\nThe crane comes in spring, says Zoë.";
    stage
        .ok(&stage.dana, "write", json!({ "ref": plan, "text": text }))
        .await;
    let list = stage.make("/Projects", "Things to do", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "Order a new anchor" } });
    stage.ok(&stage.dana, "call", add).await;
    (stage, folder)
}

pub fn search(stage: &Stage, folder: &Path) {
    let index = Index::open(&folder.join("search.db")).unwrap();
    stage.tree.search_with(index).unwrap();
}

/// Waits until the index has read everything.
pub async fn settle(stage: &Stage) {
    loop {
        let progress = stage.tree.indexed().await.unwrap().unwrap();
        if progress.waiting == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The titles of what somebody finds, best first.
async fn find(stage: &Stage, who: &Caller, text: &str) -> Vec<String> {
    let page = stage.ok(who, "search", json!({ "text": text })).await;
    titles(&page["items"], "title")
}

fn titles(all: &Value, field: &str) -> Vec<String> {
    let all = all.as_array().unwrap().iter();
    all.map(|it| it[field].as_str().unwrap().to_owned())
        .collect()
}

async fn names(stage: &Stage, who: &Caller, ask: Value) -> Vec<String> {
    titles(&stage.ok(who, "suggest", ask).await, "name")
}

#[tokio::test(flavor = "multi_thread")]
async fn it_finds_nodes_texts_and_records() {
    let (stage, _folder) = stage().await;
    settle(&stage).await;
    let dana = &stage.dana;
    assert_eq!(find(&stage, dana, "harbor").await, ["Harbor plan.md"]);
    assert_eq!(find(&stage, dana, "crane zoe").await, ["Harbor plan.md"]);
    assert_eq!(find(&stage, dana, "anchor").await, ["Order a new anchor"]);
    assert_eq!(
        find(&stage, dana, "from:dana pier").await,
        ["Harbor plan.md"]
    );
    let page = stage.ok(dana, "search", json!({ "text": "anchor" })).await;
    let hit = &page["items"][0];
    assert!(hit["ref"].as_str().unwrap().contains("#thing/"), "{hit}");
    assert_eq!(hit["entry"]["name"], "Things to do");
    assert_eq!(hit["entry"]["above"][1]["name"], "Projects");
    assert_eq!(hit["title_marks"], json!([[12, 18]]));
    let page = stage.ok(dana, "search", json!({ "text": "crane" })).await;
    let hit = &page["items"][0];
    assert_eq!(
        hit["text"],
        "Paint the pier. The crane comes in spring, says Zoë."
    );
    assert_eq!((&hit["marks"], &hit["at"]), (&json!([[20, 25]]), &json!(0)));
    // Only below a folder, and only one kind.
    let under = json!({ "text": "harbor", "under": "/users" });
    assert_eq!(stage.ok(dana, "search", under).await["items"], json!([]));
    let kind = json!({ "text": "pier", "kind": "list" });
    assert_eq!(stage.ok(dana, "search", kind).await["items"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_finds_what_they_cannot_open() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    let diary = json!({ "in": "/users/sam", "name": "Sams harbor diary.note" });
    stage.ok(&sam, "create", diary).await;
    settle(&stage).await;
    assert!(find(&stage, &sam, "harbor").await == ["Sams harbor diary.note"]);
    assert_eq!(
        find(&stage, &stage.dana, "diary").await,
        [""; 0],
        "running it all opens nothing"
    );
    // Each of these counts from the moment it is answered.
    stage.share("/Projects", "sam", "read").await;
    assert_eq!(find(&stage, &sam, "anchor").await.len(), 1);
    assert_eq!(find(&stage, &sam, "harbor").await.len(), 2);
    let limit = json!({ "ref": "/Projects/Things to do", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    assert!(find(&stage, &sam, "anchor").await.is_empty());
    assert!(
        names(&stage, &sam, json!({ "text": "thin" }))
            .await
            .is_empty()
    );
    let shown = json!({ "text": "x", "under": "/Projects/Things to do" });
    let closed = stage.run(&sam, "search", shown).await;
    assert!(matches!(closed, Err(Error::NoAccess { .. })), "{closed:?}");
    stage
        .ok(
            &stage.dana,
            "trash",
            json!({ "ref": "/Projects/Harbor plan.md" }),
        )
        .await;
    assert_eq!(find(&stage, &sam, "harbor").await.len(), 1);
    stage
        .ok(
            &stage.dana,
            "unshare",
            json!({ "ref": "/Projects", "user": "sam" }),
        )
        .await;
    assert!(
        names(&stage, &sam, json!({ "text": "proj" }))
            .await
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_finds_only_what_it_may_use() {
    let (stage, _folder) = stage().await;
    stage.make("/", "Harbor", "folder").await;
    let all = stage.connected(&stage.dana, None, "read", None).await;
    let some = stage
        .connected(&stage.dana, None, "read", Some(&["/Projects"]))
        .await;
    let claude = stage.avatar("Claude").await;
    settle(&stage).await;
    assert_eq!(find(&stage, &all, "harbor").await.len(), 2);
    assert_eq!(find(&stage, &some, "harbor").await, ["Harbor plan.md"]);
    assert!(find(&stage, &claude, "harbor").await.is_empty());
    stage.share("/Projects", "claude", "read").await;
    assert_eq!(find(&stage, &claude, "harbor").await, ["Harbor plan.md"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn personal_records_are_found_by_whoever_they_belong_to() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    stage.share("/Projects", "sam", "read").await;
    let read =
        json!({ "ref": "/Projects/Things to do", "action": "read_to", "input": { "at": 4242 } });
    stage.ok(&sam, "call", read).await;
    settle(&stage).await;
    assert_eq!(find(&stage, &sam, "4242").await, ["read up to 4242"]);
    assert!(find(&stage, &stage.dana, "4242").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_cannot_tell_what_is_personal_through_a_text() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    stage.share("/Projects", "sam", "read").await;
    let call = |action: &str, input: Value| json!({ "ref": "/Projects/Things to do", "action": action, "input": input });
    stage
        .ok(&sam, "call", call("read_to", json!({ "at": 4242 })))
        .await;
    stage
        .ok(&stage.dana, "call", call("add", json!({ "title": "nosy" })))
        .await;
    settle(&stage).await;
    assert_eq!(
        find(&stage, &stage.dana, "nosy").await,
        ["nosy"],
        "it was read"
    );
    assert!(find(&stage, &stage.dana, "4242").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_with_words_of_another_record_changes_with_it() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    let at = "/Projects/Things to do";
    let vote =
        json!({ "kind": "vote", "id": "v1", "fields": { "by": stage.dana.user, "yes": true } });
    let merge = |change: Value| json!({ "ref": at, "base": 0, "changes": [change] });
    stage
        .ok(&stage.dana, "merge", merge(json!({ "put": vote })))
        .await;
    settle(&stage).await;
    assert_eq!(
        find(&stage, &stage.dana, "vote anchor").await,
        ["vote on Order a new anchor"]
    );
    let all = json!({ "ref": at, "query": { "kind": "thing", "limit": 9 } });
    let id = stage.ok(&stage.dana, "query", all).await["items"][0]["id"].clone();
    let fields = json!({ "title": "Buy rope" });
    let patch = json!({ "patch": { "kind": "thing", "id": id, "fields": fields } });
    stage.ok(&stage.dana, "merge", merge(patch)).await;
    stage.share("/Projects", "sam", "read").await;
    assert!(find(&stage, &sam, "anchor").await.is_empty(), "at once");
    settle(&stage).await;
    assert!(
        find(&stage, &sam, "anchor").await.is_empty(),
        "and for good"
    );
    assert_eq!(find(&stage, &sam, "vote rope").await, ["vote on Buy rope"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn names_are_suggested_with_the_last_ones_first() {
    let (stage, _folder) = stage().await;
    stage.person("Paula").await;
    stage.make("/Projects", "Plan B", "folder").await;
    settle(&stage).await;
    let dana = &stage.dana;
    let all = stage.ok(dana, "suggest", json!({ "text": "p" })).await;
    let first = titles(&all, "name");
    for name in ["Paula", "Projects", "Plan B"] {
        assert!(first.iter().any(|it| it == name), "{name} in {first:?}");
    }
    let paula = all
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["name"] == "Paula")
        .unwrap();
    assert_eq!(paula["user"]["name"], "Paula");
    let people = json!({ "text": "p", "what": "people" });
    assert_eq!(names(&stage, dana, people).await, ["Paula"]);
    let folders = json!({ "text": "plan", "what": "folders" });
    assert_eq!(names(&stage, dana, folders).await, ["Plan B"]);
    assert_eq!(
        names(&stage, dana, json!({ "text": "projects/har" })).await,
        ["Harbor plan.md"]
    );
    // Opened a moment ago, so it is offered before anything was typed.
    stage
        .ok(dana, "read", json!({ "ref": "/Projects/Harbor plan.md" }))
        .await;
    assert_eq!(
        names(&stage, dana, json!({ "text": "" })).await,
        ["Harbor plan.md"]
    );
    // What a driver looks at for somebody is not what they like to open.
    let window = stage.make("/", "window", "around").await;
    let other = json!({ "in": "/Projects", "name": "Other.txt", "text": "x" });
    stage.ok(dana, "create", other).await;
    settle(&stage).await;
    let with = json!({ "op": "read", "with": { "ref": "/Projects/Other.txt" } });
    let look = json!({ "ref": window, "action": "see", "input": with });
    let seen = stage.ok(dana, "call", look).await;
    assert_eq!(seen["reply"]["text"], "x");
    let last = names(&stage, dana, json!({ "text": "" })).await;
    assert!(!last.iter().any(|name| name == "Other.txt"), "{last:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_keeps_up_by_itself_and_after_a_restart() {
    let (stage, folder) = stage().await;
    settle(&stage).await;
    // Nobody asks how far it is, so it has to notice by itself.
    let write = json!({ "ref": "/Projects/Harbor plan.md", "text": "A lighthouse instead." });
    stage.ok(&stage.dana, "write", write).await;
    let mut tries = 0;
    while find(&stage, &stage.dana, "lighthouse").await.is_empty() {
        tries += 1;
        assert!(tries < 1000, "it never read the new text");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(find(&stage, &stage.dana, "crane").await.is_empty());
    let stage = stage.again();
    stage
        .ok(
            &stage.dana,
            "move",
            json!({ "ref": "/Projects/Harbor plan.md", "name": "Diary.md" }),
        )
        .await;
    search(&stage, folder.path());
    settle(&stage).await;
    assert_eq!(
        find(&stage, &stage.dana, "diary lighthouse").await,
        ["Diary.md"]
    );
    // Without an index the rest still works, and searching says why not.
    let stage = stage.again();
    let none = stage
        .run(&stage.dana, "search", json!({ "text": "diary" }))
        .await;
    assert!(matches!(none, Err(Error::Unsupported { .. })), "{none:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_people_say_about_things_is_found_too() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    stage.share("/Projects", "sam", "write").await;
    let at = "/Projects/Harbor plan.md";
    let text = format!(
        "Ask the **lighthouse** keeper, [@Dana](node:{})",
        stage.dana.user
    );
    let said = stage
        .ok(&sam, "comment", json!({ "ref": at, "text": text }))
        .await;
    settle(&stage).await;
    let find = |who: Caller, text: &str| {
        let ask = json!({ "text": text });
        let stage = &stage;
        async move { stage.ok(&who, "search", ask).await["items"].clone() }
    };
    let dana = stage.dana.clone();
    let hit = find(dana.clone(), "lighthouse").await[0].clone();
    assert_eq!(hit["title"], "Comment on Harbor plan.md");
    assert_eq!(hit["text"], "Ask the lighthouse keeper, @Dana");
    assert_eq!(hit["by"]["name"], "Sam");
    assert!(hit["when"].is_i64(), "{hit}");
    // The ref leads to the conversation.
    let thread = json!({ "ref": hit["ref"] });
    let thread = stage.ok(&dana, "comments", thread).await;
    let remark = &thread["items"][0]["remarks"][0];
    assert_eq!(remark["text"], text, "{said}");
    for text in [
        "lighthouse from:sam",
        "is:comment keeper",
        "keeper in:projects",
    ] {
        assert_eq!(
            find(dana.clone(), text).await[0]["ref"],
            hit["ref"],
            "{text}"
        );
    }
    // A comment on something of a kind is nothing of that kind.
    let kind = json!({ "text": "keeper", "kind": "example_note" });
    assert_eq!(stage.ok(&dana, "search", kind).await["items"], json!([]));
    // What was not said, and what is not said any more, is not there.
    assert_eq!(find(dana.clone(), "lighthouse from:dana").await, json!([]));
    let change = json!({ "ref": at, "id": remark["id"], "text": "Never mind" });
    stage.ok(&sam, "set_comment", change).await;
    assert_eq!(find(dana.clone(), "lighthouse").await, json!([]), "at once");
    settle(&stage).await;
    assert_eq!(
        find(dana.clone(), "\"never mind\"").await[0]["ref"],
        hit["ref"]
    );
    stage.share("/Projects", "sam", "read").await;
    let limit = json!({ "ref": at, "on": true });
    stage.ok(&dana, "limit", limit).await;
    assert_eq!(find(sam, "\"never mind\"").await, json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_says_who_and_whether_there_may_be_more() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    settle(&stage).await;
    let dana = &stage.dana;
    let page = stage.ok(dana, "search", json!({ "text": "crane" })).await;
    let hit = &page["items"][0];
    assert_eq!(hit["by"]["name"], "Dana");
    assert_eq!((&hit["from"], &hit["page"]), (&Value::Null, &Value::Null));
    assert_eq!(page["reading"], false);
    let none = stage.ok(&sam, "search", json!({ "text": "crane" })).await;
    assert_eq!(none, json!({ "items": [], "next": null, "reading": false }));
}

#[tokio::test(flavor = "multi_thread")]
async fn files_that_a_driver_lists_are_found_by_name() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    let at = "/Projects/Things to do";
    let add = json!({ "ref": at, "action": "add", "input": { "title": "file: jetty plan.txt" } });
    let added = stage.ok(&stage.dana, "call", add).await;
    settle(&stage).await;
    let files = async |who: &Caller| {
        let page = stage
            .ok(who, "search", json!({ "text": "jetty plan" }))
            .await;
        let refs = titles(&page["items"], "ref").into_iter();
        // With nothing else left, it guesses and finds the other plan.
        let listed = refs.filter(|at| at.contains("/old/"));
        listed.collect::<Vec<_>>()
    };
    let found = files(&stage.dana).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].ends_with("/old/years/jetty%20plan.txt"),
        "{found:?}"
    );
    assert!(files(&sam).await.is_empty());
    // What it leads to can be opened.
    let page = json!({ "text": "years jetty", "under": at });
    let page = stage.ok(&stage.dana, "search", page).await;
    let hit = &page["items"][0];
    assert_eq!(
        (&hit["title"], &hit["entry"]["name"]),
        (&json!("jetty plan.txt"), &json!("Things to do")),
        "{added}"
    );
    // It gets another name, and the old one is gone at once and for good.
    let all = json!({ "ref": at, "query": { "kind": "thing", "limit": 9 } });
    let all = stage.ok(&stage.dana, "query", all).await["items"].clone();
    let is = |it: &&Value| it["fields"]["title"] == "file: jetty plan.txt";
    let id = all.as_array().unwrap().iter().find(is).unwrap()["id"].clone();
    let fields = json!({ "title": "file: lighthouse.txt" });
    let patch = json!({ "patch": { "kind": "thing", "id": id, "fields": fields } });
    let merge = json!({ "ref": at, "base": 0, "changes": [patch] });
    stage.ok(&stage.dana, "merge", merge).await;
    assert!(files(&stage.dana).await.is_empty(), "at once");
    settle(&stage).await;
    assert!(files(&stage.dana).await.is_empty(), "and for good");
    let page = stage
        .ok(&stage.dana, "search", json!({ "text": "lighthouse" }))
        .await;
    let refs = titles(&page["items"], "ref");
    assert!(
        refs.iter().any(|at| at.ends_with("/lighthouse.txt")),
        "{refs:?}"
    );
}

/// An app for one job finds what is in its kinds, also what people said there, and
/// nothing about the rest.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_for_one_job_finds_what_is_in_its_kinds() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    for (at, text) in [
        ("/Projects/Things to do", "which anchor, the heavy one?"),
        ("/Projects/Harbor plan.md", "no anchor in this plan"),
    ] {
        let say = json!({ "ref": at, "text": text });
        stage.ok(&stage.dana, "comment", say).await;
    }
    settle(&stage).await;
    let found = async |who: &Caller, kinds: Value| {
        let ask = json!({ "text": "anchor", "kinds": kinds });
        let page = stage.ok(who, "search", ask).await;
        let mut all = titles(&page["items"], "title");
        all.sort();
        all
    };
    let list = ["Comment on Things to do", "Order a new anchor"];
    let note = ["Comment on Harbor plan.md"];
    let dana = &stage.dana;
    assert_eq!(found(dana, json!(["list"])).await, list);
    assert_eq!(found(dana, json!(["example_note"])).await, note);
    assert_eq!(found(dana, json!(["list", "example_note"])).await.len(), 3);
    assert_eq!(found(dana, json!(null)).await.len(), 3);
    assert_eq!(found(&sam, json!(["list", "example_note"])).await.len(), 0);
}

/// A channel or a calendar is opened in its app, where nothing is read that only
/// this one person looks at. So the app says it.
#[tokio::test(flavor = "multi_thread")]
async fn where_somebody_was_last_comes_first() {
    let (stage, _folder) = stage().await;
    let sam = stage.person("Sam").await;
    for name in ["one", "two", "three"] {
        stage.make("/", name, "list").await;
        stage.share(&format!("/{name}"), "sam", "read").await;
    }
    stage.make("/", "closed", "list").await;
    settle(&stage).await;
    let lately = async |who: &Caller| {
        let ask = json!({ "text": "", "what": "nodes" });
        names(&stage, who, ask).await
    };
    let visit = async |who: &Caller, at: &str| {
        stage.wait(60_000);
        stage.run(who, "visit", json!({ "ref": at })).await
    };
    assert_eq!(lately(&sam).await, [""; 0]);
    for at in ["/one", "/one", "/one", "/two", "/three"] {
        visit(&sam, at).await.unwrap();
    }
    // By when, and not by how often.
    assert_eq!(lately(&sam).await, ["three", "two", "one"]);
    visit(&sam, "/one").await.unwrap();
    assert_eq!(lately(&sam).await, ["one", "three", "two"]);

    // Nobody else hears of it, also not from the log of what was opened.
    assert!(!lately(&stage.dana).await.contains(&"one".to_owned()));
    let log = json!({ "ref": "/", "user": "sam" });
    let log = stage.ok(&stage.dana, "opened", log).await;
    assert_eq!(log["items"], json!([]));

    // Not what is closed, and not whether it is there.
    let no = visit(&sam, "/closed").await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    // An AI on Sam's account goes elsewhere than Sam.
    let ai = stage.connected(&sam, None, "write", None).await;
    visit(&ai, "/two").await.unwrap();
    assert_eq!(lately(&sam).await, ["one", "three", "two"]);

    // Another name follows, and what was taken away is gone at once.
    let rename = json!({ "ref": "/three", "name": "third" });
    stage.ok(&stage.dana, "move", rename).await;
    settle(&stage).await;
    assert_eq!(lately(&sam).await, ["one", "third", "two"]);
    let take = json!({ "ref": "/one", "user": "sam" });
    stage.ok(&stage.dana, "unshare", take).await;
    assert_eq!(lately(&sam).await, ["third", "two"]);
    stage
        .ok(&stage.dana, "trash", json!({ "ref": "/two" }))
        .await;
    settle(&stage).await;
    assert_eq!(lately(&sam).await, ["third"]);
}
