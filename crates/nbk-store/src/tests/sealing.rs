//! The key of a store: that it comes with a new one, that nothing goes on without
//! it, and that a store from before files were sealed can be switched over while it
//! is in use.

use super::dump::{everything, recount};
use super::faults::QUICK;
use super::kill::{die_at, die_at_or_end, places, side_by_side};
use super::kinds::*;
use crate::types::*;
use crate::{Error, Key, Limits, Secret, Storage, Store, key_file, move_key, put_key_back};
use nbk_driver::{Change, Query, json};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Nobody wants it to stop.
static GO: AtomicBool = AtomicBool::new(false);

/// Makes a store that was closed look like one from before files were sealed.
/// Files that are in it already stay as they are.
pub fn make_older(folder: &Path) {
    let conn = rusqlite::Connection::open(folder.join("org.db")).unwrap();
    let sql = "UPDATE about SET sealed = 0, key_mark = NULL";
    assert_eq!(conn.execute(sql, []).unwrap(), 1);
}

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    for (id, parent, kind) in [("top", None, page()), ("list", Some("top"), things())] {
        store.create(create(id, parent, kind, by(1, ""))).unwrap();
    }
    store
}

/// A store from before files were sealed, with nothing sealed in it. It gets a key
/// when it is opened.
fn older(folder: &Path) -> Store {
    drop(prepared(folder));
    std::fs::remove_file(folder.join("key")).unwrap();
    make_older(folder);
    let store = Store::open(folder).unwrap();
    assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Nothing);
    assert!(folder.join("key").exists());
    store
}

fn attach(store: &Store, text: &str) {
    let held = store.put_blob("files", &mut text.as_bytes()).unwrap();
    let blob = held.blob().id.clone();
    let change = Change::Put(thing(text, json!({ "cover": blob })));
    let base = Base::Touched(99_999);
    let mut save = save("list", things(), by(5, text), base, vec![change]);
    save.blobs = vec![held];
    assert!(store.save(save).unwrap().shown);
}

/// Reads everything that was attached, which is the name of its record.
fn attached(store: &Store) -> usize {
    let query = Query::of("thing", 10_000);
    let all = store.records("list", &query).unwrap().it;
    for one in &all {
        let blob = one.fields["cover"].as_str().unwrap();
        let mut text = String::new();
        let read = store.read_blob(blob).unwrap().read_to_string(&mut text);
        read.unwrap();
        assert_eq!(text, one.id);
    }
    all.len()
}

/// How many files are open, and how many sealed.
fn on_disk(folder: &Path) -> (usize, usize) {
    let names = super::blobs::files(folder);
    let sealed = names.iter().filter(|(name, _)| name.len() == 80).count();
    (names.len() - sealed, sealed)
}

#[test]
fn a_new_store_has_a_key_and_nothing_open() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Everything);
    attach(&store, "one");
    attach(&store, "two");
    assert_eq!(on_disk(folder.path()), (0, 2));
    let done = store.seal_older_files(&mut |_| panic!(), &GO);
    assert_eq!(done.unwrap(), Sealed::default());
    let path = store.file_of(&super::blobs::hash(b"one").to_string());
    assert!(path.unwrap().starts_with(folder.path()));
    drop(store);
    assert_eq!(attached(&Store::open(folder.path()).unwrap()), 2);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn nothing_opens_without_the_key_and_no_other_is_made() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "one");
    drop(store);
    let (key, kept) = (folder.path().join("key"), folder.path().join("kept"));
    std::fs::rename(&key, &kept).unwrap();
    let before = everything(folder.path());
    for _ in 0..2 {
        let opened = Store::open(folder.path()).err();
        assert!(matches!(opened, Some(Error::NoKey { .. })), "{opened:?}");
        assert!(!key.exists());
    }
    Key::for_tests(3).write(&key).unwrap();
    let opened = Store::open(folder.path()).err();
    assert!(matches!(opened, Some(Error::WrongKey { .. })), "{opened:?}");
    std::fs::rename(&kept, &key).unwrap();
    assert_eq!(attached(&Store::open(folder.path()).unwrap()), 1);
    assert_eq!(everything(folder.path()), before);
}

