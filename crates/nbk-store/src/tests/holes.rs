//! Each of these notices a flaw that none of the other tests did. They let one
//! step fail, or do something at one exact place, so nothing here depends on
//! which thread is faster.

use super::dump::recount;
use super::faults::{fails_from, fails_once, when, works_again};
use super::kinds::*;
use super::steps::an_old_store;
use crate::db::{Db, IfMissing, Layout, Step};
use crate::disk::Flush;
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Activity, Change, json};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, mpsc};

fn prepared(folder: &Path) -> Arc<Store> {
    let store = Store::open(folder).unwrap();
    for (id, parent, kind) in [
        ("top", None, page()),
        ("list", Some("top"), things()),
        ("page", Some("top"), page()),
    ] {
        store.create(create(id, parent, kind, by(1, ""))).unwrap();
    }
    Arc::new(store)
}

/// A save that puts a thing with a file in the list, and the name of the file.
fn attach(store: &Store, id: &str, bytes: &str, request: &str) -> (Save, String) {
    let held = store.put_blob("files", &mut bytes.as_bytes()).unwrap();
    let blob = held.blob().id.clone();
    let changes = vec![Change::Put(thing(id, json!({ "cover": blob })))];
    let base = Base::Touched(99);
    let mut save = save("list", things(), by(5, request), base, changes);
    save.blobs = vec![held];
    (save, blob)
}

fn is_there(store: &Store, blob: &str) -> bool {
    store.read_blob(blob).is_ok()
}

/// What would be left if the program was killed right now: a copy of every file,
/// to open while this store is still open itself.
fn as_if_killed(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let to = to.join(path.file_name().unwrap());
        if path.is_dir() {
            as_if_killed(&path, &to);
        } else {
            std::fs::copy(&path, &to).unwrap();
        }
    }
}

/// The disk fails at the last moment of a save. It may turn up after all if the
/// program dies, so what it mentions has to stay until then.
#[test]
fn a_file_of_a_change_in_doubt_stays() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let held = store.put_blob("text", &mut &b"in doubt"[..]).unwrap();
    let blob = held.blob().id.clone();
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut write = save("page", page(), by(5, ""), Base::Whole(1), changes);
    write.blobs = vec![held];
    let (attach, other) = attach(&store, "a", "also in doubt", "");
    for save in [write, attach] {
        fails_from("flush a write", 1);
        let failed = store.save(save);
        works_again();
        assert!(matches!(failed, Err(Error::Full { .. })), "{failed:?}");
    }
    store.clean_up().unwrap();
    assert!(is_there(&store, &blob) && is_there(&store, &other));
}

/// While somebody cleans up, a change gets into its node file and the central
/// database cannot be told. Nothing there says yet that its file is in use.
#[test]
fn a_file_of_a_note_that_waits_stays() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let (attach, blob) = attach(&store, "a", "a file", "");
    let other = store.clone();
    when("everybody was heard", 1, move || {
        fails_from("begin a write", 2);
        let saved = other.save(attach).unwrap();
        works_again();
        assert!(!saved.shown);
    });
    store.clean_up().unwrap();
    assert!(
        is_there(&store, &blob),
        "it was saved, and its file is gone"
    );
    store.tidy().unwrap();
    store.clean_up().unwrap();
    assert!(is_there(&store, &blob));
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// The same bytes are stored again and saved, just after cleaning up has found
/// that nothing mentions them.
#[test]
fn a_file_that_is_mentioned_at_the_last_moment_stays() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    drop(store.put_blob("files", &mut &b"a file"[..]).unwrap());
    let (other, seen) = (store.clone(), Rc::new(Cell::new(None)));
    let blob = seen.clone();
    when("a blob is mentioned nowhere", 1, move || {
        let (attach, its) = attach(&other, "a", "a file", "");
        assert!(other.save(attach).unwrap().shown);
        blob.set(Some(its));
    });
    store.clean_up().unwrap();
    let blob = seen.take().unwrap();
    assert!(
        is_there(&store, &blob),
        "it was saved, and its file is gone"
    );
}

