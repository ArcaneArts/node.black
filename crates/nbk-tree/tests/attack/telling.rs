//! Answers, errors and sizes that tell somebody what they may not know.

use crate::ground::Ground;
use nbk_core::{Caller, Core, Event, Events, op};
use nbk_driver::{Value, json};
use std::time::Duration;

/// "Asking for a path that leads through a folder you cannot see says no access,
/// whether or not there is something. Otherwise the answer would tell."
///
/// So for every operation, the answer about something that is there has to be the
/// same as the answer about something that is not.
#[tokio::test(flavor = "multi_thread")]
async fn no_operation_tells_whether_a_path_is_there() {
    let ground = Ground::new().await;
    let nora = ground.person("Nora").await;
    let sam = ground.person("Sam").await;
    ground.make("/", "closed", "folder").await;
    ground.make("/closed", "folder", "folder").await;
    ground.make("/closed", "board", "board").await;
    ground.text("/closed", "file", "secret").await;
    let link = json!({ "in": "/closed", "to": "/closed/folder", "name": "link" });
    ground.ok(&ground.dana, "link", link).await;
    let diary = json!({ "in": "/avatars/sam", "name": "folder", "kind": "folder" });
    ground.ok(&sam, "create", diary).await;
    // Something of their own, to do things with.
    ground
        .make_as(&nora, "/avatars/nora", "board", "board")
        .await;
    ground
        .make_as(&nora, "/avatars/nora", "file", "folder")
        .await;

    let mut told = Vec::new();
    for folder in ["/closed", "/avatars/sam"] {
        for name in ["folder", "board", "file", "link", "folder/x", "file/x"] {
            let there = questions(&format!("{folder}/{name}"));
            let missing = questions(&format!("{folder}/nothing"));
            for ((id, there), (_, missing)) in there.into_iter().zip(missing) {
                let asked = there.to_string();
                let there = ground.run(&nora, id, there).await;
                let missing = ground.run(&nora, id, missing).await;
                if there != missing {
                    told.push(format!(
                        "{id} {asked}\n    there: {there:?}\n    not:   {missing:?}"
                    ));
                }
            }
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// Every operation that takes a path, with this one.
fn questions(at: &str) -> Vec<(&'static str, Value)> {
    let about = json!({ "ref": at });
    let with = |more: Value| {
        let mut input = about.clone();
        let input_fields = input.as_object_mut().unwrap();
        input_fields.extend(more.as_object().unwrap().clone());
        input
    };
    let mine = "/avatars/nora/board";
    let mut out: Vec<_> = [
        "get",
        "describe",
        "list",
        "backlinks",
        "trash",
        "restore",
        "delete",
        "get_settings",
        "read",
        "get_record",
        "get_status",
        "get_access",
        "history",
        "opened",
        "get_usage",
        "comments",
        "here",
        "ask_access",
    ]
    .map(|id| (id, about.clone()))
    .into();
    out.extend([
        ("create", json!({ "in": at, "name": "x", "text": "x" })),
        ("link", json!({ "in": at, "to": "/avatars/nora" })),
        (
            "link",
            json!({ "in": "/avatars/nora", "to": at, "name": "x" }),
        ),
        ("move", with(json!({ "name": "x" }))),
        ("move", json!({ "ref": mine, "to": at })),
        ("set_settings", with(json!({ "own": {} }))),
        ("set_quota", with(json!({ "bytes": 1 }))),
        ("set_secret", with(json!({ "name": "x", "secret": "x" }))),
        ("write", with(json!({ "text": "x" }))),
        ("query", with(json!({ "query": { "kind": "note" } }))),
        ("tally", with(json!({ "query": { "kind": "note" } }))),
        ("call", with(json!({ "action": "add" }))),
        (
            "call",
            json!({ "ref": mine, "action": "add", "input": { "about": at } }),
        ),
        (
            "call",
            json!({ "ref": mine, "action": "add", "input": { "file": at } }),
        ),
        ("merge", with(json!({ "base": 0, "changes": [] }))),
        ("share", with(json!({ "user": "nora", "level": "read" }))),
        ("unshare", with(json!({ "user": "nora" }))),
        ("limit", with(json!({ "on": true }))),
        ("refuse_access", with(json!({ "user": "nora" }))),
        (
            "connect",
            json!({ "name": "x", "kind": "key", "level": "read", "only": [at] }),
        ),
        ("find", json!({ "under": at })),
        ("search", json!({ "text": "x", "under": at })),
        ("list_trash", json!({ "under": at })),
        ("activity", json!({ "under": at })),
        ("undo_since", json!({ "since": 0, "under": at })),
        ("comment", with(json!({ "text": "x" }))),
        ("set_comment", with(json!({ "id": "x" }))),
        ("resolve", with(json!({ "thread": "x", "on": true }))),
        ("silence", with(json!({ "tell": "nothing" }))),
        ("arrive", with(json!({ "screen": "1" }))),
        ("leave", with(json!({ "screen": "1" }))),
        ("signal", with(json!({ "message": "typing" }))),
        ("join_call", with(json!({ "screen": "1" }))),
        ("leave_call", about.clone()),
        ("signal_call", with(json!({ "screen": "1", "to": "2" }))),
    ]);
    out
}

async fn total(ground: &Ground, who: &Caller, at: &str) -> Value {
    ground.ok(who, "get", json!({ "ref": at })).await["total"].clone()
}

/// "Null if there is something in it that you may not open, because the number
/// would tell."
#[tokio::test(flavor = "multi_thread")]
async fn a_total_does_not_count_what_only_this_folder_leaves_closed() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.make("/work", "pay", "folder").await;
    ground.text("/work", "plan.txt", "0123456789").await;
    ground.share_only("/work", "sam", "read").await;
    let salaries = "x".repeat(1000);
    ground.text("/work/pay", "salaries.txt", &salaries).await;
    assert_eq!(ground.level(&sam, "/work/pay").await, None);
    assert_eq!(total(&ground, &sam, "/work").await, json!(null));
}

/// A draft is only its owner's. The revision of the board and who changed it last
/// are for everybody.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_shows_in_no_number() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    let board = ground.make("/", "board", "board").await;
    ground.share(&board, "sam", "read").await;
    let about = json!({ "ref": board });
    let before = ground.ok(&ground.dana, "get", about.clone()).await;
    ground.wait(1000);
    let text = "I quit. ".repeat(100);
    let draft = json!({ "ref": board, "action": "draft", "input": { "text": text } });
    ground.ok(&sam, "call", draft).await;
    let after = ground.ok(&ground.dana, "get", about).await;
    for field in ["changed", "changed_by", "rev"] {
        assert_eq!(after[field], before[field], "{field} tells of a draft");
    }
}

async fn watch(ground: &Ground, who: &Caller, input: Value) -> Box<dyn Events> {
    let watch = serde_json::from_value::<op::Watch>(input).unwrap();
    ground.tree.watch(who, watch).await.unwrap()
}

/// Everything heard until it is quiet.
async fn heard(events: &mut Box<dyn Events>) -> Vec<Event> {
    let mut out = Vec::new();
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(1500), events.next()).await
    {
        out.push(event);
    }
    out
}

