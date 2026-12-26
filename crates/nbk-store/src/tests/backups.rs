//! An older copy of some file was put back while the rest stayed, or a file is
//! damaged. Nothing may be lost that is still there.

use super::dump::recount;
use super::kill::side_by_side;
use super::kinds::*;
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Activity, Change, Query, Value, json};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    for (id, parent, kind) in [
        ("top", None, page()),
        ("list", Some("top"), things()),
        ("page", Some("top"), page()),
    ] {
        store.create(create(id, parent, kind, by(1, ""))).unwrap();
    }
    store
}

/// Puts a thing with a file in the list. Returns the name of the blob.
fn attach(store: &Store, id: &str) -> String {
    let held = store.put_blob("files", &mut id.as_bytes()).unwrap();
    let blob = held.blob().id.clone();
    let change = Change::Put(thing(id, json!({ "cover": blob })));
    let mut save = save("list", things(), by(5, ""), Base::Touched(99), vec![change]);
    save.blobs = vec![held];
    assert!(store.save(save).unwrap().shown);
    blob
}

fn write(store: &Store, bytes: &str) -> String {
    let held = store.put_blob("text", &mut bytes.as_bytes()).unwrap();
    let id = held.blob().id.clone();
    let base = Base::Whole(store.entry("page").unwrap().rev);
    let change = Change::Contents(held.blob().clone());
    let mut save = save("page", page(), by(5, ""), base, vec![change]);
    save.blobs = vec![held];
    store.save(save).unwrap();
    id
}

fn read(store: &Store, blob: &str) -> String {
    let mut text = String::new();
    let mut from = store.read_blob(blob).unwrap();
    from.read_to_string(&mut text).unwrap();
    text
}

fn sql(file: &Path, sql: &str) {
    let conn = rusqlite::Connection::open(file).unwrap();
    conn.execute_batch(sql).unwrap();
}

/// Closes the store first, so that all of it is in the file.
fn back_up(store: Store, folder: &Path) -> Vec<u8> {
    drop(store);
    std::fs::read(folder.join("org.db")).unwrap()
}

#[test]
fn a_newer_node_file_is_taken_over_whole() {
    // With and without the last notes still waiting in the file, and with the
    // file written by a store that did not know how far it was.
    for waiting in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let store = prepared(folder.path());
        attach(&store, "a");
        let org = back_up(store, folder.path());
        let store = Store::open(folder.path()).unwrap();
        let blobs = ["b", "c", "d"].map(|id| (id, attach(&store, id)));
        let (usage, inside) = (store.usage("list").unwrap(), store.entry("list").unwrap());
        let total = store.total("top").unwrap();
        drop(store);
        if !waiting {
            sql(&folder.path().join("nodes/list.db"), "DELETE FROM outbox");
        }
        std::fs::write(folder.path().join("org.db"), &org).unwrap();
        std::fs::remove_file(folder.path().join("reached")).unwrap();

        let store = Store::open(folder.path()).unwrap();
        assert!(!store.is_older().unwrap(), "nothing says so any more");
        assert_eq!(store.clean_up().unwrap().blobs, 0);
        for (id, blob) in &blobs {
            assert_eq!(read(&store, blob), *id);
        }
        assert_eq!(store.usage("list").unwrap(), usage);
        assert_eq!(store.total("top").unwrap(), total);
        assert_eq!(store.entry("list").unwrap().inside, inside.inside);
        let last = store.changes_of("list", None, 1).unwrap().remove(0);
        assert_eq!(Some(last.after), inside.inside);
        // And it goes on from there.
        let seen = store.records("list", &Query::of("thing", 9)).unwrap();
        assert_eq!(seen.it.len(), 4);
        let change = Change::Put(thing("e", json!({ "rank": 1 })));
        let base = Base::Whole(seen.rev);
        let more = save("list", things(), by(9, ""), base, vec![change]);
        assert!(store.save(more).unwrap().shown);
    }
}