/// A note could not be passed on by the time the store is closed. Whoever opens
/// it next has to hear of it, and if that does not work either, whoever is next.
#[test]
fn a_note_that_waits_is_heard_after_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let (attach, blob) = attach(&store, "a", "a file", "");
    fails_from("begin a write", 2);
    assert!(!store.save(attach).unwrap().shown);
    works_again();
    drop(Arc::into_inner(store).unwrap());

    // Passing it on fails once, and everything else works.
    fails_once("begin a write", 1);
    drop(Store::open(folder.path()).unwrap());
    works_again();
    // Now it fails for as long as the store is open.
    fails_from("begin a write", 1);
    let store = Store::open(folder.path()).unwrap();
    assert!(store.clean_up().is_err(), "not everybody was heard");
    works_again();
    drop(store);

    let store = Store::open(folder.path()).unwrap();
    assert_eq!(store.entry("list").unwrap().inside, Some(1));
    store.clean_up().unwrap();
    assert!(is_there(&store, &blob));
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// A file cannot be marked, so the change is refused. The next change is the
/// first one after all, and has to mark it.
#[test]
fn a_mark_that_was_not_saved_is_made_again() {
    let folder = tempfile::tempdir().unwrap();
    drop(Arc::into_inner(prepared(folder.path())).unwrap());
    let store = Store::open(folder.path()).unwrap();
    fails_once("begin a write", 1);
    let (failed, _) = attach(&store, "a", "a file", "");
    assert!(matches!(store.save(failed), Err(Error::Full { .. })));
    works_again();

    let killed = tempfile::tempdir().unwrap();
    let (from, to) = (folder.path().to_owned(), killed.path().join("store"));
    let copy = to.clone();
    when("a change is in its node file", 1, move || {
        as_if_killed(&from, &copy);
    });
    let (saved, _) = attach(&store, "a", "a file", "");
    store.save(saved).unwrap();
    let left = Store::open(&to).unwrap();
    assert_eq!(left.entry("list").unwrap().inside, Some(1));
    assert_eq!(recount(&to), Vec::<String>::new());
}

/// Two changes in a row, and the first could not be passed on. The second one
/// takes it along.
#[test]
fn the_next_change_takes_the_waiting_note_along() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let (first, blob) = attach(&store, "a", "one", "");
    let (second, _) = attach(&store, "b", "two", "");
    fails_from("begin a write", 2);
    assert!(!store.save(first).unwrap().shown);
    works_again();
    assert!(store.save(second).unwrap().shown);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
    store.clean_up().unwrap();
    assert!(is_there(&store, &blob));
}

/// Somebody is told something, and that note waits when the node is deleted. It
/// may be all they have, such as that something was called off.
#[test]
fn a_deleted_node_is_heard_to_the_end() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let (mut last, _) = attach(&store, "a", "one", "");
    last.tell = vec![Tell {
        user: "lee".into(),
        group: None,
        value: json!("it is called off"),
        blob: None,
    }];
    let values = fields(json!({ "what": "one", "title": "x" }));
    last.outcome.activity = vec![Activity::new("said", values)];
    fails_from("begin a write", 2);
    assert!(!store.save(last).unwrap().shown);
    works_again();
    let gone = Delete {
        node: "list".into(),
        by: by(9, ""),
        base: 1,
        said: vec![],
    };
    store.delete(gone).unwrap();
    assert_eq!(store.count_unseen("lee").unwrap(), 1);
    let ask = Ask {
        limit: 9,
        ..Ask::default()
    };
    assert_eq!(store.activity(&ask).unwrap().len(), 1);
}

const NUMBERS: Layout = Layout {
    steps: &[Step::Sql("CREATE TABLE numbers (n INTEGER) STRICT")],
};

fn numbers(folder: &Path) -> Db {
    let path = folder.join("numbers.db");
    Db::open(&path, NUMBERS, IfMissing::Make, 2, Flush::Always).unwrap()
}

fn add(db: &Db, n: i64) -> crate::Result<()> {
    db.write(move |conn| {
        conn.execute("INSERT INTO numbers VALUES (?1)", [n])?;
        Ok(())
    })
}

/// Several changes wait for the same flush, and it fails. Each of them has to
/// hear that, and not only the one that did it for all.
#[test]
fn everybody_in_a_group_hears_that_it_failed() {
    let folder = tempfile::tempdir().unwrap();
    let db = numbers(folder.path());
    let (started, wait_for_start) = mpsc::channel();
    let (go, wait_for_go) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let db = &db;
        scope.spawn(move || {
            db.write(move |_| {
                started.send(()).unwrap();
                wait_for_go.recv().unwrap();
                Ok(())
            })
        });
        wait_for_start.recv().unwrap();
        let waiting: Vec<_> = (0..5)
            .map(|n| {
                scope.spawn(move || {
                    // Whichever of them takes the group to the disk.
                    fails_once("flush a write", 1);
                    add(db, n)
                })
            })
            .collect();
        while db.waiting() < 5 {
            std::thread::yield_now();
        }
        go.send(()).unwrap();
        for answer in waiting.into_iter().map(|t| t.join().unwrap()) {
            assert!(matches!(answer, Err(Error::Full { .. })), "{answer:?}");
        }
    });
    let count = db.read(|conn| {
        let sql = "SELECT count(*) FROM numbers";
        Ok(conn.query_row(sql, [], |r| r.get::<_, i64>(0))?)
    });
    assert_eq!(count, Ok(0));
}

/// The name of a new file is flushed before anything in it is confirmed. If that
/// fails, it is not done, and the next change has to do it.
#[test]
fn a_name_that_was_not_flushed_is_flushed_later() {
    let folder = tempfile::tempdir().unwrap();
    drop(numbers(folder.path()));
    let db = numbers(folder.path());
    fails_once("flush the folder of a file", 1);
    assert!(add(&db, 1).is_err());
    let flushed = Rc::new(Cell::new(false));
    let seen = flushed.clone();
    when("flush the folder of a file", 1, move || seen.set(true));
    add(&db, 2).unwrap();
    assert!(flushed.get(), "confirmed, and a power cut takes the file");
}