#[test]
fn a_new_store_can_die_while_it_gets_its_key() {
    let home = tempfile::tempdir().unwrap();
    let whole = home.path().join("whole");
    std::fs::create_dir(&whole).unwrap();
    let mut places = places("store: open", &whole, &[]);
    places.retain(|place| place.contains("key"));
    assert!(places.len() >= 4, "{places:?}");
    for place in places {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        die_at(&place, "store: open", folder.path(), &[QUICK]);
        let store = Store::open(&folder.path().join("store")).unwrap();
        assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Everything);
    }
}

#[test]
fn an_older_store_is_switched_over_while_people_work() {
    let folder = tempfile::tempdir().unwrap();
    let store = older(folder.path());
    for n in 0..60 {
        attach(&store, &format!("before {n}"));
    }
    assert_eq!(on_disk(folder.path()), (60, 0));
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for who in 0..3 {
            let (store, done) = (&store, &done);
            scope.spawn(move || {
                for n in 0.. {
                    attach(store, &format!("during {who} {n}"));
                    attached(store);
                    // Cleaning up at the same time takes nothing that is needed.
                    store.clean_up().unwrap();
                    if done.load(Ordering::SeqCst) {
                        break;
                    }
                }
            });
        }
        let first = store.seal_older_files(&mut |done| done.blobs < 20, &GO);
        assert!(first.unwrap().stopped);
        assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::NewOnes);
        // Once more if somebody was still writing one when it began.
        loop {
            let rest = store.seal_older_files(&mut |_| true, &GO).unwrap();
            assert!(rest.damaged.is_empty(), "{rest:?}");
            if !rest.stopped {
                break;
            }
        }
        done.store(true, Ordering::SeqCst);
    });
    assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Everything);
    let there = attached(&store);
    assert!(there >= 63);
    assert_eq!(on_disk(folder.path()), (0, there));
    drop(store);
    assert_eq!(attached(&Store::open(folder.path()).unwrap()), there);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// Gives its bytes only when somebody lets it.
struct Slow<'a>(&'a [u8], std::sync::mpsc::Receiver<()>);

impl Read for Slow<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if into.is_empty() || self.0.is_empty() {
            return Ok(0);
        }
        self.1.recv().unwrap();
        self.0.read(into)
    }
}

/// A file that was begun before the switch is not sealed. It may end up where the
/// switch has been, and then nobody may say that all of them are.
#[test]
fn a_file_that_was_on_its_way_is_not_forgotten() {
    let folder = tempfile::tempdir().unwrap();
    let store = older(folder.path());
    attach(&store, "before");
    let (go, wait) = std::sync::mpsc::channel();
    let text = b"on its way".as_slice();
    std::thread::scope(|scope| {
        let begun = scope.spawn(|| store.put_blob("files", &mut Slow(text, wait)).unwrap());
        while std::fs::read_dir(folder.path().join("blobs/new"))
            .unwrap()
            .count()
            == 0
        {
            std::thread::yield_now();
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        let first = store.seal_older_files(&mut |_| true, &GO).unwrap();
        assert!(first.stopped && first.blobs == 1, "{first:?}");
        assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::NewOnes);
        go.send(()).unwrap();
        let held = begun.join().unwrap();
        assert_eq!(on_disk(folder.path()), (1, 1));
        let second = store.seal_older_files(&mut |_| true, &GO).unwrap();
        assert!(!second.stopped && second.blobs == 1, "{second:?}");
        assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Everything);
        assert_eq!(on_disk(folder.path()), (0, 2));
        drop(held);
    });
}

