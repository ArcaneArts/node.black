//! The trash, undo, history, the logs, finding things, and quotas.

use crate::stage::Stage;
use nbk_core::{Caller, Core, Error, Level, Op, Request};
use nbk_driver::{Value, json};

async fn write(stage: &Stage, who: &Caller, at: &str, text: &str) -> Value {
    stage
        .ok(who, "write", json!({ "ref": at, "text": text }))
        .await
}

async fn text(stage: &Stage, at: &str) -> String {
    let read = stage.ok(&stage.dana, "read", json!({ "ref": at })).await;
    read["text"].as_str().unwrap().to_owned()
}

/// Does something with a request ID, as a client does.
async fn send(stage: &Stage, who: &Caller, request: &str, id: &str, input: Value) -> Value {
    let op = Op::parse(id, input).unwrap();
    let id = Some(request.to_owned());
    let answer = stage.tree.run(who, Request { op, id }).await.unwrap();
    serde_json::to_value(answer).unwrap()
}

fn whys(undone: &Value) -> Vec<String> {
    let all = undone["skipped"].as_array().unwrap().iter();
    all.map(|it| {
        format!(
            "{}: {}",
            it["name"].as_str().unwrap(),
            it["why"]["why"].as_str().unwrap()
        )
    })
    .collect()
}

async fn office() -> (Stage, Caller) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    stage.make("/work", "plan.txt", "text").await;
    stage.share("/work", "sam", "write").await;
    (stage, sam)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_trash_gives_back_what_went_in() {
    let (stage, sam) = office().await;
    let lee = stage.person("Lee").await;
    stage.share("/work", "lee", "read").await;
    stage.make("/work", "old", "folder").await;
    stage.make("/work/old", "deep.txt", "text").await;
    let old = stage.ok(&sam, "get", json!({ "ref": "/work/old" })).await["ref"].clone();
    let deep = stage
        .ok(&sam, "get", json!({ "ref": "/work/old/deep.txt" }))
        .await["ref"]
        .clone();
    stage.ok(&sam, "trash", json!({ "ref": old })).await;

    assert_eq!(stage.names(&sam, "/work").await, ["plan.txt"]);
    for at in [&old, &deep] {
        // With Read it is gone.
        let gone = stage.run(&lee, "get", json!({ "ref": at })).await;
        assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
        // Whoever may put it back can look, and do nothing else.
        stage.ok(&sam, "get", json!({ "ref": at })).await;
        let rename = stage
            .run(&sam, "move", json!({ "ref": at, "name": "x" }))
            .await;
        assert!(matches!(rename, Err(Error::Refused { .. })), "{rename:?}");
    }
    let into = stage
        .run(&sam, "move", json!({ "ref": "/work/plan.txt", "to": old }))
        .await;
    assert!(matches!(into, Err(Error::Refused { .. })), "{into:?}");
    let trash = stage.ok(&sam, "list_trash", json!({})).await;
    assert_eq!(trash["items"].as_array().unwrap().len(), 1);
    assert_eq!(trash["items"][0]["trashed"]["by"]["user"]["name"], "Sam");
    for (kinds, there) in [(json!(["folder", "text"]), 1), (json!(["text"]), 0)] {
        let trash = stage
            .ok(&sam, "list_trash", json!({ "kinds": kinds }))
            .await;
        assert_eq!(trash["items"].as_array().unwrap().len(), there, "{kinds}");
    }
    assert_eq!(
        stage.ok(&lee, "list_trash", json!({})).await["items"],
        json!([])
    );
    let found = stage.ok(&sam, "find", json!({ "kind": "text" })).await;
    assert_eq!(
        found["items"].as_array().unwrap().len(),
        1,
        "it found something in the trash"
    );

    // Its name was taken in the meantime.
    stage.make("/work", "old", "folder").await;
    let back = stage.ok(&sam, "restore", json!({ "ref": old })).await;
    assert_eq!(
        (&back["name"], &back["trashed"]),
        (&json!("old 2"), &json!(null))
    );
    assert_eq!(stage.names(&lee, "/work/old 2").await, ["deep.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_for_good_needs_admin_and_the_trash() {
    let (stage, sam) = office().await;
    let folder = stage.make("/work", "old", "folder").await;
    for n in 0..5 {
        stage.make("/work/old", &format!("{n}"), "folder").await;
        stage.make(&format!("/work/old/{n}"), "x.txt", "text").await;
    }
    let one = stage
        .ok(&sam, "get", json!({ "ref": "/work/old/3/x.txt" }))
        .await["ref"]
        .clone();
    stage.ok(&sam, "trash", json!({ "ref": one })).await;
    let delete = json!({ "ref": folder });
    let early = stage.run(&stage.dana, "delete", delete.clone()).await;
    assert!(matches!(early, Err(Error::Refused { .. })), "{early:?}");
    stage.ok(&sam, "trash", delete.clone()).await;
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(stage.run(&sam, "delete", delete.clone()).await, no);
    stage.ok(&stage.dana, "delete", delete.clone()).await;
    for at in [&json!(folder), &one] {
        let gone = stage.run(&stage.dana, "get", json!({ "ref": at })).await;
        assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
    }
    assert_eq!(
        stage.ok(&stage.dana, "list_trash", json!({})).await["items"],
        json!([])
    );
    for fixed in ["/", "/avatars", "/avatars/sam"] {
        let answer = stage
            .run(&stage.dana, "trash", json!({ "ref": fixed }))
            .await;
        assert!(answer.is_err(), "{fixed} went to the trash");
    }
}

/// "Undo everything Claude did since 14:00."
#[tokio::test(flavor = "multi_thread")]
async fn everything_an_ai_did_is_taken_back_except_what_others_changed() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    stage.make("/work", "archive", "folder").await;
    write(&stage, &sam, "/work/plan.txt", "by Sam").await;
    stage.wait(60_000);
    let since = stage.now();
    let ai = stage.key(&sam, "write", None).await;
    let through = stage.ok(&ai, "me", json!({})).await["through"]["id"].clone();

    write(&stage, &ai, "/work/plan.txt", "by an AI").await;
    write(&stage, &ai, "/work/plan.txt", "by an AI, twice").await;
    let add = |title: &str| json!({ "ref": list, "action": "add", "input": { "title": title } });
    stage.ok(&ai, "call", add("from the AI")).await;
    stage
        .ok(
            &ai,
            "create",
            json!({ "in": "/work", "name": "new.txt", "text": "x" }),
        )
        .await;
    stage
        .ok(
            &ai,
            "create",
            json!({ "in": "/work", "name": "liked.txt", "text": "x" }),
        )
        .await;
    stage
        .ok(
            &ai,
            "move",
            json!({ "ref": "/work/list", "to": "/work/archive", "name": "moved" }),
        )
        .await;
    stage.wait(1000);
    // Sam works on, partly on what the AI made.
    stage.ok(&sam, "call", add("from Sam")).await;
    write(&stage, &stage.dana, "/work/liked.txt", "Dana likes it").await;

    let undo = |preview| json!({ "since": since, "through": through, "preview": preview });
    let plan = stage.ok(&sam, "undo_since", undo(true)).await;
    assert_eq!(
        text(&stage, "/work/plan.txt").await,
        "by an AI, twice",
        "a preview did it"
    );
    let done = stage.ok(&sam, "undo_since", undo(false)).await;
    assert_eq!(
        (&plan["changes"], &plan["skipped"]),
        (&done["changes"], &done["skipped"])
    );
    assert_eq!(whys(&done), ["liked.txt: changed_since"]);
    assert_eq!(done["skipped"][0]["why"]["who"]["user"]["name"], "Dana");

    assert_eq!(text(&stage, "/work/plan.txt").await, "by Sam");
    assert_eq!(
        stage.names(&sam, "/work").await,
        ["archive", "liked.txt", "list", "plan.txt"]
    );
    let query = json!({ "ref": list, "query": { "kind": "thing" } });
    let things = stage.ok(&sam, "query", query.clone()).await;
    let titles: Vec<_> = things["items"].as_array().unwrap().iter().collect();
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0]["fields"]["title"], "from Sam");

    // Undoing the undo puts all of it back.
    let back = stage
        .ok(&sam, "undo", json!({ "changes": done["by"] }))
        .await;
    assert_eq!(back["skipped"], json!([]));
    assert_eq!(text(&stage, "/work/plan.txt").await, "by an AI, twice");
    let names = stage.names(&sam, "/work").await;
    assert_eq!(names, ["archive", "liked.txt", "new.txt", "plan.txt"]);
    assert_eq!(stage.names(&sam, "/work/archive").await, ["moved"]);
    let things = stage.ok(&sam, "query", query).await;
    assert_eq!(things["items"].as_array().unwrap().len(), 2);
}

