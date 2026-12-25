//! Tries to lose what somebody saved, through undo, the trash and merging.
//! Written by somebody who did not write any of it.

use crate::stage::Stage;
use nbk_core::{Caller, Core, Op, Request};
use nbk_driver::{Value, json};

pub async fn send(stage: &Stage, who: &Caller, request: &str, id: &str, input: Value) -> Value {
    let op = Op::parse(id, input).unwrap();
    let id = Some(request.to_owned());
    let answer = stage.tree.run(who, Request { op, id }).await.unwrap();
    serde_json::to_value(answer).unwrap()
}

async fn write(stage: &Stage, who: &Caller, at: &str, text: &str) {
    stage
        .ok(who, "write", json!({ "ref": at, "text": text }))
        .await;
}

async fn text(stage: &Stage, at: &str) -> String {
    let read = stage.ok(&stage.dana, "read", json!({ "ref": at })).await;
    read["text"].as_str().unwrap().to_owned()
}

/// The number of the last change of a node.
async fn last_change(stage: &Stage, at: &str) -> i64 {
    let history = stage.ok(&stage.dana, "history", json!({ "ref": at })).await;
    history["items"][0]["change"].as_i64().unwrap()
}

/// An undo of two files ends after the first one, and is sent again with the
/// same request ID, as `docs/KNOWN.md` says. It has to do the rest, or say that
/// it did not.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_that_is_sent_again_does_what_it_says() {
    let stage = Stage::new().await;
    let mut numbers = Vec::new();
    for name in ["one.txt", "two.txt"] {
        stage.make("/", name, "text").await;
        let at = format!("/{name}");
        write(&stage, &stage.dana, &at, "good").await;
        write(&stage, &stage.dana, &at, "bad").await;
        numbers.push(last_change(&stage, &at).await);
    }
    // The last one goes first, and then the program ends. This leaves the same
    // behind.
    let first = json!({ "changes": [numbers[1]] });
    send(&stage, &stage.dana, "undo it", "undo", first).await;
    let stage = stage.again();
    let both = json!({ "changes": numbers });
    let answer = send(&stage, &stage.dana, "undo it", "undo", both).await;

    assert_eq!(text(&stage, "/two.txt").await, "good");
    let done = answer["changes"].as_array().unwrap();
    let says_done = done.contains(&json!(numbers[0]));
    let is_done = text(&stage, "/one.txt").await == "good";
    assert_eq!(says_done, is_done, "{answer:#}");
    assert!(is_done, "the rest was not done: {answer:#}");
}

/// Dana renamed it after Sam did. Sam has done a lot since. Undoing Sam's own
/// name must not take Dana's.
#[tokio::test(flavor = "multi_thread")]
async fn undo_sees_what_others_did_however_long_ago() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    stage.share("/work", "sam", "admin").await;
    let list = stage.make("/work", "first", "list").await;
    stage
        .ok(&sam, "move", json!({ "ref": list, "name": "sams" }))
        .await;
    let by_sam = last_change(&stage, &list).await;
    stage
        .ok(&stage.dana, "move", json!({ "ref": list, "name": "danas" }))
        .await;
    for n in 0..1001 {
        stage
            .ok(
                &sam,
                "set_settings",
                json!({ "ref": list, "own": { "n": n } }),
            )
            .await;
    }
    let undone = stage.ok(&sam, "undo", json!({ "changes": [by_sam] })).await;
    let name = stage.ok(&stage.dana, "get", json!({ "ref": list })).await["name"].clone();
    assert_eq!(name, "danas", "{undone:#}");
}

/// Somebody removes a folder for good, and somebody else takes it out of the
/// trash at the same time. Once that was confirmed, nothing in it may go.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_taken_out_of_the_trash_stays() {
    let stage = Stage::new().await;
    let folder = stage.make("/", "old", "folder").await;
    const MANY: usize = 80;
    for n in 0..MANY {
        stage.make("/old", &format!("{n}"), "folder").await;
    }
    let it = json!({ "ref": folder, "limit": 1000 });
    let only = json!({ "ref": folder });
    stage.ok(&stage.dana, "trash", only.clone()).await;
    let (tree, dana) = (stage.tree.clone(), stage.dana.clone());
    let op = Op::parse("delete", only.clone()).unwrap();
    let deleting = tokio::spawn(async move { tree.run(&dana, op.into()).await });
    let count = async || {
        let page = stage.run(&stage.dana, "list", it.clone()).await;
        page.map_or(0, |page| page["items"].as_array().unwrap().len())
    };
    while count().await == MANY {
        tokio::task::yield_now().await;
    }
    let restored = stage.run(&stage.dana, "restore", only.clone()).await;
    let then = count().await;
    let deleted = deleting.await.unwrap();
    if restored.is_ok() {
        assert_eq!(
            count().await,
            then,
            "it went on after the folder was taken out, and said {deleted:?}"
        );
    }
}

