//! Tries to lose data. Written by somebody who did not write the store, from
//! the promise and not from the code: a confirmed change is never lost and
//! never half there.

use super::dump::recount;
use super::faults::QUICK;
use super::kill::{finish, start_with};
use super::kinds::*;
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Change, Query, Value, Wake, json};
use std::io::Read;
use std::path::Path;

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    store
        .create(create("page", Some("top"), page(), by(3, "")))
        .unwrap();
    store
}

/// Writes the contents of the page. Returns the name of the blob.
fn write(store: &Store, bytes: &str) -> String {
    let held = store.put_blob("text", &mut bytes.as_bytes()).unwrap();
    let id = held.blob().id.clone();
    let base = Base::Whole(store.entry("page").unwrap().rev);
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save("page", page(), by(5, ""), base, changes);
    save.blobs = vec![held];
    assert!(store.save(save).unwrap().shown);
    id
}

/// Puts a thing with a file in the list. Returns the name of the blob.
fn attach(store: &Store, id: &str, bytes: &str) -> String {
    let held = store.put_blob("files", &mut bytes.as_bytes()).unwrap();
    let blob = held.blob().id.clone();
    let base = Base::Whole(store.entry("list").unwrap().inside.unwrap());
    let changes = vec![Change::Put(thing(id, json!({ "cover": blob })))];
    let mut save = save("list", things(), by(5, ""), base, changes);
    save.blobs = vec![held];
    assert!(store.save(save).unwrap().shown);
    blob
}

fn read(store: &Store, blob: &str) -> crate::Result<String> {
    let mut text = String::new();
    store.read_blob(blob)?.read_to_string(&mut text).unwrap();
    Ok(text)
}

/// A backup of the central database alone, as somebody would put it back after
/// it was damaged.
fn back_up(folder: &Path) -> Vec<u8> {
    std::fs::read(folder.join("org.db")).unwrap()
}

fn put_back(folder: &Path, org: &[u8]) {
    for ending in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(folder.join(format!("org.db{ending}")));
    }
    std::fs::write(folder.join("org.db"), org).unwrap();
}

/// Every node is known, and the file of one is newer than the central database.
/// What it mentions must not be cleaned up.
#[test]
fn an_older_central_database_does_not_lose_what_newer_node_files_mention() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "a", "before the backup");
    drop(store);
    let org = back_up(folder.path());

    let store = Store::open(folder.path()).unwrap();
    let blob = attach(&store, "b", "after the backup");
    drop(store);
    put_back(folder.path(), &org);

    let store = Store::open(folder.path()).unwrap();
    let _ = store.clean_up();
    let there = store.record("list", "thing", "b").unwrap().it.unwrap();
    assert_eq!(there.text("cover"), blob, "the record is still there");
    assert_eq!(read(&store, &blob).unwrap(), "after the backup");
}

/// The central database is gone. The store must not start over as if there had
/// never been anything, and then clean up everything that was.
#[test]
fn a_missing_central_database_does_not_cost_every_file() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(folder.path()).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("page", Some("top"), page(), by(3, "")))
        .unwrap();
    let blob = write(&store, "the only copy");
    drop(store);
    let org = back_up(folder.path());
    std::fs::remove_file(folder.path().join("org.db")).unwrap();

    // Somebody starts the program, and it does its daily cleaning.
    if let Ok(store) = Store::open(folder.path()) {
        let _ = store.clean_up();
    }
    // Then they find the backup.
    put_back(folder.path(), &org);
    let store = Store::open(folder.path()).unwrap();
    assert_eq!(read(&store, &blob).unwrap(), "the only copy");
}

/// The file of one node was put back from a backup. Whoever reads it and then
/// changes it, based on what they read, must get through.
#[test]
fn a_node_file_from_a_backup_can_be_changed_again() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "a", "one");
    drop(store);
    let file = folder.path().join("nodes/list.db");
    let old = std::fs::read(&file).unwrap();
    let store = Store::open(folder.path()).unwrap();
    attach(&store, "b", "two");
    attach(&store, "c", "three");
    drop(store);
    std::fs::write(&file, old).unwrap();

    let store = Store::open(folder.path()).unwrap();
    let mut answers = Vec::new();
    for n in 0..3 {
        // What the tree does: look, work something out, save.
        let seen = store.records("list", &Query::of("thing", 9)).unwrap();
        let changes = vec![Change::Put(thing("d", json!({ "rank": n })))];
        let base = Base::Whole(seen.rev);
        let saved = store.save(save("list", things(), by(9, ""), base, changes));
        if saved.is_ok() {
            return;
        }
        answers.push(saved);
    }
    panic!("nobody can change it any more: {answers:#?}");
}