/// Shutting down does not wait for the end of a long film.
#[test]
fn switching_over_stops_in_the_middle_of_a_file() {
    let folder = tempfile::tempdir().unwrap();
    let store = older(folder.path());
    let long = "a long film ".repeat(200_000);
    attach(&store, "short");
    let held = store.put_blob("files", &mut long.as_bytes()).unwrap();
    let stop = AtomicBool::new(false);
    let mut one = 0;
    // It is told to stop once it has begun with the second.
    let first = store.seal_older_files(
        &mut |_| {
            one += 1;
            stop.store(one == 2, Ordering::SeqCst);
            true
        },
        &stop,
    );
    assert!(first.unwrap().stopped);
    let (open, sealed) = on_disk(folder.path());
    assert!(open == 1 && sealed == 1, "{open} {sealed}");
    let rest = store.seal_older_files(&mut |_| true, &GO).unwrap();
    assert!(!rest.stopped && rest.blobs == 1, "{rest:?}");
    let mut again = String::new();
    let mut read = store.read_blob(&held.blob().id).unwrap();
    read.read_to_string(&mut again).unwrap();
    assert!(again == long);
}

/// In the child: switches a store over.
pub fn scenario(folder: &Path) {
    let store = Store::open(folder).unwrap();
    store.seal_older_files(&mut |_| true, &GO).unwrap();
}

#[test]
fn dying_while_a_store_is_switched_over_loses_nothing() {
    let make = |folder: &Path| {
        let store = older(folder);
        for n in 0..3 {
            attach(&store, &format!("before {n}"));
        }
        drop(store);
        everything(folder)
    };
    let home = tempfile::tempdir().unwrap();
    let whole = home.path().join("whole");
    std::fs::create_dir(&whole).unwrap();
    make(&whole);
    let places = places("store: seal", &whole, &[]);
    assert!(places.len() > 40, "{places:?}");
    side_by_side(&places, |place| {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        let before = make(folder.path());
        die_at_or_end(place, "store: seal", folder.path());
        let store = Store::open(folder.path()).unwrap();
        assert_eq!(attached(&store), 3, "at {place}");
        store.seal_older_files(&mut |_| true, &GO).unwrap();
        assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Everything);
        drop(store);
        assert_eq!(on_disk(folder.path()), (0, 3), "at {place}");
        assert_eq!(everything(folder.path()), before, "at {place}");
        assert_eq!(recount(folder.path()), Vec::<String>::new());
    });
}

/// Its secrets were sealed with a key that is gone. A new one would hide that.
#[test]
fn a_store_with_secrets_is_not_switched_to_a_new_key() {
    let folder = tempfile::tempdir().unwrap();
    let store = older(folder.path());
    let edit = Edit {
        node: "list".into(),
        by: by(2, ""),
        base: 1,
        to: To::Secret {
            name: "mail".into(),
            secret: Some(Secret::new("a password")),
        },
        said: vec![],
        tell: vec![],
    };
    store.edit(edit).unwrap();
    let key = folder.path().join("key");
    let kept = folder.path().join("kept");
    std::fs::rename(&key, &kept).unwrap();
    drop(store);
    let store = Store::open(folder.path()).unwrap();
    let refused = store.seal_older_files(&mut |_| true, &GO).err();
    assert!(matches!(refused, Some(Error::NoKey { .. })), "{refused:?}");
    assert!(!key.exists());
    assert_eq!(store.sealed_so_far().unwrap(), SealedSoFar::Nothing);
    std::fs::rename(&kept, &key).unwrap();
    store.seal_older_files(&mut |_| true, &GO).unwrap();
    let secret = store.secret("list", "mail").unwrap().unwrap();
    assert_eq!(secret.reveal(), b"a password");
}

/// Its key file is there, and half of it is missing. It was of use before that was
/// noticed, and still is.
#[test]
fn an_older_store_with_a_damaged_key_still_opens() {
    let folder = tempfile::tempdir().unwrap();
    let store = older(folder.path());
    attach(&store, "one");
    drop(store);
    make_older(folder.path());
    std::fs::write(folder.path().join("key"), "half").unwrap();
    let store = Store::open(folder.path()).unwrap();
    assert_eq!(attached(&store), 1);
    let refused = store.seal_older_files(&mut |_| true, &GO).err();
    assert!(
        matches!(refused, Some(Error::Damaged { .. })),
        "{refused:?}"
    );
    assert_eq!(on_disk(folder.path()), (1, 0));
}