/// Something left a folder before Sam could open that. Its name was never theirs
/// to know.
#[tokio::test(flavor = "multi_thread")]
async fn catching_up_does_not_name_what_was_gone_before_you_came() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.make("/", "closed", "folder").await;
    ground.text("/work", "letting Sam go.txt", "x").await;
    let away = json!({ "ref": "/work/letting Sam go.txt", "to": "/closed", "name": "x" });
    ground.ok(&ground.dana, "move", away).await;
    ground.share("/work", "sam", "read").await;

    let mut events = watch(&ground, &sam, json!({ "after": 0 })).await;
    let heard = heard(&mut events).await;
    let told = heard
        .iter()
        .find(|event| format!("{event:?}").contains("letting Sam go"));
    assert_eq!(told, None);
}

/// Nora can open nothing here but their own folder. What happens elsewhere is not
/// for them to hear, and neither is that something happened.
#[tokio::test(flavor = "multi_thread")]
async fn what_happens_in_a_closed_folder_makes_no_sound() {
    let ground = Ground::new().await;
    let nora = ground.person("Nora").await;
    ground.make("/", "closed", "folder").await;
    ground.make("/closed", "inner", "folder").await;
    let mut events = watch(&ground, &nora, json!({})).await;
    let rename = json!({ "ref": "/closed/inner", "name": "other" });
    ground.ok(&ground.dana, "move", rename).await;
    let limit = json!({ "ref": "/closed/other", "on": true });
    ground.ok(&ground.dana, "limit", limit).await;
    assert_eq!(heard(&mut events).await, []);
}

/// A closed folder is listed by its name, "without its details". What is heard
/// about it is no more than that.
#[tokio::test(flavor = "multi_thread")]
async fn a_closed_folder_does_not_say_who_made_it() {
    let ground = Ground::new().await;
    let sam = ground.person("Sam").await;
    ground.make("/", "work", "folder").await;
    ground.share_only("/work", "sam", "read").await;
    let mut events = watch(&ground, &sam, json!({})).await;
    ground.make("/work", "pay", "folder").await;
    let listed = ground.ok(&sam, "list", json!({ "ref": "/work" })).await;
    assert_eq!(listed["items"][0]["changed_by"], json!(null));
    for event in heard(&mut events).await {
        let Event::Changed { it, .. } = event else {
            continue;
        };
        assert_eq!(it.who.user, None, "the list does not say who made it");
        assert_eq!(it.rev, None);
    }
}

/// "A name has no invisible characters." With one, a second `dana` looks exactly
/// like the first in every dialog.
#[tokio::test(flavor = "multi_thread")]
async fn no_name_has_something_invisible_in_it() {
    let ground = Ground::new().await;
    let mut allowed = Vec::new();
    for hidden in [
        '\u{200b}',
        '\u{200c}',
        '\u{200e}',
        '\u{200f}',
        '\u{2060}',
        '\u{feff}',
        '\u{ad}',
        '\u{61c}',
        '\u{180e}',
        '\u{3164}',
        '\u{e0061}',
    ] {
        let user = json!({ "name": "Dana", "handle": format!("dana{hidden}") });
        let file = json!({ "in": "/", "name": format!("plan{hidden}.txt"), "text": "x" });
        for (id, input) in [("add_avatar", user), ("create", file)] {
            if ground.run(&ground.dana, id, input).await.is_ok() {
                allowed.push(format!("{id} with U+{:04X}", u32::from(hidden)));
            }
        }
    }
    assert!(allowed.is_empty(), "{}", allowed.join("\n"));
}