/// An AI on Sam's account has Sam's name on everything. What Sam did by hand is
/// still Sam's.
#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_did_by_hand_does_not_go_with_their_ai() {
    let (stage, sam) = office().await;
    let since = stage.now();
    let ai = stage.key(&sam, "write", None).await;
    let through = stage.ok(&ai, "me", json!({})).await["through"]["id"].clone();
    let new = |folder: &str, name: &str| json!({ "in": folder, "name": name, "kind": "folder" });
    let file = |folder: &str, name: &str| json!({ "in": folder, "name": name, "text": "AI" });
    stage.ok(&ai, "create", new("/work", "empty")).await;
    stage
        .ok(&ai, "create", file("/work/empty", "inside.txt"))
        .await;
    stage.ok(&ai, "create", new("/work", "used")).await;
    stage.ok(&ai, "create", file("/work", "edited.txt")).await;
    stage.wait(1000);
    stage
        .ok(&sam, "create", file("/work/used", "by hand.txt"))
        .await;
    write(&stage, &sam, "/work/edited.txt", "by hand").await;

    let undo = |preview| json!({ "since": since, "through": through, "preview": preview });
    let plan = stage.ok(&sam, "undo_since", undo(true)).await;
    let done = stage.ok(&sam, "undo_since", undo(false)).await;
    assert_eq!(
        (&plan["changes"], &plan["skipped"]),
        (&done["changes"], &done["skipped"])
    );
    let mut whys = whys(&done);
    whys.sort();
    assert_eq!(whys, ["edited.txt: changed_since", "used: changed_since"]);
    assert_eq!(
        stage.names(&sam, "/work").await,
        ["edited.txt", "plan.txt", "used"]
    );
    assert_eq!(text(&stage, "/work/edited.txt").await, "by hand");
}

/// A client knows its request, and perhaps never heard the answer.
#[tokio::test(flavor = "multi_thread")]
async fn anything_can_be_taken_back_by_its_request() {
    let (stage, sam) = office().await;
    let undo = |request: &str| json!({ "requests": [request] });
    let limited = |on| json!({ "ref": "/work", "on": on });
    let lee = stage.person("Lee").await;
    let dana = &stage.dana;
    send(
        &stage,
        dana,
        "a",
        "share",
        json!({ "ref": "/work", "user": "lee", "level": "read" }),
    )
    .await;
    send(&stage, dana, "b", "limit", limited(true)).await;
    send(
        &stage,
        dana,
        "c",
        "move",
        json!({ "ref": "/work/plan.txt", "name": "b.txt" }),
    )
    .await;
    send(&stage, dana, "d", "trash", json!({ "ref": "/work/b.txt" })).await;
    // Somebody else's request with the same ID is somebody else's.
    let other = stage.ok(&sam, "undo", undo("d")).await;
    assert_eq!(
        (&other["changes"], &other["skipped"]),
        (&json!([]), &json!([]))
    );
    for request in ["d", "c", "b", "a"] {
        let done = stage.ok(dana, "undo", undo(request)).await;
        assert_eq!(
            done["changes"].as_array().unwrap().len(),
            1,
            "{request}: {done}"
        );
    }
    assert_eq!(stage.names(&sam, "/work").await, ["plan.txt"]);
    assert_eq!(stage.level(&lee, "/work").await, None);
    let entry = stage.ok(dana, "get", json!({ "ref": "/work" })).await;
    assert_eq!(entry["limited"], false);
}

/// What was sent is sent. Taking its record away would only hide that.
#[tokio::test(flavor = "multi_thread")]
async fn what_reached_outside_cannot_be_taken_back() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    let sent = stage
        .ok(&sam, "call", json!({ "ref": list, "action": "send" }))
        .await;
    let undone = stage
        .ok(&sam, "undo", json!({ "changes": [sent["change"]] }))
        .await;
    assert_eq!(whys(&undone), ["list: cannot_be_undone"]);
    let history = stage.ok(&sam, "history", json!({ "ref": list })).await;
    let can: Vec<_> = history["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| &it["can_undo"])
        .collect();
    assert_eq!(can, [false, true]);
}