#[test]
fn contents_from_after_a_backup_wait_until_somebody_says_they_may_go() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    write(&store, "before");
    let org = back_up(store, folder.path());
    let store = Store::open(folder.path()).unwrap();
    let after = write(&store, "after");
    let last = store.changes(0, 99).unwrap().pop().unwrap().number;
    drop(store);

    // The same backup twice. The second time is noticed as well.
    for _ in 0..2 {
        std::fs::write(folder.path().join("org.db"), &org).unwrap();
        for _ in 0..2 {
            let store = Store::open(folder.path()).unwrap();
            assert!(store.is_older().unwrap());
            let refused = store.clean_up().unwrap_err();
            assert!(refused.to_string().contains("backup"), "{refused}");
            // Whoever has seen more can tell.
            assert!(store.change(last).unwrap().is_none());
            assert!(store.last_change().unwrap() < last);
            assert_eq!(read(&store, &after), "after");
        }
        let store = Store::open(folder.path()).unwrap();
        let again = Create {
            name: "Another".into(),
            ..create("another", Some("top"), page(), by(9, ""))
        };
        let made = store.create(again).unwrap().change.unwrap();
        assert!(made > last, "whoever syncs has seen {last}, this is {made}");
    }
    let store = Store::open(folder.path()).unwrap();
    store.accept_older().unwrap();
    assert!(!store.is_older().unwrap());
    assert_eq!(store.clean_up().unwrap().blobs, 1);
    assert!(store.read_blob(&after).is_err());
    drop(store);
    assert!(!Store::open(folder.path()).unwrap().is_older().unwrap());
}

#[test]
fn an_empty_file_is_not_taken_for_a_new_one() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "a");
    let org = back_up(store, folder.path());
    let nothing = |file: &str| {
        let e = Store::open(folder.path()).map(drop).unwrap_err();
        let missing = matches!(&e, Error::Missing { .. });
        assert!(missing && e.to_string().contains(file), "{e}");
    };
    let path = folder.path().join("org.db");
    std::fs::write(&path, "").unwrap();
    nothing("org.db");
    std::fs::remove_file(&path).unwrap();
    nothing("org.db");
    std::fs::write(&path, org).unwrap();

    let list = folder.path().join("nodes/list.db");
    let whole = std::fs::read(&list).unwrap();
    std::fs::write(&list, "").unwrap();
    let store = Store::open(folder.path()).unwrap();
    let missing = |e: &Error| matches!(e, Error::Missing { .. });
    let seen = store.records("list", &Query::of("thing", 9));
    assert!(missing(seen.as_ref().unwrap_err()), "{seen:?}");
    let change = Change::Put(thing("b", json!({ "rank": 1 })));
    let saved = store.save(save(
        "list",
        things(),
        by(9, ""),
        Base::Touched(9),
        vec![change],
    ));
    assert!(missing(saved.as_ref().unwrap_err()), "{saved:?}");
    assert!(missing(&store.clean_up().unwrap_err()));
    drop(store);
    std::fs::write(&list, whole).unwrap();
    let store = Store::open(folder.path()).unwrap();
    store.clean_up().unwrap();
    drop(store);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn a_damaged_node_can_still_be_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "a");
    drop(store);
    let list = folder.path().join("nodes/list.db");
    std::fs::write(&list, "x".repeat(4096)).unwrap();
    let store = Store::open(folder.path()).unwrap();
    let gone = Delete {
        node: "list".into(),
        by: by(9, "gone"),
        base: store.entry("list").unwrap().rev,
        said: vec![],
    };
    store.delete(gone).unwrap();
    assert!(!list.exists());
    assert_eq!(store.clean_up().unwrap().blobs, 1);
    drop(store);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn what_is_too_deep_to_be_read_again_is_refused() {
    let deep = |levels| (0..levels).fold(Value::Null, |inside, _| json!([inside]));
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let put = |levels| {
        let change = Change::Put(thing("a", json!({ "tags": deep(levels) })));
        store.save(save(
            "list",
            things(),
            by(5, ""),
            Base::Touched(99),
            vec![change],
        ))
    };
    let say = |levels| {
        let mut save = save("list", things(), by(5, ""), Base::Touched(99), vec![]);
        let values = fields(json!({ "what": deep(levels), "title": "y" }));
        save.outcome.activity = vec![Activity::new("said", values)];
        store.save(save)
    };
    for levels in [80, 90, 95, 99, 100, 120, 126, 127, 128, 200, 400] {
        for saved in [put(levels), say(levels)] {
            match saved {
                Ok(saved) => assert!(saved.shown && levels < 100, "{levels}"),
                Err(e) => assert!(e.is_refusal() && levels > 90, "{levels}: {e}"),
            }
        }
        store.record("list", "thing", "a").unwrap();
        store.history("list", "thing", "a").unwrap();
        store
            .activity(&Ask {
                limit: 99,
                ..Ask::default()
            })
            .unwrap();
    }
    drop(store);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// Stores from before marks said why they are there.
#[test]
fn an_old_mark_only_removes_what_was_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for id in ["gone", "kept"] {
        store
            .create(create(id, Some("top"), things(), by(2, "")))
            .unwrap();
        for n in 0..3 {
            let change = Change::Put(thing("a", json!({ "rank": n })));
            let save = save(id, things(), by(3, ""), Base::Whole(n), vec![change]);
            store.save(save).unwrap();
        }
    }
    let file = |id: &str| folder.path().join(format!("nodes/{id}.db"));
    drop(store);
    let copy = std::fs::read(file("gone")).unwrap();
    let store = Store::open(folder.path()).unwrap();
    let base = store.entry("gone").unwrap().rev;
    let gone = Delete {
        node: "gone".into(),
        by: by(9, ""),
        base,
        said: vec![],
    };
    store.delete(gone).unwrap();
    drop(store);
    std::fs::write(file("gone"), copy).unwrap();
    sql(
        &folder.path().join("org.db"),
        "DELETE FROM nodes WHERE id = 'kept';
         DROP INDEX changes_of_place; DROP INDEX wakes_by_runner; DROP INDEX nodes_by_parent;
         ALTER TABLE wakes DROP COLUMN through;
         CREATE INDEX wakes_by_runner ON wakes (node, runner, user, number);
         DROP TABLE about; ALTER TABLE wakes DROP COLUMN handed;
         ALTER TABLE marks DROP COLUMN gone; ALTER TABLE nodes DROP COLUMN total_trash;
         ALTER TABLE changes DROP COLUMN needs;
         ALTER TABLE contents DROP COLUMN away;
         DROP TABLE pictured; ALTER TABLE nodes DROP COLUMN look;
         DROP INDEX nodes_by_name; CREATE INDEX nodes_by_name ON nodes (parent, name_key);
         PRAGMA user_version = 7;
         INSERT OR IGNORE INTO marks VALUES ('gone'), ('kept');",
    );
    let store = Store::open(folder.path()).unwrap();
    assert!(!file("gone").exists());
    assert!(file("kept").exists());
    let refused = store.clean_up().unwrap_err();
    assert!(refused.to_string().contains("node kept"), "{refused}");
}

