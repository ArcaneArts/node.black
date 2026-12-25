//! What points at something, and who may know.

use crate::search::{search, settle};
use crate::stage::Stage;
use nbk_core::{Caller, Error};
use nbk_driver::{Level, Value, json};
use tempfile::TempDir;

/// Where something is mentioned, as `name#record type` or only the name.
async fn pointing(stage: &Stage, who: &Caller, at: &str) -> Vec<String> {
    let page = stage.ok(who, "backlinks", json!({ "ref": at })).await;
    assert_eq!(page["next"], json!(null));
    let shown = |it: &Value| {
        let name = it["entry"]["name"].as_str().unwrap();
        let part = it["ref"].as_str().unwrap().split_once('#');
        let kind = part.map(|(_, part)| part.split('/').next().unwrap());
        kind.map_or_else(|| name.to_owned(), |kind| format!("{name}#{kind}"))
    };
    let mut all: Vec<_> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(shown)
        .collect();
    all.sort();
    all
}

/// A plan, and everything that can point at it, in a folder and in another one.
async fn office() -> (Stage, String, TempDir) {
    let stage = Stage::new().await;
    let folder = tempfile::tempdir().unwrap();
    search(&stage, folder.path());
    let dana = &stage.dana;
    for name in ["work", "closed"] {
        stage.make("/", name, "folder").await;
    }
    let plan = stage.make("/work", "plan.md", "example_note").await;
    for folder in ["work", "closed"] {
        let at = format!("/{folder}");
        let link = json!({ "in": at, "to": plan, "name": format!("{folder} link") });
        stage.ok(dana, "link", link).await;
        let list = stage.make(&at, &format!("{folder} list"), "list").await;
        let add = json!({ "title": "Read it", "about": plan });
        let add = json!({ "ref": list, "action": "add", "input": add });
        stage.ok(dana, "call", add).await;
        // In the text of a title, with something behind it.
        let add = json!({ "title": format!("See {plan}, please") });
        let add = json!({ "ref": list, "action": "add", "input": add });
        stage.ok(dana, "call", add).await;
        let note = format!("{folder} talk.md");
        let note = stage.make(&at, &note, "example_note").await;
        let text = format!("It is in [the plan]({plan}), and again: {plan}.");
        stage
            .ok(dana, "write", json!({ "ref": note, "text": text }))
            .await;
    }
    settle(&stage).await;
    (stage, plan, folder)
}

#[tokio::test(flavor = "multi_thread")]
async fn links_fields_and_texts_are_found_from_the_other_end() {
    let (stage, plan, _folder) = office().await;
    let sam = stage.person("Sam").await;
    let closed = stage.run(&sam, "backlinks", json!({ "ref": plan })).await;
    let needs = Level::Read;
    assert_eq!(closed, Err(Error::NoAccess { needs }));

    let all = pointing(&stage, &stage.dana, &plan).await;
    assert_eq!(
        all,
        [
            "closed link",
            "closed list#thing",
            "closed list#thing",
            "closed talk.md",
            "work link",
            "work list#thing",
            "work list#thing",
            "work talk.md"
        ]
    );
    // By path, and through a link, it is about the same.
    assert_eq!(
        pointing(&stage, &stage.dana, "/closed/closed link").await,
        all
    );
    // Whoever cannot open a place does not hear that something in it does.
    stage.share("/work", "sam", "read").await;
    let works: Vec<_> = all
        .into_iter()
        .filter(|it| it.starts_with("work"))
        .collect();
    assert_eq!(pointing(&stage, &sam, &plan).await, works);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_follows_every_change() {
    let (stage, plan, _folder) = office().await;
    let dana = &stage.dana;
    let empty = json!({ "ref": "/work/work talk.md", "text": "never mind" });
    stage.ok(dana, "write", empty).await;
    stage.ok(dana, "trash", json!({ "ref": "/closed" })).await;
    settle(&stage).await;
    let sam = stage.person("Sam").await;
    stage.share("/", "sam", "read").await;
    let left = ["work link", "work list#thing", "work list#thing"];
    assert_eq!(pointing(&stage, &sam, &plan).await, left);
    // What is in the trash leads nowhere, also for people who can put it back.
    assert_eq!(pointing(&stage, dana, &plan).await, left);

    let list = stage
        .ok(dana, "get", json!({ "ref": "/work/work list" }))
        .await;
    let list = list["ref"].as_str().unwrap();
    let things = json!({ "ref": list, "query": { "kind": "thing" } });
    let things = stage.ok(dana, "query", things).await["items"].clone();
    for thing in things.as_array().unwrap() {
        let gone = json!([{ "remove": { "kind": "thing", "id": thing["id"] } }]);
        let gone = json!({ "ref": list, "base": 0, "changes": gone });
        stage.ok(dana, "merge", gone).await;
    }
    stage
        .ok(dana, "trash", json!({ "ref": "/work/work link" }))
        .await;
    settle(&stage).await;
    assert_eq!(pointing(&stage, &sam, &plan).await, [""; 0]);
}

/// Something that only one person can see points somewhere. Nobody else is told,
/// and they see it by the ID that they know.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_personal_only_points_for_its_owner() {
    let (stage, plan, _folder) = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "write").await;
    let before = pointing(&stage, &stage.dana, &plan).await;
    let mark = json!({ "at": 1, "words": format!("leave before {plan} is out") });
    let mark = json!([{ "put": { "kind": "mark", "id": "here", "fields": mark } }]);
    let mark = json!({ "ref": "/work/work list", "base": 0, "changes": mark });
    stage.ok(&sam, "merge", mark).await;
    settle(&stage).await;
    assert_eq!(pointing(&stage, &stage.dana, &plan).await, before);
    let page = stage.ok(&sam, "backlinks", json!({ "ref": plan })).await;
    let marks = page["items"].as_array().unwrap().iter();
    let marks = marks.map(|it| it["ref"].as_str().unwrap());
    let marks: Vec<_> = marks.filter(|at| at.contains("#mark/")).collect();
    assert_eq!(marks.len(), 1, "{page}");
    assert!(marks[0].ends_with("#mark/here"), "{marks:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_comment_points_from_its_conversation() {
    let (stage, plan, _folder) = office().await;
    let note = "/work/work talk.md";
    let say = json!({ "ref": note, "text": format!("Compare {plan}") });
    let talk = stage.ok(&stage.dana, "comment", say).await["id"].clone();
    let more = json!({ "ref": note, "thread": talk, "text": format!("And {plan} again") });
    stage.ok(&stage.dana, "comment", more).await;
    settle(&stage).await;
    let page = stage
        .ok(&stage.dana, "backlinks", json!({ "ref": plan }))
        .await;
    let talks = page["items"].as_array().unwrap().iter();
    let talks = talks.map(|it| it["ref"].as_str().unwrap().to_owned());
    let talks: Vec<_> = talks.filter(|at| at.contains("#_")).collect();
    let talk = format!("#_talk/{}", talk.as_str().unwrap());
    assert!(talks.len() == 1 && talks[0].ends_with(&talk), "{talks:?}");
}

