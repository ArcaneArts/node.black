//! Looking at everything while others go on: what is read together is one store,
//! and nothing that is needed goes away meanwhile.

use super::dump::{everything, recount};
use super::kinds::*;
use crate::types::*;
use crate::{Moment, Storage, Store};
use nbk_driver::{Change, Query, json};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    for (id, parent, kind) in [
        ("top", None, page()),
        ("list", Some("top"), things()),
        ("other", Some("top"), things()),
        ("page", Some("top"), page()),
    ] {
        store.create(create(id, parent, kind, by(1, ""))).unwrap();
    }
    store
}

fn attach(store: &Store, node: &str, id: &str) -> String {
    let held = store.put_blob("files", &mut id.as_bytes()).unwrap();
    let blob = held.blob().id.clone();
    let change = Change::Put(thing(id, json!({ "cover": blob })));
    let mut save = save(
        node,
        things(),
        by(5, id),
        Base::Touched(99_999),
        vec![change],
    );
    save.blobs = vec![held];
    assert!(store.save(save).unwrap().shown);
    blob
}

fn delete(store: &Store, node: &str) {
    let gone = Delete {
        node: node.into(),
        by: by(9, ""),
        base: store.entry(node).unwrap().rev,
        said: vec![],
    };
    store.delete(gone).unwrap();
}

/// Writes down everything a moment has, the way a backup would.
fn copy(moment: &Moment<'_>, to: &Path, between: &mut dyn FnMut(&str)) {
    for folder in ["nodes", "logs", "folders", "blobs"] {
        std::fs::create_dir_all(to.join(folder)).unwrap();
    }
    for db in moment.databases().unwrap() {
        assert!(db.there, "{} is missing", db.name);
        moment.check_database(&db.name).unwrap();
        let mut bytes = Vec::new();
        let read = moment.read_database(&db.name, &mut |page| {
            bytes.extend_from_slice(page);
            Ok(())
        });
        read.unwrap();
        std::fs::write(to.join(&db.name), bytes).unwrap();
        between(&db.name);
    }
    for blob in moment.blobs().unwrap() {
        let name: String = blob.iter().map(|byte| format!("{byte:02x}")).collect();
        let mut bytes = Vec::new();
        moment
            .read_blob(blob)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        // The store also reads files that are not sealed.
        let folder = to.join("blobs").join(&name[..2]);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(&name[2..]), bytes).unwrap();
    }
}

#[test]
fn a_copy_of_a_moment_is_the_whole_store() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for n in 0..30 {
        attach(&store, "list", &format!("t{n}"));
    }
    let to = tempfile::tempdir().unwrap();
    // The newest changes are only in the logs of the databases here.
    copy(&store.moment().unwrap(), to.path(), &mut |_| {});
    drop(store);
    // No backup has the key in it. Whoever restores one brings it.
    std::fs::copy(folder.path().join("key"), to.path().join("key")).unwrap();
    drop(Store::open(to.path()).unwrap());
    assert_eq!(everything(to.path()), everything(folder.path()));
    assert_eq!(recount(to.path()), Vec::<String>::new());
}

/// Between `org.db` and the node files a lot happens. All of it is about nodes that
/// `org.db` knew, so it finds its way there from the notes.
#[test]
fn what_happens_while_it_is_copied_does_not_tear_it_apart() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "list", "before");
    attach(&store, "other", "before");
    let moment = store.moment().unwrap();
    let to = tempfile::tempdir().unwrap();
    copy(&moment, to.path(), &mut |name| {
        if name != "org.db" {
            return;
        }
        for n in 0..10 {
            attach(&store, "list", &format!("during{n}"));
        }
        // Gone for everybody here, and still in the copy.
        delete(&store, "other");
        assert!(folder.path().join("nodes/other.db").exists());
        let new = create("new", Some("top"), things(), by(6, ""));
        store.create(new).unwrap();
        attach(&store, "new", "thing");
    });
    // Nothing is cleaned up as long as somebody looks.
    let cleaned = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            store.clean_up().unwrap();
            cleaned.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!cleaned.load(Ordering::SeqCst));
        drop(moment);
    });
    assert!(!folder.path().join("nodes/other.db").exists());
    drop(store);
    assert_eq!(recount(folder.path()), Vec::<String>::new());

    std::fs::copy(folder.path().join("key"), to.path().join("key")).unwrap();
    let copied = Store::open(to.path()).unwrap();
    // Every change has its own line, with who made it. None was summed up.
    let changes = copied.changes_of("list", None, 99).unwrap();
    let inside: Vec<_> = changes.iter().filter(|c| c.what == "inside").collect();
    assert_eq!(inside.len(), 11);
    assert!(
        inside
            .iter()
            .all(|change| change.after == change.before + 1)
    );
    let seen = copied.records("other", &Query::of("thing", 9)).unwrap().it;
    assert_eq!(seen.len(), 1);
    for thing in seen {
        assert!(copied.read_blob(thing.text("cover")).is_ok());
    }
    assert!(copied.entry("new").is_err(), "that came later");
    copied.clean_up().unwrap();
    drop(copied);
    assert_eq!(recount(to.path()), Vec::<String>::new());
}

#[test]
fn a_node_that_was_deleted_meanwhile_goes_when_nobody_looks_any_more() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "list", "a");
    let own = store.folder("list").unwrap();
    std::fs::write(own.join("file"), "x").unwrap();
    let file = folder.path().join("nodes/list.db");
    let (one, two) = (store.moment().unwrap(), store.moment().unwrap());
    delete(&store, "list");
    drop(one);
    assert!(file.exists() && own.exists(), "the other one still looks");
    // Nobody takes over what is only waiting to go.
    let again = store.create(create("list", Some("top"), things(), by(9, "")));
    assert!(again.unwrap_err().to_string().contains("after a backup"));
    drop(two);
    assert!(!file.exists() && !own.exists());
    let again = store.create(create("list", Some("top"), things(), by(9, "")));
    again.unwrap();
    attach(&store, "list", "b");
    drop(store);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn a_mark_changes_with_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "list", "a");
    let mark = |store: &Store| {
        let all = store.moment().unwrap().databases().unwrap();
        all.into_iter()
            .find(|db| db.name == "nodes/list.db")
            .unwrap()
            .mark
    };
    assert_eq!(mark(&store), None, "it was changed just now");
    std::thread::sleep(Duration::from_millis(2100));
    let before = mark(&store).unwrap();
    // Reading it changes nothing.
    store
        .moment()
        .unwrap()
        .check_database("nodes/list.db")
        .unwrap();
    assert_eq!(mark(&store).as_ref(), Some(&before));
    // Not even the memo of a runner, which leaves no note, goes unnoticed.
    let mut run = save("list", things(), by(6, ""), Base::Touched(99), vec![]);
    run.runner = Some("remind".into());
    run.outcome.memo = json!({ "until": 7 });
    store.save(run).unwrap();
    std::thread::sleep(Duration::from_millis(2100));
    assert_ne!(mark(&store).unwrap(), before);
}

#[test]
fn a_file_says_what_it_belongs_to() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let blob = attach(&store, "list", "a");
    assert_eq!(store.who_has(&blob).unwrap(), ["My top/My list"]);
}