/// A device made up an ID for a record. Whatever it is, the node has to go on
/// working.
#[tokio::test(flavor = "multi_thread")]
async fn no_record_from_a_device_stops_a_node() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let put = |id: &str| {
        let fields = json!({ "title": "x", "about": list });
        json!({ "ref": list, "base": 0, "changes": [
            { "put": { "kind": "thing", "id": id, "fields": fields } }] })
    };
    for id in ["fine", "", "/", "a#b", "\u{0}", ".."] {
        let sent = stage.run(&stage.dana, "merge", put(id)).await;
        let Ok(merged) = sent else { continue };
        let now = stage.ok(&stage.dana, "get", json!({ "ref": list })).await;
        assert_eq!(
            now["inside"],
            merged["rev"],
            "the tree never heard of a record called {id:?}: {:?}",
            stage.trouble.lock().unwrap()
        );
    }
}

/// Dana edits a record while Sam's laptop is offline, and Sam removes it there.
/// The other way round the edit wins, and the lead decided that it always does.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_is_not_removed_by_a_device_that_never_saw_it() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "write").await;
    let merge =
        |base: i64, change: Value| json!({ "ref": list, "base": base, "changes": [change] });
    let of = |title: &str| json!({ "kind": "thing", "id": "a", "fields": { "title": title } });
    let first = merge(0, json!({ "put": of("plan") }));
    let seen = stage.ok(&stage.dana, "merge", first).await["rev"]
        .as_i64()
        .unwrap();
    let edit = merge(seen, json!({ "patch": of("a week of work") }));
    stage.ok(&stage.dana, "merge", edit).await;
    let remove = merge(seen, json!({ "remove": { "kind": "thing", "id": "a" } }));
    let answer = stage.ok(&sam, "merge", remove).await;
    let query = json!({ "ref": list, "query": { "kind": "thing", "limit": 9 } });
    let left = stage.ok(&stage.dana, "query", query).await;
    assert_eq!(
        left["items"][0]["fields"]["title"], "a week of work",
        "nobody was told either: {answer}"
    );
}

/// Not a loss. The list of who opened something never moves on from a visit that
/// took a while.
#[tokio::test(flavor = "multi_thread")]
async fn a_visit_is_listed_once() {
    let stage = Stage::new().await;
    let page = stage.make("/", "page.txt", "text").await;
    for _ in 0..2 {
        stage.ok(&stage.dana, "read", json!({ "ref": page })).await;
        stage.wait(60_000);
    }
    let opened = stage
        .ok(&stage.dana, "opened", json!({ "ref": page }))
        .await;
    let lines = opened["items"].as_array().unwrap().len();
    assert_eq!(lines, 1, "opened twice within minutes is one line");
}

/// Dana cuts off an AI on Sam's account. At the very moment that is saved,
/// somebody sets a quota on Sam's folder, from what was remembered about it. The
/// AI must stay cut off.
#[tokio::test(flavor = "multi_thread")]
async fn a_quota_does_not_bring_back_an_account_as_it_was() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let ai = stage.connected(&sam, None, "write", None).await;
    let connection = ai.connection.clone().unwrap();
    // Somebody looked at it before, so it is remembered.
    let folder = json!({ "ref": "/users/sam" });
    stage.ok(&sam, "get", folder).await;

    let (tree, dana) = (stage.tree.clone(), stage.dana.clone());
    let runtime = tokio::runtime::Handle::current();
    let (done, quota) = std::sync::mpsc::channel();
    let (started, waited) = std::sync::mpsc::channel();
    let hook = move || {
        let op = Op::parse(
            "set_quota",
            json!({ "ref": "/users/sam", "bytes": 1_000_000 }),
        );
        std::thread::spawn(move || {
            // It may be refused, because somebody else was first.
            let _ = runtime.block_on(async { tree.run(&dana, op.unwrap().into()).await });
            let _ = started.send(());
            done.send(()).unwrap();
        });
        // Either it is done now, or it waits until this change is.
        let _ = waited.recv_timeout(std::time::Duration::from_millis(500));
    };
    *stage.after_edit.lock().unwrap() = Some(Box::new(hook));
    let off = json!({ "id": connection, "on": false });
    stage.ok(&sam, "set_connection", off).await;
    assert!(stage.after_edit.lock().unwrap().is_none());
    quota.recv().unwrap();

    let stage = stage.again();
    let all = stage.ok(&sam, "connections", json!({})).await;
    let one = all
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == *connection);
    assert_eq!(one.unwrap()["on"], false, "the AI is back in: {one:#?}");
}