/// Undo is no way around access.
#[tokio::test(flavor = "multi_thread")]
async fn undo_needs_what_the_change_needed() {
    let (stage, sam) = office().await;
    let lee = stage.person("Lee").await;
    stage.make("/", "closed", "folder").await;
    let before = stage.ok(&stage.dana, "changes", json!({})).await["last"].clone();
    stage.share("/work", "lee", "admin").await;
    stage.make("/closed", "secret plan.txt", "text").await;
    write(&stage, &stage.dana, "/work/plan.txt", "x").await;
    let after = json!({ "after": before, "limit": 1000 });
    let all = stage.ok(&stage.dana, "changes", after).await;
    let all = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| it["change"].clone());
    let undo = json!({ "changes": all.collect::<Vec<_>>() });
    let done = stage.ok(&sam, "undo", undo).await;
    // Sam may write in the folder and not share it. That something happened
    // elsewhere is not theirs to know.
    assert_eq!(whys(&done), ["work: no_access"], "{done}");
    assert_eq!(stage.level(&lee, "/work").await.as_deref(), Some("admin"));
    assert_eq!(done["changes"].as_array().unwrap().len(), 1);
}

/// A driver may stop at the first thing that is wrong with a step. What is closed
/// to somebody must not slip through behind that.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_hides_what_is_closed_to_them_behind_something_else() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    let mut ids = Vec::new();
    for title in ["one", "two"] {
        let add = json!({ "ref": list, "action": "add", "input": { "title": title } });
        ids.push(stage.ok(&stage.dana, "call", add).await["reply"].clone());
    }
    ids.sort_by_key(|id| id.as_str().unwrap().to_owned());
    let set = async |titles: &[&str]| {
        stage.wait(1);
        let changes = ids.iter().zip(titles);
        let changes = changes.map(|(id, title)| {
            json!({ "patch": { "kind": "thing", "id": id, "fields": { "title": title } } })
        });
        let merge = json!({ "ref": list, "base": 0, "changes": changes.collect::<Vec<_>>() });
        stage.ok(&stage.dana, "merge", merge).await;
        let past = json!({ "ref": list, "limit": 1 });
        let past = stage.ok(&stage.dana, "history", past).await;
        past["items"][0]["change"].clone()
    };
    for (titles, may) in [
        // Whether it is valid is asked again, with nobody as the caller.
        (["stale", "stale"], true),
        (["reserved", "stale"], false),
        (["stale", "reserved"], false),
    ] {
        set(&titles).await;
        let plain = set(&["plain", "plain"]).await;
        let undo = json!({ "changes": [plain] });
        let done = stage.ok(&sam, "undo", undo).await;
        let why = if may { vec![] } else { vec!["list: no_access"] };
        assert_eq!(whys(&done), why, "{titles:?}: {done}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn history_says_what_happened_in_words() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "Boat" } });
    let made = stage.ok(&sam, "call", add).await;
    stage.wait(1000);
    stage
        .ok(&sam, "move", json!({ "ref": list, "name": "boats" }))
        .await;
    let read_to = json!({ "ref": list, "action": "read_to", "input": { "at": 1 } });
    stage.wait(1000);
    stage.ok(&sam, "call", read_to).await;

    let said = |page: &Value| -> Vec<String> {
        let items = page["items"].as_array().unwrap().iter();
        items
            .map(|it| {
                let said: nbk_core::Said = serde_json::from_value(it["said"][0].clone()).unwrap();
                let who = it["who"]["user"]["name"].as_str().unwrap();
                format!(
                    "{who} {}",
                    said.read(|value, _| value.as_str().unwrap_or("?").into())
                )
            })
            .collect()
    };
    let history = stage
        .ok(&stage.dana, "history", json!({ "ref": list }))
        .await;
    let expected = [
        "Sam renamed it from list",
        "Sam added Boat",
        "Dana added it",
    ];
    // What Sam did alone is not in there.
    assert_eq!(said(&history), expected);
    assert_eq!(history["items"][1]["change"], made["change"]);
    let record = format!("{list}#thing/{}", made["reply"].as_str().unwrap());
    let history = stage.ok(&sam, "history", json!({ "ref": record })).await;
    assert_eq!(said(&history), ["Sam added Boat"]);

    // Somebody who can open less hears less.
    let lee = stage.person("Lee").await;
    stage.share(&list, "lee", "read").await;
    let activity = stage.ok(&lee, "activity", json!({ "user": "sam" })).await;
    assert_eq!(
        said(&activity),
        ["Sam renamed it from list", "Sam added Boat"]
    );
    let activity = stage.ok(&sam, "activity", json!({ "limit": 1 })).await;
    let next = json!({ "limit": 1000, "after": activity["next"] });
    let rest = stage.ok(&sam, "activity", next).await;
    let all = stage.ok(&sam, "activity", json!({ "limit": 1000 })).await;
    let count = |page: &Value| page["items"].as_array().unwrap().len();
    assert_eq!(count(&activity) + count(&rest), count(&all));
}

/// Whoever has a few things hears what happened to those, each once and in order,
/// however much happens elsewhere. That is found in another way than for people
/// who can open everything, so it is compared with what Dana hears of the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_few_things_have_the_same_past_for_everybody() {
    let (stage, _) = office().await;
    let lee = stage.person("Lee").await;
    let inner = stage.make("/work", "inner", "folder").await;
    let deep = stage.make("/work/inner", "deep.txt", "text").await;
    stage.make("/", "far", "folder").await;
    let note = stage.make("/far", "note.txt", "text").await;
    stage.make("/far", "other.txt", "text").await;
    // One in another, one alone, and one with a folder in it that stays closed.
    stage.share("/work", "lee", "read").await;
    stage.share("/work/inner", "lee", "write").await;
    stage.share(&note, "lee", "read").await;
    let near = stage.make("/", "near", "folder").await;
    stage.make("/near", "closed", "folder").await;
    let hidden = stage.make("/near/closed", "hidden.txt", "text").await;
    let only = json!({ "ref": near, "user": "lee", "level": "read", "only_here": true });
    stage.ok(&stage.dana, "share", only).await;
    for n in 0..60 {
        stage.wait(1000);
        let at = match n % 20 {
            3 => &deep,
            7 => &note,
            11 => &hidden,
            _ => "/far/other.txt",
        };
        write(&stage, &stage.dana, at, &format!("{n}")).await;
    }

    let list = async |who: &Caller, limit: usize| {
        let (mut out, mut after) = (Vec::new(), Value::Null);
        loop {
            let ask = json!({ "limit": limit, "after": after });
            let page = stage.ok(who, "activity", ask).await;
            out.extend(page["items"].as_array().unwrap().iter().cloned());
            after = page["next"].clone();
            if after.is_null() {
                return out;
            }
        }
    };
    let mut expected = Vec::new();
    for line in list(&stage.dana, 1000).await {
        let get = stage.run(&lee, "get", json!({ "ref": line["ref"] })).await;
        if get.is_ok_and(|entry| !entry["level"].is_null()) {
            expected.push(line);
        }
    }
    let of = |at: &str| expected.iter().filter(|line| line["ref"] == at).count();
    assert!(of(&deep) >= 3 && of(&note) >= 3 && of(&inner) >= 1);
    assert_eq!(of(&hidden), 0);
    // And of their own folder, which is closed to Dana.
    let own = json!(format!("node:{}", lee.user));
    let (own, shared): (Vec<_>, Vec<_>) = list(&lee, 4)
        .await
        .into_iter()
        .partition(|line| line["ref"] == own);
    assert_eq!(own.len(), 1, "{own:?}");
    assert_eq!(shared, expected);

    // An AI on Dana's account that was given one file hears only of that.
    let only = [note.as_str()];
    let helper = stage.key(&stage.dana, "read", Some(&only));
    let helper = helper.await;
    let of_note = expected.iter().filter(|line| line["ref"] == json!(note));
    let of_note: Vec<_> = of_note.cloned().collect();
    assert_eq!(list(&helper, 2).await, of_note);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_catches_up_on_what_it_may_know() {
    let (stage, sam) = office().await;
    let first = stage.ok(&sam, "changes", json!({})).await;
    assert_eq!(first["items"], json!([]));
    let after = first["last"].clone();
    stage.make("/", "closed", "folder").await;
    stage.make("/work", "a.txt", "text").await;
    stage.make("/closed", "b.txt", "text").await;
    let next = stage.ok(&sam, "changes", json!({ "after": after })).await;
    let names: Vec<_> = next["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| &it["name"])
        .collect();
    assert_eq!(names, ["a.txt"]);
    // What it is now comes along, and nothing about what is closed.
    // The folder it is in comes too, because that is not empty any more.
    let entries = next["entries"].as_array().unwrap().iter();
    let mut entries: Vec<_> = entries.map(|it| (&it["name"], &it["filled"])).collect();
    entries.sort_by_key(|(name, _)| name.to_string());
    let (file, work) = (json!("a.txt"), json!("work"));
    assert_eq!(entries, [(&file, &json!(null)), (&work, &json!(true))]);
    assert_eq!(
        (&next["access"], &next["more"]),
        (&json!(false), &json!(false))
    );
    let again = stage
        .ok(&sam, "changes", json!({ "after": next["last"] }))
        .await;
    assert_eq!(
        (&again["items"], &again["last"]),
        (&json!([]), &next["last"])
    );
}

/// A device that was away has to know when to look at everything again, because
/// nobody tells it what was closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_hears_that_its_access_changed() {
    let (stage, sam) = office().await;
    let last = async || stage.ok(&sam, "changes", json!({})).await["last"].clone();
    let access = async |after: Value| {
        let all = json!({ "after": after, "limit": 1000 });
        stage.ok(&sam, "changes", all).await["access"] == true
    };
    stage.make("/work", "deep", "folder").await;
    stage.make("/", "elsewhere", "folder").await;

    let from = last().await;
    let rename = json!({ "ref": "/work/deep", "name": "deeper" });
    stage.ok(&stage.dana, "move", rename).await;
    stage.make("/work", "one more", "folder").await;
    assert!(!access(from).await, "nothing was opened or closed");

    let from = last().await;
    stage.share("/work", "sam", "read").await;
    assert!(access(from).await, "a lower level counts");

    let from = last().await;
    let out = json!({ "ref": "/work/deeper", "to": "/elsewhere" });
    stage.ok(&stage.dana, "move", out).await;
    assert!(access(from).await, "it went where Sam cannot follow");

    let from = last().await;
    let limit = json!({ "ref": "/work/one more", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    assert!(access(from).await, "it was limited");

    // Sam sees one folder in one that Sam cannot open, and that goes away.
    stage.make("/elsewhere", "own", "folder").await;
    stage.share("/elsewhere/own", "sam", "write").await;
    let own = stage
        .ok(&sam, "get", json!({ "ref": "/elsewhere/own" }))
        .await;
    let from = last().await;
    let trash = json!({ "ref": "/elsewhere" });
    stage.ok(&stage.dana, "trash", trash).await;
    assert!(access(from).await, "the folder around it was thrown away");
    let now = stage.ok(&sam, "get", json!({ "ref": own["ref"] })).await;
    assert!(now["trashed"].is_object(), "{now}");

    // The same with a folder that Sam can open. What was shared with Sam is further in,
    // behind one that is closed, so nothing says that it was in there.
    let outer = stage.make("/work", "outer", "folder").await;
    stage.make("/work/outer", "closed", "folder").await;
    let limit = json!({ "ref": "/work/outer/closed", "on": true });
    stage.ok(&stage.dana, "limit", limit).await;
    stage.make("/work/outer/closed", "ours", "folder").await;
    stage.share("/work/outer/closed/ours", "sam", "write").await;
    for op in ["trash", "restore"] {
        let from = last().await;
        stage.ok(&stage.dana, op, json!({ "ref": outer })).await;
        assert!(access(from).await, "{op}: something behind a closed folder");
    }

    // Everything in this one is open to Sam, so Sam hears all there is to hear.
    let plain = stage.make("/work", "plain", "folder").await;
    stage.make("/work/plain", "ours", "folder").await;
    stage.share("/work/plain/ours", "sam", "write").await;
    let from = last().await;
    stage
        .ok(&stage.dana, "trash", json!({ "ref": plain }))
        .await;
    assert!(!access(from).await, "nothing was opened or closed");
}

/// A share that ends by itself leaves no line in any list.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_hears_that_a_share_ran_out() {
    let (stage, _) = office().await;
    let lee = stage.person("Lee").await;
    let until = stage.now() + 1000;
    let share = json!({ "ref": "/work", "user": "lee", "level": "read", "until": until });
    stage.ok(&stage.dana, "share", share).await;
    let from = stage.ok(&lee, "changes", json!({})).await["last"].clone();
    let after = json!({ "after": from });
    assert_eq!(
        stage.ok(&lee, "changes", after.clone()).await["access"],
        false
    );
    stage.wait(2000);
    assert_eq!(stage.ok(&lee, "changes", after).await["access"], true);
}

/// A folder's Admins see who opened what in it. Whoever manages users sees what
/// somebody's AI opened, but only as far as they can open it themselves.
#[tokio::test(flavor = "multi_thread")]
async fn the_access_log_tells_no_more_than_it_should() {
    let (stage, sam) = office().await;
    let max = stage.person("Max").await;
    stage.share("/avatars", "max", "admin").await;
    let new = json!({ "in": "/avatars/sam", "name": "diary.txt", "text": "x" });
    let diary = stage.ok(&sam, "create", new).await["entry"]["ref"].clone();
    stage.ok(&sam, "read", json!({ "ref": diary })).await;
    for _ in 0..3 {
        stage
            .ok(&sam, "read", json!({ "ref": "/work/plan.txt" }))
            .await;
    }
    let log = stage
        .ok(&stage.dana, "opened", json!({ "ref": "/work" }))
        .await;
    let lines = log["items"].as_array().unwrap();
    assert_eq!((lines.len(), &lines[0]["times"]), (1, &json!(3)));
    let names = |log: Value| -> Vec<Value> {
        let mut names: Vec<_> = log["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it["name"].clone())
            .collect();
        names.sort_by_key(Value::to_string);
        names
    };
    let by = |user: Value| json!({ "user": user });
    let own = stage.ok(&sam, "opened_by", by(Value::Null)).await;
    assert_eq!(names(own), ["diary.txt", "plan.txt"]);
    let dana = stage.ok(&stage.dana, "opened_by", by(json!("sam"))).await;
    assert_eq!(
        names(dana),
        ["plan.txt"],
        "Dana looked into Sam's own folder"
    );
    let max = stage.ok(&max, "opened_by", by(json!("sam"))).await;
    assert_eq!(names(max), Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_a_quota_fills_up() {
    let (stage, sam) = office().await;
    stage.make("/work", "deep", "folder").await;
    let quota = |at: &str, bytes: Value| json!({ "ref": at, "bytes": bytes });
    stage
        .ok(&stage.dana, "set_quota", quota("/work", json!(5000)))
        .await;
    let new = |name: &str, bytes: usize| json!({ "in": "/work/deep", "name": name, "text": "x".repeat(bytes) });
    stage.ok(&sam, "create", new("a.txt", 3000)).await;
    let full = Err(Error::Full {
        what: "work".into(),
    });
    assert_eq!(stage.run(&sam, "create", new("b.txt", 3000)).await, full);
    let write = json!({ "ref": "/work/deep/a.txt", "text": "x".repeat(2500) });
    // The old version is kept, so it counts.
    assert_eq!(stage.run(&sam, "write", write.clone()).await, full);
    let usage = stage
        .ok(&stage.dana, "get_usage", json!({ "ref": "/work" }))
        .await;
    assert_eq!(
        (&usage["now"], &usage["quota"]),
        (&json!(3000), &json!(5000))
    );
    assert_eq!(usage["inside"][0]["name"], "deep");

    // Whoever is Admin of the folder itself cannot lift it.
    stage.share("/work", "sam", "admin").await;
    let no = Err(Error::NoAccess {
        needs: Level::Admin,
    });
    assert_eq!(
        stage
            .run(&sam, "set_quota", quota("/work", Value::Null))
            .await,
        no
    );
    stage
        .ok(&stage.dana, "set_quota", quota("/avatars/sam", json!(10)))
        .await;
    assert_eq!(
        stage
            .run(&sam, "set_quota", quota("/avatars/sam", Value::Null))
            .await,
        no
    );
    stage
        .ok(&stage.dana, "set_quota", quota("/work", Value::Null))
        .await;
    stage.ok(&sam, "write", write).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn apps_find_what_they_show_wherever_it_is() {
    let (stage, sam) = office().await;
    stage.make("/work", "launch", "example_calendar").await;
    stage.make("/", "private", "example_calendar").await;
    stage.make("/", "deep", "folder").await;
    stage.make("/deep", "deeper", "folder").await;
    stage
        .make("/deep/deeper", "trips", "example_calendar")
        .await;
    stage.share("/deep/deeper/trips", "sam", "read").await;
    stage.make("/work", "list", "list").await;
    let names = |page: &Value| -> Vec<String> {
        let items = page["items"].as_array().unwrap().iter();
        let mut names: Vec<_> = items
            .map(|it| it["name"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    let found = stage.ok(&sam, "find", json!({ "shape": "events" })).await;
    assert_eq!(names(&found), ["launch", "trips"]);
    let under = json!({ "shape": "events", "under": "/work" });
    assert_eq!(names(&stage.ok(&sam, "find", under).await), ["launch"]);
    let all = stage
        .ok(&stage.dana, "find", json!({ "shape": "events" }))
        .await;
    assert_eq!(names(&all), ["launch", "private", "trips"]);
    let first = stage
        .ok(
            &stage.dana,
            "find",
            json!({ "shape": "events", "limit": 2 }),
        )
        .await;
    let rest = json!({ "shape": "events", "limit": 2, "after": first["next"] });
    let rest = stage.ok(&stage.dana, "find", rest).await;
    assert_eq!(names(&first).len() + names(&rest).len(), 3);

    // Shared with Sam: the two tops, and nothing that is inside one of them.
    stage.share("/work/list", "sam", "admin").await;
    let shared = stage.ok(&sam, "shared", json!({})).await;
    assert_eq!(names(&shared), ["trips", "work"]);
    assert_eq!(
        shared["items"][0]["above"],
        json!([]),
        "it told what is above"
    );
    assert_eq!(
        names(&stage.ok(&stage.dana, "shared", json!({})).await),
        [""; 0]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_driver_tells_the_history_of_what_it_lists() {
    let stage = Stage::new().await;
    let sam = stage.person("sam").await;
    stage.make("/", "things", "list").await;
    let ask = |after: Value| json!({ "ref": "/things/log/old.txt", "limit": 2, "after": after });
    let page = stage.ok(&stage.dana, "history", ask(Value::Null)).await;
    let first = &page["items"][0];
    assert_eq!(first["name"], "old.txt");
    assert_eq!(first["ref"], page["items"][1]["ref"]);
    assert_eq!(first["at"], 3);
    assert_eq!(first["can_undo"], false);
    // What somebody else wrote is never taken for a place to put a value.
    assert_eq!(first["said"][0]["text"], "{text}");
    let values = json!({ "id": "c3", "text": "Change {n} 3" });
    assert_eq!(first["said"][0]["values"], values);
    // Somebody whom nobody here knows is there by the name they had.
    assert_eq!(first["who"]["user"], Value::Null);
    assert_eq!(first["who"]["name"], "Mika 3");

    assert_eq!(page["items"][1]["who"]["user"]["name"], "Dana");
    assert_eq!(page["items"][1]["who"].get("name"), None);

    let rest = stage
        .ok(&stage.dana, "history", ask(page["next"].clone()))
        .await;
    assert_eq!(rest["items"].as_array().unwrap().len(), 1);
    assert_eq!(rest["items"][0]["who"]["name"], "Mika 1");
    assert_eq!(rest["next"], Value::Null);

    // Whoever cannot open it hears the same whatever is there.
    let no = Err(Error::NoAccess { needs: Level::Read });
    for at in [
        "/things/log/old.txt",
        "/things/log/new.txt",
        "/nothing/log/old.txt",
    ] {
        let closed = stage.run(&sam, "history", json!({ "ref": at })).await;
        assert_eq!(closed, no, "{at}");
    }
    stage.share("/things", "sam", "read").await;
    stage.ok(&sam, "history", ask(Value::Null)).await;
    let wrong = json!({ "ref": "/things/log/new.txt" });
    let wrong = stage.run(&sam, "history", wrong).await;
    assert!(matches!(wrong, Err(Error::NotFound { .. })), "{wrong:?}");
}

/// Lets somebody do something at the very moment before the next save.
fn meanwhile(stage: &Stage, who: &Caller, id: &str, input: Value) {
    let (tree, who) = (stage.tree.clone(), who.clone());
    let op = Op::parse(id, input).unwrap();
    let runtime = tokio::runtime::Handle::current();
    stage.hooks.before_save.set(move || {
        let done =
            std::thread::spawn(move || runtime.block_on(async { tree.run(&who, op.into()).await }));
        done.join().unwrap().unwrap();
    });
}

/// Others keep adding to a list while somebody takes something back. That is
/// not a reason to give up, unless they changed the same.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_does_not_give_up_because_others_are_busy() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    let add = |title: &str| json!({ "ref": list, "action": "add", "input": { "title": title } });
    let boat = stage.ok(&sam, "call", add("Boat")).await["reply"].clone();
    let count = json!({ "ref": list, "action": "count", "on": boat });
    let counted = async || {
        let query = json!({ "ref": list, "query": { "kind": "thing", "limit": 10 } });
        let all = stage.ok(&sam, "query", query).await["items"].clone();
        let all = all.as_array().unwrap().clone();
        let boat = all.iter().find(|thing| thing["id"] == boat).unwrap();
        (all.len(), boat["fields"]["count"].clone())
    };

    let change = stage.ok(&sam, "call", count.clone()).await["change"].clone();
    let undo = json!({ "changes": [change] });
    meanwhile(&stage, &stage.dana, "call", add("Raft"));
    let undone = stage.ok(&sam, "undo", undo).await;
    assert!(stage.hooks.before_save.is_done());
    assert_eq!(undone["changes"], json!([change]), "{undone:#}");
    assert_eq!(counted().await, (2, Value::Null));

    // Nobody loses what they did to the same thing.
    let change = stage.ok(&sam, "call", count.clone()).await["change"].clone();
    let undo = json!({ "changes": [change] });
    meanwhile(&stage, &stage.dana, "call", count);
    let undone = stage.ok(&sam, "undo", undo).await;
    assert_eq!(whys(&undone), ["list: changed_since"], "{undone:#}");
    let who = &undone["skipped"][0]["why"]["who"];
    assert_eq!(who["user"]["name"], "Dana", "{undone:#}");
    assert_eq!(counted().await, (2, json!(2)));

    // The same for a file.
    write(&stage, &sam, "/work/plan.txt", "good").await;
    write(&stage, &sam, "/work/plan.txt", "bad").await;
    let history = json!({ "ref": "/work/plan.txt" });
    let change = stage.ok(&sam, "history", history).await["items"][0]["change"].clone();
    let better = json!({ "ref": "/work/plan.txt", "text": "better" });
    meanwhile(&stage, &stage.dana, "write", better);
    let undone = stage.ok(&sam, "undo", json!({ "changes": [change] })).await;
    assert_eq!(whys(&undone), ["plan.txt: changed_since"], "{undone:#}");
    assert_eq!(text(&stage, "/work/plan.txt").await, "better");
}

/// The same with nobody holding back: five people add, and one takes back.
#[tokio::test(flavor = "multi_thread")]
async fn an_undo_gets_through_a_crowd() {
    let (stage, sam) = office().await;
    let stage = std::sync::Arc::new(stage);
    let list = stage.make("/work", "list", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "Boat" } });
    let boat = stage.ok(&sam, "call", add.clone()).await["reply"].clone();
    let busy: Vec<_> = (0..5)
        .map(|_| {
            let (stage, add) = (stage.clone(), add.clone());
            tokio::spawn(async move {
                for _ in 0..20 {
                    stage.ok(&stage.dana, "call", add.clone()).await;
                }
            })
        })
        .collect();
    let count = json!({ "ref": list, "action": "count", "on": boat });
    for _ in 0..15 {
        let change = stage.ok(&sam, "call", count.clone()).await["change"].clone();
        let undone = stage.ok(&sam, "undo", json!({ "changes": [change] })).await;
        assert_eq!(undone["changes"], json!([change]), "{undone:#}");
    }
    for one in busy {
        one.await.unwrap();
    }
    let query = json!({ "ref": list, "query": { "kind": "thing", "limit": 200 } });
    let all = stage.ok(&sam, "query", query).await["items"].clone();
    assert_eq!(all.as_array().unwrap().len(), 101);
}

/// Three things in one record, taken back one after the other. The driver wrote
/// something of its own with each of them, and that is nobody's change. What
/// somebody else did in between stays, and is still in the way of the same field.
#[tokio::test(flavor = "multi_thread")]
async fn what_only_keeps_count_does_not_stop_an_undo() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "Boat" } });
    let boat = stage.ok(&sam, "call", add).await["reply"].clone();
    let set = async |who: &nbk_core::Caller, input: Value| {
        let set = json!({ "ref": list, "action": "set", "on": boat, "input": input });
        stage.ok(who, "call", set).await["change"].clone()
    };
    let undo = async |change: &Value| {
        let undone = stage.ok(&sam, "undo", json!({ "changes": [change] })).await;
        whys(&undone)
    };
    let fields = async || {
        let query = json!({ "ref": list, "query": { "kind": "thing" } });
        stage.ok(&sam, "query", query).await["items"][0]["fields"].clone()
    };
    let file = stage.make("/work", "hull.txt", "text").await;

    let title = set(&sam, json!({ "title": "Raft" })).await;
    let count = set(&sam, json!({ "count": 3 })).await;
    set(&stage.dana, json!({ "about": file })).await;
    let who = set(&sam, json!({ "who": sam.user })).await;
    let touched = fields().await["touched"].clone();
    for change in [&who, &count, &title] {
        assert_eq!(undo(change).await, Vec::<String>::new());
    }
    let now = fields().await;
    assert_eq!(now["title"], "Boat");
    assert_eq!(now["about"], file, "what Dana did stays");
    assert_eq!([&now["count"], &now["who"]], [&Value::Null, &Value::Null]);
    // It still says when it was last touched, and not when it was before that.
    assert_eq!(now["touched"], touched);

    // Somebody changed the same field since, and that is no matter of counting.
    let mine = set(&sam, json!({ "title": "Canoe" })).await;
    set(&stage.dana, json!({ "title": "Kayak" })).await;
    assert_eq!(undo(&mine).await, ["list: changed_since"]);
    assert_eq!(fields().await["title"], "Kayak");
}

/// A driver says that an action needs an Admin, and guards it nowhere else. Then
/// taking back what it did needs one too, and so does taking back the taking back.
#[tokio::test(flavor = "multi_thread")]
async fn undo_needs_the_level_of_the_action() {
    let (stage, sam) = office().await;
    let list = stage.make("/work", "list", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "Boat" } });
    let added = stage.ok(&stage.dana, "call", add).await["change"].clone();
    let count = async || {
        let all = json!({ "ref": list, "query": { "kind": "thing" } });
        let all = stage.ok(&sam, "query", all).await["items"].clone();
        all.as_array().unwrap().len()
    };
    let clear = json!({ "ref": list, "action": "clear" });
    let refused = stage.run(&sam, "call", clear.clone()).await;
    let needs = Level::Admin;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    let cleared = stage.ok(&stage.dana, "call", clear).await["change"].clone();

    for preview in [true, false] {
        let undo = json!({ "changes": [cleared], "preview": preview });
        let undone = stage.ok(&sam, "undo", undo).await;
        assert_eq!(whys(&undone), ["list: no_access"], "{undone:#}");
    }
    assert_eq!(count().await, 0);
    let undo = json!({ "changes": [cleared] });
    let undone = stage.ok(&stage.dana, "undo", undo).await;
    assert_eq!(count().await, 1);
    // Clearing it again this way is still clearing it, also after a restart.
    let stage = stage.again();
    let again = stage
        .ok(&sam, "undo", json!({ "changes": undone["by"] }))
        .await;
    assert_eq!(whys(&again), ["list: no_access"], "{again:#}");
    // What anybody with Write could do is theirs to take back.
    let ours = stage.ok(&sam, "undo", json!({ "changes": [added] })).await;
    assert_ne!(whys(&ours), ["list: no_access"], "{ours:#}");
}

/// Copying one record left a line in the log, and copying all of them did not.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_reads_all_of_it_is_in_the_log() {
    let (stage, sam) = office().await;
    let of_things = |list: &str| json!({ "ref": list, "query": { "kind": "thing" } });
    let mut wrong = Vec::new();
    for (n, op) in ["query", "tally", "record_changes", "call"]
        .iter()
        .enumerate()
    {
        let list = stage.make("/work", &format!("list {n}"), "list").await;
        let add = json!({ "ref": list, "action": "add", "input": { "title": "Boat" } });
        let ask = match *op {
            "record_changes" => json!({ "ref": list, "after": 0 }),
            "call" => json!({ "ref": list, "action": "today" }),
            _ => of_things(&list),
        };
        let opened = async || {
            let opened = json!({ "ref": list, "user": "sam" });
            let opened = stage.ok(&stage.dana, "opened", opened).await;
            opened["items"].as_array().unwrap().len()
        };
        // There is nothing in it yet, so there is nothing to read.
        if *op != "call" {
            stage.ok(&sam, op, ask.clone()).await;
            assert_eq!(opened().await, 0, "{op}");
        }
        stage.ok(&stage.dana, "call", add).await;
        stage.ok(&sam, op, ask).await;
        if opened().await != 1 {
            wrong.push(*op);
        }
    }
    assert!(
        wrong.is_empty(),
        "nobody can see that Sam did this: {wrong:?}"
    );
    // How far somebody has read is only theirs, and so is looking at that.
    let list = stage.make("/work", "mine", "list").await;
    let read_to = json!({ "ref": list, "action": "read_to", "input": { "at": 1 } });
    stage.ok(&sam, "call", read_to).await;
    let own = json!({ "ref": list, "query": { "kind": "mark" } });
    stage.ok(&sam, "query", own).await;
    let opened = json!({ "ref": list, "user": "sam" });
    let opened = stage.ok(&stage.dana, "opened", opened).await;
    assert_eq!(opened["items"], json!([]));
}

/// Copies everything in a folder. Whatever was there before goes.
fn copy(from: &std::path::Path, to: &std::path::Path) {
    let _ = std::fs::remove_dir_all(to);
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let place = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &place),
            false => _ = std::fs::copy(entry.path(), place).unwrap(),
        }
    }
}

