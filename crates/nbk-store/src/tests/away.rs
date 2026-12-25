//! Contents that are somewhere else, such as in a folder on another server.

use super::dump::recount;
use super::kinds::*;
use crate::types::*;
use crate::{Error, Held, Storage, Store};
use nbk_driver::{Blob, Change};
use std::io::Read;
use std::path::Path;

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("a", Some("top"), page(), by(2, "")))
        .unwrap();
    store
}

fn write(store: &Store, held: &Held) -> i64 {
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save("a", page(), by(5, ""), Base::Touched(1000), changes);
    save.blobs = vec![held.clone()];
    store.save(save).unwrap().rev
}

fn here(store: &Store, text: &str) -> Held {
    store.put_blob("text", &mut text.as_bytes()).unwrap()
}

/// What the node uses now, and what its older versions use. Everything is
/// counted a second time by the test.
fn total(folder: &Path, store: &Store) -> (u64, u64) {
    assert_eq!(recount(folder), Vec::<String>::new());
    let total = store.total("top").unwrap();
    (total.now, total.old)
}

fn text(store: &Store, id: &str) -> String {
    let mut out = String::new();
    let read = store.read_blob(id).unwrap().read_to_string(&mut out);
    read.unwrap();
    out
}

fn lies(store: &Store) -> Vec<(i64, Lies)> {
    let all = store.versions("a").unwrap().into_iter();
    all.map(|version| (version.rev, version.lies)).collect()
}

#[test]
fn what_is_elsewhere_takes_up_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let first = store.mark("there", "bucket/a v1", 5_000_000);
    let rev = write(&store, &first);
    let entry = store.entry("a").unwrap();
    assert_eq!(
        (entry.bytes, entry.lies, entry.hash.as_ref()),
        (Some(5_000_000), Lies::Unread, Some(&first.blob().id))
    );
    assert_eq!(total(folder.path(), &store), (0, 0));

    // Somebody writes here, and later that is over there as well.
    let mine = write(&store, &here(&store, "1234567"));
    assert_eq!(total(folder.path(), &store), (7, 0));
    let before = store.last_change().unwrap();
    store.settle("a", mine, Settled::There).unwrap();
    assert_eq!(total(folder.path(), &store), (0, 0));
    assert_eq!(lies(&store), [(mine, Lies::There), (rev, Lies::Unread)]);
    // Nobody has to look at the node again because of that.
    assert_eq!(store.last_change().unwrap(), before);
    assert_eq!(store.entry("a").unwrap().rev, mine);

    // The old one is brought here before it is gone there.
    let kept = here(&store, "12345");
    store.settle("a", rev, Settled::Here(kept.clone())).unwrap();
    assert_eq!(total(folder.path(), &store), (0, 5));
    let old = &store.versions("a").unwrap()[1];
    assert_eq!((&old.blob, old.lies), (kept.blob(), Lies::Here));
    store.settle("a", rev, Settled::There).unwrap();
    assert_eq!(total(folder.path(), &store), (0, 0));
}

#[test]
fn a_mark_is_always_the_same_and_never_a_real_blob() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let id = |what, bytes| store.mark("there", what, bytes).blob().id.clone();
    assert_eq!(id("x", 1), id("x", 1));
    assert_ne!(id("x", 1), id("y", 1));
    assert_ne!(id("x", 1), id("x", 2));
    let real = here(&store, "x");
    assert_ne!(id("x", 1), real.blob().id);
    assert!(store.read_blob(&id("x", 1)).is_err());
}

/// Cleaning up leaves alone what is needed here, and takes the rest.
#[test]
fn only_what_is_needed_here_stays() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    // What is held stays anyway, so nothing here holds on to them.
    let kept = |text| {
        let held = here(&store, text);
        (write(&store, &held), held.blob().clone())
    };
    let ((first, one), (second, two)) = (kept("one"), kept("two"));
    store.settle("a", first, Settled::There).unwrap();
    assert_eq!(store.clean_up().unwrap().blobs, 1);
    assert!(store.read_blob(&one.id).is_err());
    assert_eq!(text(&store, &two.id), "two");

    // Another node has the same file, and needs it here.
    let mut other = create("b", Some("top"), page(), by(3, ""));
    let held = here(&store, "two");
    other.outcome.changes = vec![Change::Contents(held.blob().clone())];
    other.blobs = vec![held];
    store.create(other).unwrap();
    store.settle("a", second, Settled::There).unwrap();
    assert_eq!(store.clean_up().unwrap().blobs, 0);
    assert_eq!(text(&store, &two.id), "two");

    // A backup does not miss what is somewhere else.
    drop(store);
    let store = Store::open(folder.path()).unwrap();
    let moment = store.moment().unwrap();
    assert_eq!(moment.mentioned().unwrap().len(), 1);
}

/// Going back to an old version keeps it where it was, unless its bytes come
/// with it.
#[test]
fn going_back_to_what_is_elsewhere() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let old = here(&store, "old");
    let first = write(&store, &old);
    store.settle("a", first, Settled::There).unwrap();
    write(&store, &here(&store, "newer"));
    // Only its name, as undo does it.
    let changes = vec![Change::Contents(Blob::clone(old.blob()))];
    let back = save("a", page(), by(5, ""), Base::Touched(1000), changes.clone());
    store.save(back).unwrap();
    assert_eq!(store.entry("a").unwrap().lies, Lies::There);
    assert_eq!(total(folder.path(), &store), (0, 5));
    // And with its bytes.
    write(&store, &here(&store, "newest"));
    write(&store, &old);
    assert_eq!(store.entry("a").unwrap().lies, Lies::Here);
    assert_eq!(total(folder.path(), &store), (3, 11));
}

#[test]
fn a_version_does_not_get_other_contents() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let rev = write(&store, &here(&store, "one"));
    let refused = |settled| {
        let answer = store.settle("a", rev, settled);
        assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
    };
    refused(Settled::Here(here(&store, "two")));
    refused(Settled::Here(store.mark("there", "x", 3)));
    let gone = store.settle("a", rev + 7, Settled::There);
    assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
}

/// A long folder is one step, and one name that is taken stops all of it.
#[test]
fn many_are_made_at_once_or_none() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let new = |id: String, name: &str| {
        let mut new = create(&id, Some("a"), page(), by(3, ""));
        let held = store.mark("there", name, 10);
        new.name = name.into();
        new.outcome.changes = vec![Change::Contents(held.blob().clone())];
        new.blobs = vec![held];
        new
    };
    let all = (0..500).map(|n| new(format!("n{n}"), &format!("{n}.txt")));
    assert_eq!(store.create_all(all.collect()).unwrap().len(), 500);
    assert_eq!(store.children("a", None, 1000).unwrap().len(), 500);
    assert_eq!(total(folder.path(), &store), (0, 0));
    let some = vec![new("m1".into(), "free"), new("m2".into(), "7.TXT")];
    let taken = store.create_all(some);
    assert!(matches!(taken, Err(Error::Taken { .. })), "{taken:?}");
    assert!(store.entry("m1").is_err());
}
