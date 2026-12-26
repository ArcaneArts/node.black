use crate::org::*;
use crate::places::*;
use nbk_safe::{Backup, Error, Folder, NoFolders, restore};
use nbk_store::{Key, Storage, Store, To};
use std::sync::atomic::AtomicBool;

static GO: AtomicBool = AtomicBool::new(false);

#[test]
fn what_is_restored_is_what_was_there() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let made = place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    assert_eq!((made.new, made.troubles), (true, vec![]));
    let expected = everything(&store);
    let last = store.last_change().unwrap();
    drop(store);

    // On another computer, with nothing but the backup and the key on paper.
    let key = Key::from_text(&key.text()).unwrap();
    let backup = place.open_elsewhere(&key);
    let to = tempfile::tempdir().unwrap();
    let into = to.path().join("new");
    let restored = restore(&backup, &key, None, &into, NOW + HOUR).unwrap();
    assert_eq!(restored.troubles, Vec::<String>::new());
    assert_eq!(restored.lost, Vec::<String>::new());
    let store = Store::open(&into).unwrap();
    same(&everything(&store), &expected);
    // Nothing is taken for unused, and nothing for an older copy.
    assert_eq!(store.clean_up().unwrap().blobs, 0);
    assert!(!store.is_older().unwrap());
    // It works, and gives out numbers that no device has seen.
    put(&store, "calendar", "new", b"after");
    let next = store.changes(last, 9).unwrap();
    assert!(next.len() == 1 && next[0].number > NOW, "{next:?}");
    assert!(store.change(last + 1).unwrap().is_none());
    drop(store);
    let store = Store::open(&into).unwrap();
    assert!(!into.join("restored").exists());
    write(&store, "notes", b"and again");
}

#[test]
fn only_what_is_new_is_copied() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    let first = backup.make(&store, &NoFolders, NOW, &GO).unwrap();
    assert!(first.written > 4 << 20, "{first:?}");
    // Nothing happened, so there is no new state.
    let same = backup.make(&store, &NoFolders, NOW + HOUR, &GO).unwrap();
    assert_eq!((same.new, &same.state), (false, &first.state));
    // One event more is a few pages.
    put(&store, "calendar", "new", b"one more");
    let next = backup
        .make(&store, &NoFolders, NOW + 2 * HOUR, &GO)
        .unwrap();
    assert!(next.new && next.written < 300_000, "{next:?}");
    // The same when whatever was remembered here is gone.
    drop(backup);
    std::fs::remove_dir_all(place.home.path().join("remembered")).unwrap();
    let mut backup = place.open(&key);
    let same = backup
        .make(&store, &NoFolders, NOW + 3 * HOUR, &GO)
        .unwrap();
    assert!(!same.new && same.written < 300_000, "{same:?}");
    assert_eq!(backup.states().unwrap(), [next.state, first.state]);
}

#[test]
fn any_state_that_was_kept_can_come_back() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    let mut states = Vec::new();
    for n in 0..5 {
        put(&store, "calendar", &format!("e{n}"), &noise(100 + n, 5000));
        write(&store, "notes", format!("version {n}").as_bytes());
        std::fs::write(home.path().join(format!("folders/code/{n}")), noise(n, 500)).unwrap();
        if n == 3 {
            // What is deleted later is still in the states before that.
            let base = store.entry("inbox").unwrap().rev;
            let gone = nbk_store::Delete {
                node: "inbox".into(),
                by: by(9),
                base,
                said: vec![],
            };
            store.delete(gone).unwrap();
            store.clean_up().unwrap();
        }
        let made = backup
            .make(&store, &NoFolders, NOW + n as i64 * HOUR, &GO)
            .unwrap();
        states.push((made.state.name, everything(&store)));
    }
    let backup = place.open_elsewhere(&key);
    for (name, expected) in states {
        let into = place.home.path().join(name.replace('/', " "));
        let restored = restore(&backup, &key, Some(&name), &into, NOW).unwrap();
        assert_eq!(restored.troubles, Vec::<String>::new());
        same(&everything(&Store::open(&into).unwrap()), &expected);
    }
}

#[test]
fn nothing_in_a_backup_can_be_read_without_the_key() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    edit(
        &store,
        "notes",
        To::Settings(nbk_driver::json!({ "a": "Tidewater lease" })),
    );
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    let raw = std::fs::read(home.path().join("key")).unwrap();
    let blob = write(&store, "notes", b"Second version");
    for file in [place.files("packs"), place.files("states")].concat() {
        let bytes = std::fs::read(&file).unwrap();
        let has = |what: &[u8]| bytes.windows(what.len()).any(|part| part == what);
        for what in [
            &b"Tidewater"[..],
            b"SQLite format",
            b"calendar",
            b"Event 1",
            &raw,
        ] {
            assert!(!has(what), "{}: {}", file.display(), what.escape_ascii());
        }
        // Nor the hash of a file, which would tell whether somebody has it.
        assert!(!has(blob.as_bytes()) && !file.display().to_string().contains(&blob[2..]));
    }
    let other = Key::read_or_make(&place.home.path().join("other")).unwrap();
    let wrong = Backup::open(place.target(), &other, None).err();
    assert_eq!(wrong, Some(Error::WrongKey));
    let wrong = Backup::begin(place.target(), &other, place.home.path()).err();
    assert_eq!(wrong, Some(Error::WrongKey));
}

#[test]
fn a_disk_that_is_not_there_is_not_made_again() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    backup.make(&store, &NoFolders, NOW, &GO).unwrap();
    let away = place.home.path().join("elsewhere");
    std::fs::rename(place.path(), &away).unwrap();
    put(&store, "calendar", "new", b"one more");
    assert!(backup.make(&store, &NoFolders, NOW + 1, &GO).is_err());
    let gone = Backup::open(Box::new(Folder::new(&place.path())), &key, None).err();
    assert!(matches!(gone, Some(Error::NotThere { .. })), "{gone:?}");
    assert!(!place.path().exists());
    std::fs::rename(&away, place.path()).unwrap();
    assert!(backup.make(&store, &NoFolders, NOW + 2, &GO).unwrap().new);
    // It is never put where a store is.
    let into = restore(&backup, &key, None, home.path(), NOW);
    assert!(into.is_err());
}

/// Somebody types `--folder again`, and what is in the folders of nodes is back all
/// the same.
#[test]
fn it_can_be_restored_into_a_folder_that_is_named_from_here() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    let to = tempfile::tempdir().unwrap();
    let into = to.path().canonicalize().unwrap().join("new");
    let here = std::env::current_dir().unwrap();
    let mut from_here = std::path::PathBuf::new();
    here.components().skip(1).for_each(|_| from_here.push(".."));
    from_here.push(into.strip_prefix("/").unwrap());
    assert!(from_here.is_relative());
    let backup = place.open_elsewhere(&key);
    let restored = restore(&backup, &key, None, &from_here, NOW).unwrap();
    assert_eq!(restored.troubles, Vec::<String>::new());
    assert!(std::fs::read_dir(into.join("folders")).unwrap().count() > 0);
    same(
        &everything(&Store::open(&into).unwrap()),
        &everything(&store),
    );
}