/// A device says up to where it knows what happened. If the server was put back
/// from before that, it has to say so, or the device waits for changes with
/// numbers that others got, and believes in what is gone.
#[tokio::test]
async fn a_device_learns_that_the_server_was_put_back() {
    let backup = tempfile::tempdir().unwrap();
    // All of it, or only the central file. Then the storage notices by itself.
    for all_of_it in [true, false] {
        let mut stage = Stage::new().await;
        let sam = stage.person("sam").await;
        stage.make("/", "work", "folder").await;
        stage.share("/work", "sam", "write").await;
        for name in ["plan.txt", "other.txt"] {
            stage.make("/work", name, "text").await;
        }
        write(&stage, &stage.dana, "/work/plan.txt", "one").await;
        let news = async |stage: &Stage, from: &Value| {
            let ask = json!({ "after": from["last"], "seen": from["mark"] });
            stage.ok(&sam, "changes", ask).await
        };
        let first = stage.ok(&sam, "changes", json!({})).await;
        assert_eq!(first["restored"], false);
        stage = stage.after(|folder| copy(folder, backup.path()));

        // Starting again is not being put back.
        let start = news(&stage, &first).await;
        assert_eq!(start["restored"], false);
        assert_eq!(start["mark"], first["mark"]);
        assert_ne!(start["started"], first["started"]);
        assert_eq!(start["started"], news(&stage, &start).await["started"]);

        for text in ["two", "three", "four"] {
            write(&stage, &stage.dana, "/work/plan.txt", text).await;
        }
        let known = news(&stage, &first).await;
        assert_eq!(known["items"].as_array().unwrap().len(), 3);
        assert_eq!(known["restored"], false);
        assert_ne!(known["mark"], first["mark"]);

        stage = stage.after(|folder| match all_of_it {
            true => copy(backup.path(), folder),
            false => {
                for more in ["-wal", "-shm"] {
                    let _ = std::fs::remove_file(folder.join(format!("org.db{more}")));
                }
                let place = "org.db";
                std::fs::copy(backup.path().join(place), folder.join(place)).unwrap();
            }
        });
        // Others go on, up to the very same number and further.
        for n in 0..5 {
            let late = news(&stage, &known).await;
            assert_eq!(late["restored"], true, "{n} later, {all_of_it}: {late}");
            assert_eq!(
                (&late["items"], &late["access"]),
                (&json!([]), &json!(true))
            );
            // From there it goes on as always.
            assert_eq!(news(&stage, &late).await["restored"], false);
            stage.wait(1000);
            write(&stage, &stage.dana, "/work/other.txt", &n.to_string()).await;
            let next = news(&stage, &late).await;
            assert_eq!(next["items"].as_array().unwrap().len(), 1, "{next}");
        }
        // Whoever only knows what the backup has too missed nothing.
        assert_eq!(news(&stage, &first).await["restored"], false);
    }
}

