//! Every operation, tried by somebody with every level. An operation without a
//! row here fails the test.

use crate::stage::{Result, Stage};
use nbk_core::{Caller, Error, Level, OPERATIONS};
use nbk_driver::{Value, json};

/// The lowest level that may do it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lowest {
    /// Anybody who is signed in. What they get depends on what they may see.
    Anybody,
    Read,
    Write,
    Admin,
    /// Admin of the folder above, which none of the four are.
    Above,
    /// Whoever manages users.
    Manager,
    /// Admin of everything.
    Top,
}

/// The input for each operation on a list, `list`, that has a thing in it. The
/// numbers keep names apart.
fn rows(list: &str, thing: &str, n: usize) -> Vec<(&'static str, Lowest, Value)> {
    use Lowest::*;
    let at = json!({ "ref": list });
    let folder = "/shared/inner";
    vec![
        ("get", Read, at.clone()),
        ("describe", Read, at.clone()),
        ("list", Read, json!({ "ref": folder })),
        ("find", Anybody, json!({})),
        ("search", Anybody, json!({ "text": "x" })),
        ("suggest", Anybody, json!({ "text": "x" })),
        ("backlinks", Read, at.clone()),
        ("kinds", Anybody, json!({})),
        (
            "create",
            Write,
            json!({ "in": folder, "name": format!("new {n}"), "kind": "file" }),
        ),
        (
            "link",
            Write,
            json!({ "in": folder, "to": list, "name": format!("link {n}") }),
        ),
        (
            "move",
            Write,
            json!({ "ref": list, "name": format!("list {n}") }),
        ),
        ("trash", Write, at.clone()),
        ("list_trash", Anybody, json!({})),
        ("restore", Write, at.clone()),
        ("delete", Admin, at.clone()),
        ("get_settings", Read, at.clone()),
        (
            "set_settings",
            Admin,
            json!({ "ref": list, "own": { "n": n } }),
        ),
        ("set_quota", Above, json!({ "ref": folder, "bytes": 1000 })),
        (
            "allow_servers",
            Top,
            json!({ "servers": ["mail.home.arpa"] }),
        ),
        (
            "set_secret",
            Admin,
            json!({ "ref": list, "name": "password", "secret": "x" }),
        ),
        ("read", Read, json!({ "ref": "/shared/inner/page.txt" })),
        (
            "write",
            Write,
            json!({ "ref": "/shared/inner/page.txt", "text": format!("{n}") }),
        ),
        ("upload", Anybody, json!({})),
        (
            "upload_part",
            Anybody,
            json!({ "hash": "0".repeat(64), "bytes": 1 }),
        ),
        ("get_record", Read, json!({ "ref": thing })),
        (
            "query",
            Read,
            json!({ "ref": list, "query": { "kind": "thing" } }),
        ),
        ("record_changes", Read, json!({ "ref": list, "after": 0 })),
        (
            "tally",
            Read,
            json!({ "ref": list, "query": { "kind": "thing" } }),
        ),
        (
            "call",
            Write,
            json!({ "ref": list, "action": "add", "input": { "title": "a" } }),
        ),
        (
            "merge",
            Write,
            json!({ "ref": list, "base": 0, "changes": [
            { "put": { "kind": "thing", "id": format!("m{n}"), "fields": { "title": "m" } } }
        ] }),
        ),
        ("get_status", Read, at.clone()),
        ("get_access", Read, at.clone()),
        (
            "share",
            Admin,
            json!({ "ref": list, "user": "lee", "level": "read" }),
        ),
        ("unshare", Admin, json!({ "ref": list, "user": "lee" })),
        ("limit", Admin, json!({ "ref": list, "on": false })),
        ("ask_access", Anybody, at.clone()),
        (
            "refuse_access",
            Admin,
            json!({ "ref": list, "user": "lee" }),
        ),
        ("shared", Anybody, json!({})),
        ("me", Anybody, json!({})),
        ("users", Anybody, json!({})),
        (
            "add_user",
            Manager,
            json!({ "name": format!("Nobody {n}") }),
        ),
        ("set_user", Manager, json!({ "user": "lee", "name": "Lee" })),
        ("invite", Manager, json!({ "user": "newcomer" })),
        (
            "turn_user",
            Manager,
            json!({ "user": "newcomer", "on": true }),
        ),
        (
            "remove_user",
            Top,
            json!({ "user": "newcomer", "to": "lee" }),
        ),
        ("connections", Manager, json!({ "user": "lee" })),
        // Not even whoever runs everything connects an AI to somebody else.
        (
            "connect",
            Top,
            json!({ "user": "helper", "name": "x", "kind": "ai", "level": "read" }),
        ),
        (
            "add_ssh_key",
            Top,
            json!({
                "user": "helper", "kind": "ai", "level": "read",
                "public_key": "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIArpYcwiQykRbGP6U4W4mYTlxO7Ns1Glr6jhit85WZmJ",
            }),
        ),
        (
            "set_connection",
            Anybody,
            json!({ "id": "c0", "on": false }),
        ),
        ("history", Read, at.clone()),
        ("undo", Anybody, json!({ "changes": [] })),
        ("undo_since", Anybody, json!({ "since": 0 })),
        ("activity", Anybody, json!({})),
        ("opened", Admin, at.clone()),
        ("opened_by", Manager, json!({ "user": "lee" })),
        ("get_usage", Admin, at.clone()),
        ("changes", Anybody, json!({})),
        ("comments", Read, at.clone()),
        ("comment", Write, json!({ "ref": list, "text": "hello" })),
        (
            "set_comment",
            Write,
            json!({ "ref": list, "id": "1", "text": "hello" }),
        ),
        (
            "react",
            Write,
            json!({ "ref": list, "id": "1", "emoji": "👍", "on": true }),
        ),
        (
            "resolve",
            Write,
            json!({ "ref": list, "thread": "1", "on": true }),
        ),
        ("notices", Anybody, json!({})),
        ("see_notices", Anybody, json!({})),
        ("read_notice", Anybody, json!({ "id": "1" })),
        ("get_notice_settings", Anybody, json!({})),
        ("set_quiet", Anybody, json!({})),
        ("silence", Read, json!({ "ref": list, "tell": "nothing" })),
        ("here", Read, at.clone()),
        ("arrive", Read, json!({ "ref": list, "screen": "1" })),
        ("leave", Anybody, json!({ "ref": list, "screen": "1" })),
        ("signal", Write, json!({ "ref": list, "message": "typing" })),
        ("calls", Anybody, json!({})),
        // Starting one needs more. That has a test of its own.
        (
            "join_call",
            Read,
            json!({ "ref": list, "screen": "1", "id": "gone" }),
        ),
        ("leave_call", Anybody, json!({ "ref": list })),
        (
            "signal_call",
            Read,
            json!({ "ref": list, "screen": "1", "to": "2" }),
        ),
        ("watch", Anybody, json!({})),
    ]
}