/// A line is written with its change and then moves to the logs. If it cannot be
/// written there, it stays where it is.
#[test]
fn a_line_is_never_in_neither_place() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let mut said = save("list", things(), by(5, ""), Base::Whole(0), vec![]);
    let values = fields(json!({ "what": "one", "title": "x" }));
    said.outcome.activity = vec![Activity::new("said", values)];
    store.save(said).unwrap();
    // Everything that would write the line to its month.
    fails_from("begin a write", 1);
    assert!(store.tidy().is_err());
    works_again();
    // The central database can be written, and the month cannot.
    let logs = folder.path().join("logs");
    std::fs::remove_dir_all(&logs).unwrap();
    std::fs::write(&logs, "not a folder").unwrap();
    assert!(store.tidy().is_err());
    std::fs::remove_file(&logs).unwrap();
    std::fs::create_dir(&logs).unwrap();
    store.tidy().unwrap();
    let ask = Ask {
        limit: 9,
        ..Ask::default()
    };
    assert_eq!(store.activity(&ask).unwrap().len(), 1);
}

/// The folder of a node cannot be deleted while something of it is in the trash.
/// That would still be there, with nothing above it.
#[test]
fn a_folder_with_something_in_the_trash_is_not_empty() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let inside = create("inside", Some("page"), page(), by(2, ""));
    store.create(inside).unwrap();
    let trash = Edit {
        node: "inside".into(),
        by: by(3, ""),
        base: 1,
        to: To::Trashed(true),
        said: vec![],
        tell: vec![],
    };
    store.edit(trash).unwrap();
    let gone = Delete {
        node: "page".into(),
        by: by(4, ""),
        base: 1,
        said: vec![],
    };
    let refused = store.delete(gone);
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");
}

/// The central database says no at the last moment, and nobody knows whether the
/// node will turn up. Its file has to be there if it does.
#[test]
fn a_node_in_doubt_keeps_its_file() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let mut new = create("new", Some("top"), things(), by(5, "make it"));
    new.outcome = outcome(vec![Change::Put(thing("a", json!({ "rank": 1 })))]);
    // The mark, the layout of the file, the first save, and then the node.
    fails_from("flush a write", 4);
    let failed = store.create(new.clone());
    works_again();
    assert!(matches!(failed, Err(Error::Full { .. })), "{failed:?}");
    assert!(folder.path().join("nodes/new.db").exists());
    assert!(!store.create(new).unwrap().repeated);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// An older store is brought up to date on a disk that fails somewhere on the
/// way. It has to be the old one still, or the new one, and open the next time.
#[test]
fn an_upgrade_that_fails_can_be_done_again() {
    let folder = tempfile::tempdir().unwrap();
    let mut failed = 0;
    let steps = [
        "begin a write",
        "flush a write",
        "upgrade a file by one version",
        "flush the folder of a file",
        "flush the folder of the store",
    ];
    for step in steps {
        for nth in 1.. {
            let at = folder.path().join(format!("{step} {nth}"));
            an_old_store(&at);
            fails_from(step, nth);
            let opened = Store::open(&at).map(drop);
            works_again();
            let Err(e) = opened else {
                break; // It never comes there that often.
            };
            assert!(matches!(e, Error::Full { .. }), "{step} {nth}: {e}");
            failed += 1;
            let store = Store::open(&at).unwrap();
            let names = store.children("top", None, 9).unwrap().into_iter();
            let names: Vec<_> = names.map(|e| e.id).collect();
            assert_eq!(names, ["people", "readme"], "{step} {nth}");
            assert_eq!(store.versions("readme").unwrap().len(), 1);
            drop(store);
            assert_eq!(recount(&at), Vec::<String>::new(), "{step} {nth}");
        }
    }
    assert!(failed >= steps.len(), "only {failed} failed");
}

/// The program died while it made the file of a month. There is nothing in it,
/// not even its layout.
#[test]
fn a_month_that_was_only_being_made_is_finished() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    std::fs::write(folder.path().join("logs/1970-01.db"), "").unwrap();
    std::fs::write(folder.path().join("logs/1969-12.db"), "").unwrap();
    let ask = Ask {
        limit: 9,
        ..Ask::default()
    };
    assert_eq!(store.activity(&ask).unwrap(), []);
    assert_eq!(store.openings(&ask).unwrap(), []);
    let mut said = save("list", things(), by(5, ""), Base::Whole(0), vec![]);
    let values = fields(json!({ "what": "one", "title": "x" }));
    said.outcome.activity = vec![Activity::new("said", values)];
    store.save(said).unwrap();
    store.tidy().unwrap();
    assert_eq!(store.activity(&ask).unwrap().len(), 1);
}