/// Somebody loses access. A server that is put back from before that has forgotten
/// it, so whoever can open the same thing is told now. Nobody else is.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_hears_that_somebody_else_lost_access() {
    let stage = Stage::new().await;
    let (sam, lee, noor) = (
        stage.person("sam").await,
        stage.person("lee").await,
        stage.person("noor").await,
    );
    stage.make("/", "work", "folder").await;
    stage.make("/work", "plans", "folder").await;
    stage.make("/work", "open", "folder").await;
    stage.make("/work/open", "boat.txt", "text").await;
    stage.make("/", "other", "folder").await;
    stage.share("/work", "sam", "write").await;
    stage.share("/other", "noor", "write").await;
    let now = async |who: &nbk_core::Caller| {
        let now = stage.ok(who, "changes", json!({})).await;
        assert_eq!(now["lost_access"], false);
        now["last"].clone()
    };
    let mut at = Vec::new();
    for who in [&stage.dana, &sam, &noor] {
        at.push(now(who).await);
    }
    // Who hears it after something was done: Dana, Sam and Noor.
    let mut hears = async |what: &str, input: Value| {
        stage.ok(&stage.dana, what, input).await;
        let mut heard = Vec::new();
        for (who, at) in [&stage.dana, &sam, &noor].into_iter().zip(&mut at) {
            let ask = json!({ "after": at, "limit": 1000 });
            let news = stage.ok(who, "changes", ask).await;
            *at = news["last"].clone();
            heard.push(news["lost_access"] == true);
        }
        heard
    };
    let (nobody, both) = ([false; 3], [true, true, false]);
    let share = |level: &str| json!({ "ref": "/work/open", "user": "lee", "level": level });
    assert_eq!(hears("share", share("write")).await, nobody, "somebody new");
    assert_eq!(hears("share", share("read")).await, nobody, "still gets in");
    let lee_out = json!({ "ref": "/work/open", "user": "lee" });
    assert_eq!(hears("unshare", lee_out).await, both);
    assert_eq!(hears("share", share("read")).await, nobody);

    // Into a folder that Lee cannot open, and around in there.
    let to = |from: &str, to: &str| json!({ "ref": from, "to": to });
    let moved = to("/work/open/boat.txt", "/work/plans");
    assert_eq!(hears("move", moved).await, both);
    let renamed = json!({ "ref": "/work/plans/boat.txt", "name": "ship.txt" });
    assert_eq!(hears("move", renamed).await, nobody);
    let moved = to("/work/plans/ship.txt", "/work/open");
    assert_eq!(hears("move", moved).await, nobody);

    // Its own list of people, and Sam is not on it any more.
    let limit = json!({ "ref": "/work/plans", "on": true });
    let limited = hears("limit", limit).await;
    assert_eq!((limited[0], limited[2]), (true, false));

    // An account that is turned off.
    let off = json!({ "user": "lee", "on": false });
    assert_eq!(hears("turn_avatar", off).await, both);
    let on = json!({ "user": "lee", "on": true });
    assert_eq!(hears("turn_avatar", on).await, nobody);

    // A link for anybody.
    let link = json!({ "ref": "/work/open", "name": "for the printer" });
    let link = stage.ok(&stage.dana, "make_link", link).await["connection"]["id"].clone();
    let end = json!({ "ref": "/work/open", "id": link });
    assert_eq!(hears("end_link", end).await, both);
    let _ = lee;
}