/// A request whose answer got lost is sent again. It is not done twice, and the
/// answer is the first one, not an error about what the first one did.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_is_sent_again_gets_its_answer_again() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let old = stage.make("/", "old.txt", "text").await;
    stage.make("/", "folder", "folder").await;
    let gone = stage.make("/", "gone.txt", "text").await;
    stage.ok(&stage.dana, "trash", json!({ "ref": gone })).await;
    let mut wrong = Vec::new();
    let all = [
        (
            "create",
            json!({ "in": "/", "name": "new.txt", "text": "x" }),
        ),
        ("write", json!({ "ref": "/old.txt", "text": "y" })),
        (
            "move",
            json!({ "ref": old, "to": "/folder", "name": "z.txt" }),
        ),
        ("link", json!({ "in": "/", "name": "link", "to": list })),
        (
            "call",
            json!({ "ref": list, "action": "add", "input": { "title": "x" } }),
        ),
        ("set_settings", json!({ "ref": list, "own": { "n": 1 } })),
        ("allow_servers", json!({ "servers": ["10.9.9.9"] })),
        ("trash", json!({ "ref": old })),
        ("restore", json!({ "ref": old })),
        ("delete", json!({ "ref": gone })),
    ];
    for (id, input) in all {
        let mut answers = Vec::new();
        for _ in 0..2 {
            let op = Op::parse(id, input.clone()).unwrap();
            let id = Some(format!("one {id}"));
            answers.push(stage.tree.run(&stage.dana, Request { op, id }).await);
        }
        let [first, again] = &answers[..] else {
            unreachable!()
        };
        first.as_ref().unwrap_or_else(|e| panic!("{id}: {e}"));
        if format!("{first:?}") != format!("{again:?}") {
            wrong.push(format!("{id}: {again:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The answer to a merge got lost, and the device asks again. It has to hear
/// again that something it removed is still there, or it would believe that it
/// is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_asks_again_hears_what_was_kept() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "write").await;
    let of = |title: &str| json!({ "kind": "thing", "id": "a", "fields": { "title": title } });
    let merge = |base: Value, mine: Value, change: Value| json!({ "ref": list, "base": base, "mine": mine, "changes": [change] });
    let remove = || json!({ "remove": { "kind": "thing", "id": "a" } });
    let first = merge(json!(0), json!(null), json!({ "put": of("plan") }));
    let seen = stage.ok(&stage.dana, "merge", first).await["rev"].clone();
    let edit = merge(seen.clone(), json!(null), json!({ "patch": of("more") }));
    stage.ok(&stage.dana, "merge", edit).await;

    let late = merge(seen.clone(), json!(null), remove());
    let one = send(&stage, &sam, "late", "merge", late.clone()).await;
    assert_eq!(one["kept"], json!([format!("{list}#thing/a")]));
    let two = send(&stage, &sam, "late", "merge", late).await;
    assert_eq!(one, two);

    // Sam edits it and removes it, both before either was sent. That is Sam's to
    // decide. Unless the edit came from another device of theirs.
    let edit = merge(json!(9), json!(null), json!({ "patch": of("by Sam") }));
    let rev = stage.ok(&sam, "merge", edit).await["rev"].clone();
    let base = json!(rev.as_i64().unwrap() - 1);
    let other = merge(base.clone(), json!([]), remove());
    let answer = stage.ok(&sam, "merge", other).await;
    assert_eq!(answer["kept"].as_array().unwrap().len(), 1);
    let own = merge(base, json!([rev]), remove());
    let answer = stage.ok(&sam, "merge", own).await;
    assert_eq!(answer["kept"], json!([]));
    let query = json!({ "ref": list, "query": { "kind": "thing" } });
    let left = stage.ok(&stage.dana, "query", query).await;
    assert_eq!(left["items"], json!([]));
}

/// Undoing an undo that touched several files takes all of it back, by the one
/// request that was sent. And taking back everything since a moment can be sent
/// again, although by then the undo itself came after that moment.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_of_many_things_is_one_thing() {
    let stage = Stage::new().await;
    for name in ["one.txt", "two.txt", "three.txt"] {
        stage.make("/", name, "text").await;
        write(&stage, &stage.dana, &format!("/{name}"), "good").await;
    }
    let texts = async || {
        let mut out = Vec::new();
        for name in ["one.txt", "two.txt", "three.txt"] {
            out.push(text(&stage, &format!("/{name}")).await);
        }
        out.join(" ")
    };
    stage.wait(10);
    let since = json!({ "since": stage.now() });
    for name in ["one.txt", "two.txt", "three.txt"] {
        write(&stage, &stage.dana, &format!("/{name}"), "bad").await;
    }
    stage.make("/", "new", "folder").await;
    stage.make("/new", "inner.txt", "text").await;
    let mut answers = Vec::new();
    for _ in 0..2 {
        let answer = send(&stage, &stage.dana, "back", "undo_since", since.clone()).await;
        assert_eq!(texts().await, "good good good");
        assert_eq!(answer["skipped"], json!([]), "{answer:#}");
        answers.push(answer);
        stage.wait(10);
    }
    assert_eq!(answers[0]["changes"], answers[1]["changes"]);
    let names = stage.names(&stage.dana, "/").await;
    assert!(!names.contains(&"new".to_owned()), "{names:?}");
    let again = json!({ "requests": ["back"] });
    let answer = send(&stage, &stage.dana, "forth", "undo", again).await;
    assert_eq!(answer["skipped"], json!([]), "{answer:#}");
    assert_eq!(texts().await, "bad bad bad");
    let names = stage.names(&stage.dana, "/new").await;
    assert_eq!(names, ["inner.txt"]);
}