/// An operation starts at 140, and is saved at 155. In between, at 150, a runner
/// starts. What the operation asks for is not known to the runner.
#[test]
fn a_wake_that_is_asked_for_while_the_runner_works_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for (node, kind) in [("list", things()), ("page", page())] {
        let ask = |now: i64, at: i64| {
            let mut save = save(node, kind.clone(), by(now, ""), Base::Touched(99), vec![]);
            save.outcome.wakes = vec![Wake {
                runner: "send".into(),
                at,
                mine: false,
            }];
            store.save(save).unwrap();
        };
        ask(100, 150);
        let running = store.due(150, 9).unwrap().pop().unwrap();
        ask(140, 300);
        let mut done = save(node, kind.clone(), by(160, ""), Base::Touched(99), vec![]);
        done.runner = Some("send".into());
        done.woken = Some(("send".into(), running.number));
        store.save(done).unwrap();
        assert_eq!(store.next_wake().unwrap(), Some(300), "in {node}");
        let left = store.due(300, 9).unwrap().pop().unwrap();
        let mut done = save(node, kind, by(301, ""), Base::Touched(99), vec![]);
        done.runner = Some("send".into());
        done.woken = Some(("send".into(), left.number));
        store.save(done).unwrap();
    }
}

/// Whatever is accepted into a node file has to be something the central
/// database can hear. Otherwise the node is stuck for good.
#[test]
fn no_record_can_stop_a_node_from_being_heard() {
    for id in ["", "/", "..", "a#b", "%", "\u{0}", " ", "ü", "a/b"] {
        let folder = tempfile::tempdir().unwrap();
        let store = prepared(folder.path());
        let changes = vec![Change::Put(thing(id, json!({ "about": ["node:top"] })))];
        let first = store.save(save("list", things(), by(5, ""), Base::Whole(0), changes));
        let Ok(first) = first else {
            continue; // Refused as a whole is fine.
        };
        let changes = vec![Change::Put(thing("next", json!({ "rank": 1 })))];
        let next = store
            .save(save("list", things(), by(6, ""), Base::Whole(1), changes))
            .unwrap();
        assert!(first.shown && next.shown, "after a record called {id:?}");
        store.tidy().unwrap();
        store.clean_up().unwrap();
        drop(store);
        assert_eq!(recount(folder.path()), Vec::<String>::new());
    }
}

/// A backup of the central database is taken at the very moment a node is being
/// made. Later it is put back. The node's file is the only copy of what is in
/// it, and nothing in that backup says otherwise.
#[test]
fn a_backup_from_the_moment_a_node_was_made_does_not_remove_its_file() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    drop(store);
    // What `begin` leaves before the node is there.
    let central = rusqlite::Connection::open(folder.path().join("org.db")).unwrap();
    central
        .execute("INSERT INTO marks (node) VALUES ('diary')", [])
        .unwrap();
    drop(central);
    let org = back_up(folder.path());

    let store = Store::open(folder.path()).unwrap();
    store
        .create(create("diary", Some("top"), things(), by(6, "")))
        .unwrap();
    for n in 0..5 {
        let changes = vec![Change::Put(thing("a", json!({ "rank": n })))];
        store
            .save(save("diary", things(), by(7, ""), Base::Whole(n), changes))
            .unwrap();
    }
    drop(store);
    put_back(folder.path(), &org);
    drop(Store::open(folder.path()));
    assert!(
        folder.path().join("nodes/diary.db").exists(),
        "a year of a diary was removed"
    );
}

/// One month of the logs is damaged. Everything that happens in other months
/// still has to be shown.
#[test]
fn one_damaged_month_does_not_hide_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let say = |store: &Store, at: i64| {
        let mut save = save("list", things(), by(at, ""), Base::Touched(99), vec![]);
        let values = fields(json!({ "what": "x", "title": "y" }));
        save.outcome.activity = vec![nbk_driver::Activity::new("said", values)];
        store.save(save).unwrap();
    };
    let month = 32 * 24 * 3_600_000;
    say(&store, month);
    store.tidy().unwrap();
    drop(store);
    std::fs::write(folder.path().join("logs/1970-02.db"), "x".repeat(4096)).unwrap();
    let store = Store::open(folder.path()).unwrap();
    say(&store, month);
    say(&store, 2 * month);
    let ask = Ask {
        limit: 9,
        since: Some(2 * month),
        ..Ask::default()
    };
    let shown: Result<Vec<Logged>, Error> = store.activity(&ask);
    let _ = store.tidy();
    let month_after = folder.path().join("logs/1970-03.db");
    assert!(
        shown.is_ok() || month_after.exists(),
        "nothing after that month is ever logged: {shown:?}"
    );
}

