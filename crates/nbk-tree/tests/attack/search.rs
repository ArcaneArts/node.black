//! Searching for what one cannot open.

use crate::ground::Ground;
use nbk_core::Caller;
use nbk_driver::{Value, json};
use std::time::{Duration, Instant};

/// Everything somebody is told by searching and by typing the start of a name.
async fn told(ground: &Ground, who: &Caller, text: &str) -> String {
    let ask = json!({ "text": text });
    let found = ground.ok(who, "search", ask.clone()).await;
    let names = ground.ok(who, "suggest", ask).await;
    json!([found["items"], names]).to_string()
}

/// Keeps the index busy with one thing, as an import or a slow driver does, so
/// that it hears of nothing else.
async fn keep_busy(ground: &Ground) {
    let board = ground.make("/", "a slow one", "board").await;
    let add = json!({ "ref": board, "action": "add", "input": { "title": "a long one" } });
    ground.ok(&ground.dana, "call", add).await;
    ground.door.arrived.acquire().await.unwrap().forget();
}

/// Something is cleaned up first, and then shared. Whoever gets it does not find
/// it by what it said before.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_cleaned_up_before_sharing_is_not_found() {
    let ground = Ground::new().await.with_search().await;
    let sam = ground.person("Sam").await;
    let file = ground
        .text("/", "letting Sam go.txt", "the old words")
        .await;
    let folder = ground.make("/", "severance", "folder").await;
    let inside = ground.text("/severance", "a.txt", "how to survive").await;
    let board = ground.make("/", "board", "board").await;
    let note = |title: &str| json!({ "ref": board, "action": "add", "input": { "title": title } });
    let changed = ground
        .ok(&ground.dana, "call", note("Sam is too expensive"))
        .await;
    let removed = ground
        .ok(&ground.dana, "call", note("Sam knows nothing yet"))
        .await;
    ground.settle().await;
    assert!(
        told(&ground, &ground.dana, "expensive")
            .await
            .contains("too")
    );
    keep_busy(&ground).await;

    for (at, name) in [(&file, "notes.txt"), (&folder, "team")] {
        let rename = json!({ "ref": at, "name": name });
        ground.ok(&ground.dana, "move", rename).await;
    }
    let changes = json!([
        { "patch": { "kind": "note", "id": changed["reply"], "fields": { "title": "Budget" } } },
        { "remove": { "kind": "note", "id": removed["reply"] } },
    ]);
    let merge = json!({ "ref": board, "base": 0, "changes": changes });
    ground.ok(&ground.dana, "merge", merge).await;
    let write = json!({ "ref": inside, "text": "how to survive" });
    ground.ok(&ground.dana, "write", write).await;
    let write = json!({ "ref": file, "text": "nothing" });
    ground.ok(&ground.dana, "write", write).await;
    for at in [&file, &folder, &board] {
        ground.share(at, "sam", "read").await;
    }

    let mut leaks = Vec::new();
    for word in [
        "letting",
        "severance",
        "expensive",
        "knows nothing",
        "in:severance survive",
        "severance/a",
        "\"the old words\"",
    ] {
        let told = told(&ground, &sam, word).await;
        if told != "[[],[]]" {
            leaks.push(format!("{word}: {told}"));
        }
    }
    ground.door.open.add_permits(1);
    assert!(leaks.is_empty(), "{}", leaks.join("\n"));
}

/// The text of one record can have words of another one in it, such as the name of
/// a status in a table's row. Dana gives that status another name and then shares
/// the table. The index has had all the time it needs.
#[tokio::test(flavor = "multi_thread")]
async fn words_from_another_record_are_not_found_either() {
    let ground = Ground::new().await.with_search().await;
    let lee = ground.person("Lee").await;
    let board = ground.make("/", "board", "board").await;
    let heading = |title: &str| {
        let put = json!({ "kind": "note", "id": "heading", "fields": { "title": title } });
        json!({ "ref": board, "base": 0, "changes": [{ "put": put }] })
    };
    ground
        .ok(&ground.dana, "merge", heading("to be fired"))
        .await;
    let sign = json!({ "ref": board, "action": "sign", "input": { "text": "Lee" } });
    ground.ok(&ground.dana, "call", sign).await;
    ground.settle().await;
    let before = told(&ground, &ground.dana, "fired lee").await;
    assert!(before.contains("to be fired: Lee"), "{before}");
    ground.ok(&ground.dana, "merge", heading("done")).await;
    ground.settle().await;
    ground.share(&board, "lee", "read").await;
    let told = told(&ground, &lee, "fired").await;
    assert_eq!(told, "[[],[]]");
}