#[test]
fn lines_of_a_damaged_month_wait_and_the_others_are_shown() {
    let month = 32 * 24 * 3_600_000;
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let say = |store: &Store, at: i64| {
        let mut save = save("list", things(), by(at, ""), Base::Touched(99), vec![]);
        let values = fields(json!({ "what": "x", "title": "y" }));
        save.outcome.activity = vec![Activity::new("said", values)];
        store.save(save).unwrap();
        store.opened(Opened {
            node: "list".into(),
            item: None,
            by: by(at, ""),
        });
    };
    let ask = |before: Option<i64>| Ask {
        limit: 9,
        before: before.map(|at| (at, 0)),
        ..Ask::default()
    };
    say(&store, 1);
    say(&store, month);
    store.tidy().unwrap();
    drop(store);
    let february = folder.path().join("logs/1970-02.db");
    let whole = std::fs::read(&february).unwrap();
    std::fs::write(&february, "x".repeat(4096)).unwrap();

    let store = Store::open(folder.path()).unwrap();
    for at in [month + 1, 2 * month, 3] {
        say(&store, at);
    }
    // March, then the error, and what is before that month can be reached.
    let damaged = |e: Error| assert!(e.to_string().contains("1970-02"), "{e}");
    damaged(store.tidy().unwrap_err());
    assert_eq!(store.activity(&ask(None)).unwrap().len(), 1);
    assert_eq!(store.openings(&ask(None)).unwrap().len(), 1);
    damaged(store.activity(&ask(Some(2 * month))).unwrap_err());
    damaged(store.openings(&ask(Some(2 * month))).unwrap_err());
    assert_eq!(store.activity(&ask(Some(1000))).unwrap().len(), 2);
    assert_eq!(store.openings(&ask(Some(1000))).unwrap().len(), 1);

    drop(store);
    std::fs::write(&february, whole).unwrap();
    let store = Store::open(folder.path()).unwrap();
    store.tidy().unwrap();
    assert_eq!(store.activity(&ask(None)).unwrap().len(), 5);
    drop(store);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// The last number that was given to a change.
fn last_number(folder: &Path) -> i64 {
    let conn = rusqlite::Connection::open(folder.join("org.db")).unwrap();
    let sql = "SELECT seq FROM sqlite_sequence WHERE name = 'changes'";
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Blobs that a file mentions, now or in its history.
fn mentioned(folder: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut add = |file: &Path, sql: &str| {
        let conn = rusqlite::Connection::open(file).unwrap();
        let mut find = conn.prepare(sql).unwrap();
        let found = find.query_map([], |r| r.get::<_, String>(0)).unwrap();
        out.extend(found.map(Result::unwrap));
    };
    let central =
        "SELECT lower(hex(blob)) FROM contents UNION SELECT lower(hex(blob)) FROM attached";
    add(&folder.join("org.db"), central);
    for file in std::fs::read_dir(folder.join("nodes")).unwrap() {
        add(&file.unwrap().path(), "SELECT lower(hex(blob)) FROM blobs");
    }
    out
}

/// Changes things at random, and now and then puts an older copy of one file
/// back. Whatever a file on the disk mentions has to be there after cleaning
/// up, both sides have to agree, and everything can be changed again.
#[test]
fn putting_back_any_copy_at_any_time_loses_nothing_that_is_there() {
    let lists = ["one", "two", "three"];
    let (put_back, cleaned_up) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let run = |seed: u64| {
        let mut state = seed;
        let mut any = |below: usize| {
            state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
            ((state >> 33) as usize) % below
        };
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let store = prepared(path);
        for id in &lists[..2] {
            store
                .create(create(id, Some("top"), things(), by(1, "")))
                .unwrap();
        }
        drop(store);
        let mut copies: Vec<(std::path::PathBuf, Vec<u8>)> = Vec::new();
        // What nothing on the disk mentioned when it was cleaned up may be gone.
        let (mut ever, mut may_be_gone) = (BTreeSet::new(), BTreeSet::new());
        for round in 0..40 {
            let context = format!("seed {seed}, round {round}");
            let mut older = false;
            let store = Store::open(path).unwrap();
            if round == 9 {
                // Copies from before this know nothing of its file.
                store
                    .create(create("three", Some("top"), things(), by(1, "")))
                    .unwrap();
            }
            for step in 0..any(4) {
                let text = format!("{context}, step {step}");
                if any(4) == 0 {
                    ever.insert(write(&store, &text));
                    continue;
                }
                let list = lists[any(3)];
                let seen = match store.records(list, &Query::of("thing", 99)) {
                    Err(Error::NotFound { .. }) => continue,
                    seen => seen.unwrap(),
                };
                let held = store.put_blob("files", &mut text.as_bytes()).unwrap();
                let blob = held.blob().id.clone();
                ever.insert(blob.clone());
                let id = format!("t{}", any(5));
                let change = Change::Put(thing(&id, json!({ "cover": blob })));
                let base = Base::Whole(seen.rev);
                let mut save = save(list, things(), by(round, &text), base, vec![change]);
                save.blobs = vec![held];
                assert!(store.save(save).unwrap().shown, "{text}");
            }
            drop(store);
            if any(3) == 0 {
                let list = path.join(format!("nodes/{}.db", lists[any(3)]));
                let file = [path.join("org.db"), list][any(2)].clone();
                if let Ok(copy) = std::fs::read(&file) {
                    copies.push((file, copy));
                }
            }
            if any(3) == 0 && !copies.is_empty() {
                let (file, copy) = &copies[any(copies.len())];
                let last = last_number(path);
                std::fs::write(file, copy).unwrap();
                put_back.fetch_add(1, Ordering::Relaxed);
                older = last_number(path) < last;
                if any(2) == 0 {
                    let _ = std::fs::remove_file(path.join("reached"));
                    older = false; // Nothing says so.
                }
            }

            let before = mentioned(path);
            let store = Store::open(path).unwrap();
            let cleaned = store.clean_up();
            assert!(!older || cleaned.is_err(), "{context}: nobody noticed");
            for blob in &before {
                let there = store.read_blob(blob).is_ok();
                assert!(there || may_be_gone.contains(blob), "{context}: {blob}");
            }
            if cleaned.is_ok() {
                for list in lists {
                    let (Ok(entry), Ok(seen)) = (
                        store.entry(list),
                        store.records(list, &Query::of("thing", 99)),
                    ) else {
                        continue;
                    };
                    assert_eq!(entry.inside, Some(seen.rev), "{context}: {list}");
                }
            }
            drop(store);
            if cleaned.is_ok() {
                cleaned_up.fetch_add(1, Ordering::Relaxed);
                may_be_gone.extend(ever.difference(&before).cloned());
            }
        }
    };
    // The last two found that an old note was left waiting.
    side_by_side(&[1, 2, 3, 4, 15, 25], |seed| run(*seed));
    // Or it would show nothing.
    let (put_back, cleaned_up) = (put_back.into_inner(), cleaned_up.into_inner());
    assert!(put_back > 20 && cleaned_up > 40, "{put_back}, {cleaned_up}");
}