/// Asked about one record, only what points at that one counts. A node is full of
/// things that point at each other, and that is no news.
#[tokio::test(flavor = "multi_thread")]
async fn one_record_has_backlinks_of_its_own() {
    let (stage, _, _folder) = office().await;
    let dana = &stage.dana;
    let list = stage
        .ok(dana, "get", json!({ "ref": "/work/work list" }))
        .await;
    let list = list["ref"].as_str().unwrap().to_owned();
    let things = json!({ "ref": list, "query": { "kind": "thing" } });
    let things = stage.ok(dana, "query", things).await["items"].clone();
    let one = format!("{list}#thing/{}", things[0]["id"].as_str().unwrap());
    let two = format!("{list}#thing/{}", things[1]["id"].as_str().unwrap());
    for (folder, at) in [("work", &one), ("closed", &two)] {
        let add = json!({ "title": "x", "about": at });
        let add =
            json!({ "ref": format!("/{folder}/{folder} list"), "action": "add", "input": add });
        stage.ok(dana, "call", add).await;
    }
    assert_eq!(pointing(&stage, dana, &one).await, ["work list#thing"]);
    assert_eq!(pointing(&stage, dana, &two).await, ["closed list#thing"]);
    assert_eq!(pointing(&stage, dana, &list).await, ["closed list#thing"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn many_of_them_come_page_by_page() {
    let (stage, plan, _folder) = office().await;
    let sam = stage.person("Sam").await;
    stage.share("/work", "sam", "read").await;
    for n in 0..30 {
        let folder = if n % 2 == 0 { "work" } else { "closed" };
        let add = json!({ "title": format!("{n} {plan} {plan}#x/{n}"), "about": plan });
        let add =
            json!({ "ref": format!("/{folder}/{folder} list"), "action": "add", "input": add });
        stage.ok(&stage.dana, "call", add).await;
    }
    settle(&stage).await;
    for (who, expected) in [(&stage.dana, 38), (&sam, 19)] {
        let (mut all, mut after) = (Vec::new(), Value::Null);
        loop {
            let ask = json!({ "ref": plan, "after": after, "limit": 4 });
            let page = stage.ok(who, "backlinks", ask).await;
            let items = page["items"].as_array().unwrap().iter();
            all.extend(items.map(|it| it["ref"].as_str().unwrap().to_owned()));
            after = page["next"].clone();
            if after.is_null() {
                break;
            }
        }
        let every = all.len();
        all.sort();
        all.dedup();
        assert_eq!((every, all.len()), (expected, expected));
    }
}