/// The other way around: something was open, is closed, and says something new.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_just_closed_is_not_found() {
    let ground = Ground::new().await.with_search().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.make("/work", "inner", "folder").await;
    let board = ground.make("/work/inner", "board", "board").await;
    let add = json!({ "ref": board, "action": "add", "input": { "title": "a zebra" } });
    ground.ok(&ground.dana, "call", add).await;
    let link = json!({ "in": "/avatars/sam", "to": board, "name": "zebra link" });
    ground.share("/work", "sam", "read").await;
    ground.ok(&sam, "link", link).await;
    ground.settle().await;
    keep_busy(&ground).await;
    let mut leaks = Vec::new();
    for how in ["unshare", "limit", "move", "trash", "time"] {
        let until = (how == "time").then(|| ground.now() + 1000);
        let share = json!({ "ref": "/work", "user": "sam", "level": "read", "until": until });
        ground.ok(&ground.dana, "share", share).await;
        assert!(told(&ground, &sam, "zebra").await.contains("a zebra"));
        let (close, open) = match how {
            "limit" => (
                ("limit", json!({ "ref": "/work/inner", "on": true })),
                ("limit", json!({ "ref": "/work/inner", "on": false })),
            ),
            "move" => (
                ("move", json!({ "ref": board, "to": "/" })),
                ("move", json!({ "ref": board, "to": "/work/inner" })),
            ),
            "trash" => {
                let inner = ground
                    .ok(&ground.dana, "get", json!({ "ref": "/work/inner" }))
                    .await["ref"]
                    .clone();
                (
                    ("trash", json!({ "ref": inner })),
                    ("restore", json!({ "ref": inner })),
                )
            }
            _ => (
                ("unshare", json!({ "ref": "/work", "user": "sam" })),
                ("get", json!({ "ref": "/work" })),
            ),
        };
        match how {
            "time" => ground.wait(1000),
            _ => drop(ground.ok(&ground.dana, close.0, close.1).await),
        }
        let told = told(&ground, &sam, "zebra").await;
        if told.contains("a zebra") {
            leaks.push(format!("{how}: {told}"));
        }
        ground.ok(&ground.dana, open.0, open.1).await;
    }
    ground.door.open.add_permits(1);
    assert!(leaks.is_empty(), "{}", leaks.join("\n"));
}

/// Nobody finds what is one person's alone, and neither does a small AI on that
/// person's account outside of what it may use.
#[tokio::test(flavor = "multi_thread")]
async fn drafts_and_closed_folders_are_found_by_nobody_else() {
    let ground = Ground::new().await.with_search().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "read").await;
    let draft =
        json!({ "ref": board, "action": "draft", "input": { "text": "a zebra of my own" } });
    ground.ok(&sam, "call", draft).await;
    ground
        .make_as(&sam, "/avatars/sam", "zebra folder", "folder")
        .await;
    ground
        .make_as(&sam, "/avatars/sam", "for the AI", "folder")
        .await;
    let new =
        json!({ "name": "x", "kind": "key", "level": "read", "only": ["/avatars/sam/for the AI"] });
    let (_, ai) = ground.connect(&sam, new).await.unwrap();
    ground.settle().await;
    assert!(told(&ground, &sam, "zebra").await.contains("of my own"));
    for text in [
        "zebra",
        "zebr",
        "zebar",
        "\"a zebra of\"",
        "in:zebra",
        "from:sam",
        "-nothing zebra",
        "zebra*",
        "for zebra",
        "",
    ] {
        for (who, name) in [(&ground.dana, "Dana"), (&ai, "the AI")] {
            let told = told(&ground, who, text).await;
            assert!(!told.contains("zebra"), "{name} by {text:?}: {told}");
        }
    }
    // Neither does naming what to look in.
    let at = ground
        .ok(&sam, "get", json!({ "ref": "/avatars/sam/zebra folder" }))
        .await["ref"]
        .clone();
    let ask = json!({ "text": "x", "under": at });
    for op in ["search", "suggest"] {
        assert!(ground.run(&ai, op, ask.clone()).await.is_err());
    }
}

/// Where a page ends is sent to whoever asked. What was skipped on the way,
/// because it leads to something closed, is not a part of it.
#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_a_page_does_not_count_what_was_skipped() {
    let ground = Ground::new().await.with_search().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.share("/work", "sam", "read").await;
    for n in 0..4 {
        ground.text("/work", &format!("zebra {n}.txt"), "x").await;
    }
    ground.settle().await;
    let ask = json!({ "text": "zebra", "limit": 2 });
    let next = async || ground.ok(&sam, "search", ask.clone()).await["next"].clone();
    let before = next().await;
    ground.make("/", "closed", "folder").await;
    for n in 0..5 {
        let closed = format!("zebra {n} {n} {n}");
        ground.text("/closed", &closed, "zebra zebra").await;
    }
    ground.settle().await;
    assert_eq!(next().await, before);
}

fn middle(mut all: Vec<Duration>) -> Duration {
    all.sort_unstable();
    all[all.len() / 2]
}

/// How long a search takes, for a word that is in thousands of closed notes and
/// for one that is nowhere. Prints both, because a busy computer proves nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_time_it_takes_says_little() {
    let ground = Ground::new().await.with_search().await;
    let (nora, sam) = (ground.person("Nora").await, ground.person("Sam").await);
    // Sam was given so many folders that they do not fit in a question.
    for n in 0..110 {
        let at = ground.make("/", &format!("folder {n}"), "folder").await;
        ground.share(&at, "sam", "read").await;
    }
    let board = ground.make("/", "closed", "board").await;
    let many = std::env::var("ATTACK_MANY").map_or(1000, |text| text.parse().unwrap());
    let put = |n: usize| {
        let title = format!("zebra number {n}");
        json!({ "put": { "kind": "note", "id": format!("n{n}"), "fields": { "title": title } } })
    };
    let notes: Vec<Value> = (0..many).map(put).collect();
    for some in notes.chunks(1000) {
        let merge = json!({ "ref": board, "base": 0, "changes": some });
        ground.ok(&ground.dana, "merge", merge).await;
    }
    ground.settle().await;
    for (who, name) in [
        (&nora, "Nora, with little"),
        (&sam, "Sam, with 110 folders"),
    ] {
        let (mut there, mut nowhere) = (Vec::new(), Vec::new());
        for _ in 0..60 {
            for (word, times) in [("zebra", &mut there), ("quagga", &mut nowhere)] {
                let start = Instant::now();
                let ask = json!({ "text": word });
                let found = ground.ok(who, "search", ask).await;
                times.push(start.elapsed());
                assert_eq!(found["items"], json!([]));
            }
        }
        let (there, nowhere) = (middle(there), middle(nowhere));
        println!("{name}: {there:?} for a word in {many} closed notes, {nowhere:?} for none");
    }
}