/// Whether somebody was let through. Whatever happens after that is for other
/// tests, and some of it is not built yet.
fn let_through(answer: &Result<Value>) -> bool {
    !matches!(answer, Err(Error::NoAccess { .. }))
}

#[tokio::test(flavor = "multi_thread")]
async fn every_operation_asks_for_its_level() {
    let stage = Stage::new().await;
    stage.make("/", "shared", "folder").await;
    stage.make("/shared", "inner", "folder").await;
    stage.make("/shared/inner", "page.txt", "text").await;
    let list = stage.make("/shared/inner", "list", "list").await;
    let add = json!({ "ref": list, "action": "add", "input": { "title": "first" } });
    let first = stage.ok(&stage.dana, "call", add).await;
    let thing = format!("{list}#thing/{}", first["reply"].as_str().unwrap());
    stage.person("Lee").await;
    for name in ["Newcomer", "Helper"] {
        let new = json!({ "name": name, "avatar": name == "Helper" });
        stage.ok(&stage.dana, "add_user", new).await;
    }
    stage.make("/", "other", "folder").await;

    let mut people: Vec<(&str, Option<Level>, Caller)> = Vec::new();
    for (name, level) in [
        ("Nora", None),
        ("Rita", Some(Level::Read)),
        ("Wim", Some(Level::Write)),
        ("Ada", Some(Level::Admin)),
        ("Max", None),
    ] {
        let caller = stage.person(name).await;
        if let Some(level) = level {
            let level = serde_json::to_value(level).unwrap();
            let user = name.to_lowercase();
            stage
                .share("/shared/inner", &user, level.as_str().unwrap())
                .await;
        }
        people.push((name, level, caller));
    }
    // Max looks after the accounts and nothing else.
    stage.share("/users", "max", "admin").await;
    people.push(("Dana", Some(Level::Admin), stage.dana.clone()));

    let rows_for = |n| rows(&list, &thing, n);
    let covered: Vec<_> = rows_for(0).iter().map(|(id, ..)| *id).collect();
    let all: Vec<_> = OPERATIONS.iter().map(|op| op.id).collect();
    assert_eq!(
        covered, all,
        "every operation needs a row, in the order of the list"
    );

    let mut wrong = Vec::new();
    for (n, (name, level, caller)) in people.iter().enumerate() {
        for (id, from, input) in rows_for(n) {
            let expected = match from {
                Lowest::Anybody => true,
                Lowest::Read => *level >= Some(Level::Read),
                Lowest::Write => *level >= Some(Level::Write),
                Lowest::Admin => *level >= Some(Level::Admin),
                Lowest::Manager => matches!(*name, "Max" | "Dana"),
                Lowest::Above | Lowest::Top => *name == "Dana",
            };
            let answer = stage.run(caller, id, input).await;
            if let_through(&answer) != expected {
                wrong.push(format!("{name} {id}: expected {expected}, got {answer:?}"));
            }
            if matches!(&answer, Err(Error::Broken { .. })) {
                wrong.push(format!("{name} {id}: {answer:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Nobody gets an answer who is not signed in any more.
#[tokio::test(flavor = "multi_thread")]
async fn no_operation_works_for_somebody_who_was_turned_off() {
    let stage = Stage::new().await;
    let lee = stage.person("Lee").await;
    stage.share("/", "lee", "admin").await;
    let off = json!({ "user": "lee", "on": false });
    stage.ok(&stage.dana, "turn_user", off).await;
    for (id, _, input) in rows("/", "/", 0) {
        let answer = stage.run(&lee, id, input).await;
        assert_eq!(answer, Err(Error::SignedOut), "{id}");
    }
}