/// The same deletion is sent twice at the same moment, and the ID is used again
/// in between.
#[test]
fn a_repeated_deletion_never_touches_the_next_node() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for round in 0..60 {
        let make = || {
            let mut new = create("again", Some("top"), things(), by(6, ""));
            new.outcome = outcome(vec![Change::Put(thing("a", json!({ "rank": round })))]);
            store.create(new)
        };
        let _ = make();
        let gone = Delete {
            node: "again".into(),
            by: by(7, &format!("gone {round}")),
            base: 1,
            said: vec![],
        };
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| drop(store.delete(gone.clone())));
            }
            for _ in 0..4 {
                scope.spawn(|| drop(make()));
            }
        });
        if store.entry("again").is_ok() {
            let there = store.record("again", "thing", "a");
            let there = there.map(|seen| seen.it.map(|r| r.fields));
            assert_eq!(
                there,
                Ok(Some(fields(json!({ "rank": round })))),
                "round {round}"
            );
        }
        let _: Value = Value::Null;
    }
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// In the child: far more at once than there are files to open. Most of it may
/// fail. What was confirmed is written down.
pub fn no_files_left(folder: &Path) {
    let store = &Store::open(&folder.join("store")).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    let blob = store.put_blob("text", &mut &b"downloaded"[..]).unwrap();
    let nodes: Vec<_> = (0..60).map(|n| format!("n{n}")).collect();
    for node in &nodes {
        store
            .create(create(node, Some("top"), things(), by(2, "")))
            .unwrap();
    }
    let done = &super::kill::Journal::open(&folder.join("journal"));
    let nodes = &nodes;
    std::thread::scope(|scope| {
        // Downloads that nobody finishes, until no more can be opened.
        let mut open = Vec::new();
        while let Ok(reader) = store.read_blob(&blob.blob().id) {
            open.push(reader);
        }
        assert!(open.len() > 50, "{}", open.len());
        for who in 0..1000 {
            scope.spawn(move || {
                let id = format!("t{who}");
                let held = store.put_blob("files", &mut id.as_bytes());
                let Ok(held) = held else { return };
                let node = &nodes[who % nodes.len()];
                let cover = held.blob().id.clone();
                let changes = vec![Change::Put(thing(&id, json!({ "cover": cover })))];
                let mut save = save(node, things(), by(5, &id), Base::Touched(9999), changes);
                save.blobs = vec![held];
                if store.save(save).is_ok() {
                    done.confirmed(&json!([node, id]));
                }
            });
            if who % 20 == 0 {
                open.pop();
            }
        }
    });
    // Everything works again.
    let changes = vec![Change::Put(thing("last", json!({ "rank": 1 })))];
    let last = save("n1", things(), by(9, "last"), Base::Touched(9999), changes);
    assert!(store.save(last).unwrap().shown);
    store.tidy().unwrap();
    store.clean_up().unwrap();
}

#[cfg(unix)]
#[test]
fn a_thousand_calls_without_a_file_to_open_lose_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let mut shell = std::process::Command::new("sh");
    shell
        .args(["-c", "ulimit -n 256 && exec \"$0\" \"$@\""])
        .arg(std::env::current_exe().unwrap());
    finish(start_with(
        shell,
        "store: no files left",
        folder.path(),
        &[QUICK],
    ));
    let at = folder.path().join("store");
    let store = Store::open(&at).unwrap();
    assert_eq!(recount(&at), Vec::<String>::new());
    let done = super::kill::journal(&folder.path().join("journal"));
    assert!(!done.is_empty(), "nothing worked at all");
    println!("{} of 1000 were confirmed", done.len());
    for (change, _) in done {
        let (node, id) = (change[0].as_str().unwrap(), change[1].as_str().unwrap());
        let there = store.record(node, "thing", id).unwrap().it.unwrap();
        assert_eq!(read(&store, there.text("cover")).unwrap(), id);
    }
}

/// Whoever runs what is due uses the number of the wake to recognize the save,
/// as [`Due::number`] says. After an older central database was put back it gives
/// the same numbers out again, and the node's file still knows the first ones.
#[test]
#[ignore = "waits for a fix in the store"]
fn a_number_of_a_wake_is_never_used_twice() {
    let folder = tempfile::tempdir().unwrap();
    drop(prepared(folder.path()));
    let org = back_up(folder.path());
    let round = |rank: i64| {
        let store = Store::open(folder.path()).unwrap();
        let mut ask = save("list", things(), by(1, ""), Base::Touched(99), vec![]);
        ask.outcome.wakes = vec![Wake {
            runner: "send".into(),
            at: 5,
            mine: false,
        }];
        store.save(ask).unwrap();
        let due = store.due(9, 9).unwrap().pop().unwrap();
        let changes = vec![Change::Put(thing("sent", json!({ "rank": rank })))];
        let request = format!("wake-{}", due.number);
        let mut run = save(
            "list",
            things(),
            by(9, &request),
            Base::Touched(99),
            changes,
        );
        run.runner = Some("send".into());
        run.woken = Some(("send".into(), due.number));
        store.save(run).unwrap();
        let sent = store.record("list", "thing", "sent").unwrap().it.unwrap();
        (sent.number("rank"), store.due(9, 9).unwrap())
    };
    assert_eq!(round(1), (Some(1), vec![]));
    put_back(folder.path(), &org);
    assert_eq!(
        round(2),
        (Some(2), vec![]),
        "what the runner did is not saved, and it is due for ever"
    );
}