/// The same for what a vault keeps, which is sealed inside of its records.
#[test]
fn a_store_with_something_sealed_in_a_record_is_not_switched_either() {
    let folder = tempfile::tempdir().unwrap();
    let store = older(folder.path());
    let sealed = store.seal("list", "entry", &Secret::new("a password"));
    let sealed = sealed.unwrap();
    let key = folder.path().join("key");
    let kept = folder.path().join("kept");
    std::fs::rename(&key, &kept).unwrap();
    drop(store);
    make_older(folder.path());
    let store = Store::open(folder.path()).unwrap();
    assert!(!key.exists(), "a new key hides that the right one is gone");
    let refused = store.seal_older_files(&mut |_| true, &GO).err();
    assert!(matches!(refused, Some(Error::NoKey { .. })), "{refused:?}");
    drop(store);
    std::fs::rename(&kept, &key).unwrap();
    let store = Store::open(folder.path()).unwrap();
    store.seal_older_files(&mut |_| true, &GO).unwrap();
    let secret = store.unseal("list", "entry", &sealed).unwrap();
    assert_eq!(secret.reveal(), b"a password");
}

#[test]
fn a_key_can_be_somewhere_else() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("store");
    let store = prepared(&folder);
    attach(&store, "one");
    let to = home.path().join("another disk");
    std::fs::create_dir(&to).unwrap();
    let to = to.join("node.black key");
    move_key(&folder, &to).unwrap();
    // Whoever has it open goes on.
    attach(&store, "two");
    drop(store);
    assert!(!folder.join("key").exists());
    assert_eq!(key_file(&folder).unwrap(), to);
    assert_eq!(attached(&Store::open(&folder).unwrap()), 2);

    // The disk is not there.
    let away = home.path().join("away");
    std::fs::rename(to.parent().unwrap(), &away).unwrap();
    let opened = Store::open(&folder).err().unwrap();
    let expected = Error::NoKey {
        file: to.display().to_string(),
    };
    assert_eq!(opened, expected);
    std::fs::rename(&away, to.parent().unwrap()).unwrap();

    // To where it is, and back again.
    move_key(&folder, &to).unwrap();
    assert!(to.exists());
    let other = home.path().join("other");
    Key::for_tests(3).write(&other).unwrap();
    assert!(matches!(
        move_key(&folder, &other),
        Err(Error::Refused { .. })
    ));
    move_key(&folder, &folder.join("key")).unwrap();
    assert!(!to.exists());
    let limits = Limits::default();
    let store = Store::open_with_key(&folder, limits, &folder.join("key"));
    assert_eq!(attached(&store.unwrap()), 2);
}

/// The file is gone, and somebody has the key on paper.
#[test]
fn a_key_that_was_written_down_is_put_back() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("store");
    let store = prepared(&folder);
    attach(&store, "one");
    let paper = Key::of(&folder).unwrap().text();
    let key = Key::from_text(&paper).unwrap();
    // It is there, and in use.
    put_key_back(&folder, &key).unwrap();
    drop(store);
    let stick = home.path().join("stick");
    std::fs::create_dir(&stick).unwrap();
    for moved in [false, true] {
        if moved {
            move_key(&folder, &stick.join("key")).unwrap();
        }
        std::fs::remove_file(key_file(&folder).unwrap()).unwrap();
        assert!(Store::open(&folder).is_err());
        let other = put_key_back(&folder, &Key::for_tests(3)).err();
        assert!(matches!(other, Some(Error::WrongKey { .. })), "{other:?}");
        let names = std::fs::read_dir(&folder).unwrap();
        let mut names = names.map(|one| one.unwrap().file_name().into_string().unwrap());
        assert!(!names.any(|name| name == "key" || name == "key-to-try"));
        put_key_back(&folder, &key).unwrap();
        assert_eq!(key_file(&folder).unwrap(), folder.join("key"));
        assert_eq!(attached(&Store::open(&folder).unwrap()), 1);
    }
    let refused = put_key_back(&folder, &Key::for_tests(3)).err();
    assert!(
        matches!(refused, Some(Error::Refused { .. })),
        "{refused:?}"
    );
    assert_eq!(attached(&Store::open(&folder).unwrap()), 1);
}
