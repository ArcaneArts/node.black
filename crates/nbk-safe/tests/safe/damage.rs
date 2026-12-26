//! Parts of a backup are gone or damaged.

use crate::org::*;
use crate::places::*;
use nbk_driver::{Change, Outcome, Record, Undo};
use nbk_safe::{Missing, NoFolders, missing, restore};
use nbk_store::{Base, Key, Save, Storage, Store};
use std::sync::atomic::AtomicBool;

static GO: AtomicBool = AtomicBool::new(false);

/// Whatever is damaged, everything else comes back, and it is said what does not.
#[test]
fn a_damaged_backup_gives_back_the_rest_and_says_what_is_lost() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    for n in 0..3 {
        put(
            &store,
            "calendar",
            &format!("e{n}"),
            &noise(50 + n, 200_000),
        );
        backup
            .make(&store, &NoFolders, NOW + n as i64 * HOUR, &GO)
            .unwrap();
    }
    let expected = everything(&store);
    drop((store, backup));
    let files = [place.files("packs"), place.files("states")].concat();
    assert!(files.len() >= 6, "{files:?}");
    let mut whole = 0;
    for file in files {
        let bytes = std::fs::read(&file).unwrap();
        let long = bytes.len();
        for how in 0..5 {
            let mut now = bytes.clone();
            match how {
                0 => std::fs::remove_file(&file).unwrap(),
                1 => now.truncate(long / 2),
                2 => now[long / 3] ^= 1,
                3 => now[long - 20] ^= 1,
                _ => now.clear(),
            }
            if how > 0 {
                std::fs::write(&file, &now).unwrap();
            }
            let context = format!("{} {how}", file.display());
            let mut backup = place.open_elsewhere(&key);
            let checked = backup.check(true, &GO).unwrap();
            assert!(
                !checked.troubles.is_empty() || how == 0,
                "{context}: {checked:?}"
            );
            let into = tempfile::tempdir().unwrap();
            let into = into.path().join("new");
            match restore(&backup, &key, None, &into, NOW) {
                Ok(restored) => {
                    let store = Store::open(&into).unwrap();
                    let found = everything(&store);
                    if restored.troubles.is_empty() && restored.state.at == NOW + 2 * HOUR {
                        same(&found, &expected);
                        whole += 1;
                    }
                    // What cannot be read is what it said.
                    let unreadable = found.iter().filter(|line| line.contains("Missing")).count();
                    if restored.lost.is_empty() && restored.troubles.is_empty() {
                        assert_eq!(unreadable, 0, "{context}");
                    }
                    // It works. Nobody can say what is unused if `org.db` is older.
                    let _ = store.clean_up();
                    put(&store, "calendar", "new", b"after");
                }
                // Only if nothing is left that says what the organization was.
                Err(e) => assert!(e.to_string().contains("damaged"), "{context}: {e}"),
            }
        }
        std::fs::write(&file, &bytes).unwrap();
    }
    assert!(whole > 0, "some of it is only needed for older states");
    let backup = place.open_elsewhere(&key);
    let into = place.home.path().join("whole");
    assert!(
        restore(&backup, &key, None, &into, NOW)
            .unwrap()
            .troubles
            .is_empty()
    );
    same(&everything(&Store::open(&into).unwrap()), &expected);
}

/// What was damaged is copied again with the next state, so the backup is good
/// again without anybody doing anything.
#[test]
fn a_damaged_backup_repairs_itself() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    let expected = everything(&store);
    for (n, file) in place.files("packs").into_iter().enumerate() {
        match n % 2 {
            0 => std::fs::remove_file(&file).unwrap(),
            _ => std::fs::write(&file, b"nonsense").unwrap(),
        }
        let at = NOW + (n as i64 + 1) * HOUR;
        let mut backup = place.open(&key);
        backup.make(&store, &NoFolders, at, &GO).unwrap();
        let restored = place.home.path().join(format!("{n}"));
        let backup = place.open_elsewhere(&key);
        let came = restore(&backup, &key, None, &restored, NOW).unwrap();
        assert_eq!(came.troubles, Vec::<String>::new(), "{}", file.display());
        same(&everything(&Store::open(&restored).unwrap()), &expected);
    }
    // Damaged without its length or its end changing, only reading all finds it.
    let file = place.files("packs").pop().unwrap();
    let mut bytes = std::fs::read(&file).unwrap();
    bytes[1000] ^= 1;
    std::fs::write(&file, bytes).unwrap();
    let mut backup = place.open(&key);
    assert!(!backup.check(true, &GO).unwrap().troubles.is_empty());
    backup
        .make(&store, &NoFolders, NOW + 99 * HOUR, &GO)
        .unwrap();
    let restored = place.home.path().join("last");
    let came = restore(&place.open_elsewhere(&key), &key, None, &restored, NOW).unwrap();
    assert_eq!(came.troubles, Vec::<String>::new());
    same(&everything(&Store::open(&restored).unwrap()), &expected);
}

/// A damaged calendar in the organization itself does not take the good copy with
/// it, and does not keep the rest from being safe.
#[test]
fn what_is_damaged_here_stays_good_in_the_backup() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    let expected = everything(&store);
    let photo = store.versions("photo").unwrap().remove(0).blob.id;
    let photo = store.file_of(&photo).unwrap();
    drop(store);
    let calendar = home.path().join("nodes/calendar.db");
    let mut bytes = std::fs::read(&calendar).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle..middle + 9000].fill(0xAA);
    std::fs::write(&calendar, bytes).unwrap();
    std::fs::remove_file(photo).unwrap();
    let store = Store::open(home.path()).unwrap();
    write(&store, "notes", b"something new");
    let made = place
        .open(&key)
        .make(&store, &NoFolders, NOW + HOUR, &GO)
        .unwrap();
    assert!(made.new);
    let said = made.troubles.join("\n");
    assert!(
        said.contains("nodes/calendar.db") && said.contains("as it was before"),
        "{said}"
    );
    assert!(
        said.contains("1 file is missing here, and is safe"),
        "{said}"
    );
    let restored = place.home.path().join("new");
    let came = restore(&place.open_elsewhere(&key), &key, None, &restored, NOW).unwrap();
    // The photo is in it, and the calendar is an older one.
    assert_eq!(came.troubles.len(), 1, "{:?}", came.troubles);
    assert!(came.troubles[0].contains("nodes/calendar.db"));
    let store = Store::open(&restored).unwrap();
    assert_eq!(missing(&store).unwrap(), Missing::default());
    let found = everything(&store);
    // The list of changes goes on, so it is another line.
    let lines = expected.iter().filter(|line| !line.starts_with('['));
    let lost = lines.filter(|line| line.contains("Event") || line.contains("photo"));
    let lost: Vec<_> = lost.filter(|line| !found.contains(line)).collect();
    assert_eq!(lost, Vec::<&String>::new());
    assert_eq!(store.contents("notes").unwrap().it.unwrap().bytes, 13);
}

/// A database that has changed since is nowhere the way an older state had it. So that
/// one stays damaged, and the newest is good all the same.
#[test]
fn the_newest_can_be_whole_although_an_older_one_is_not() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    put(&store, "calendar", "large", &noise(1, 400_000));
    backup.make(&store, &NoFolders, NOW, &GO).unwrap();
    for file in place.files("packs") {
        // Every piece in it, and not only one that is still here the same way.
        let long = std::fs::metadata(&file).unwrap().len() as usize;
        std::fs::write(&file, vec![0; long]).unwrap();
    }
    assert!(!backup.check(true, &GO).unwrap().newest);
    for n in 2..5 {
        put(&store, "calendar", "large", &noise(n, 400_000));
    }
    backup.make(&store, &NoFolders, NOW + HOUR, &GO).unwrap();
    let checked = backup.check(true, &GO).unwrap();
    assert_eq!((checked.states, checked.whole), (2, 1), "{checked:?}");
    assert!(checked.newest);
}

/// Whoever restores something hears what it lacks, whenever that was lost: before
/// the backup was made, in the backup, or with nobody knowing how.
#[test]
fn a_restored_copy_says_everything_it_lacks() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let photo = store.versions("photo").unwrap().remove(0).blob.id;
    // This was gone before anybody made a backup, and so was a whole calendar.
    std::fs::remove_file(store.file_of(&photo).unwrap()).unwrap();
    drop(store);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(home.path().join(format!("nodes/calendar.db{end}")));
    }
    let store = Store::open(home.path()).unwrap();
    let mut backup = place.open(&key);
    let made = backup.make(&store, &NoFolders, NOW, &GO).unwrap();
    assert_eq!(made.troubles.len(), 2, "{:?}", made.troubles);
    // The backup itself is fine, and says what is not in it.
    let checked = backup.check(true, &GO).unwrap();
    assert_eq!((checked.states, checked.whole), (1, 1));
    assert_eq!(checked.troubles, Vec::<String>::new());
    let told: Vec<_> = checked.before.into_iter().collect();
    let mut expected: Vec<_> = made.troubles.iter().map(|what| (what.clone(), 1)).collect();
    expected.sort();
    assert_eq!(told, expected);

    let into = place.home.path().join("new");
    let restored = restore(&backup, &key, None, &into, NOW).unwrap();
    let said = restored.troubles.join("\n");
    for what in [
        "this backup does not have it either",
        "nodes/calendar.db",
        "This backup does not have it",
    ] {
        assert!(said.contains(what), "{what} is not in {said}");
    }
    let new = Store::open(&into).unwrap();
    let lacks = Missing {
        files: vec![photo.clone()],
        nodes: vec!["calendar".into()],
    };
    assert_eq!(missing(&new).unwrap(), lacks);
    assert_eq!(new.whereabouts("calendar").unwrap(), "My top/My calendar");
    assert_eq!(new.who_has(&photo).unwrap(), ["My top/My photo"]);

    // Something that went missing after that, which no list knows of.
    let notes = new.versions("notes").unwrap().remove(0).blob.id;
    let at = new.file_of(&notes).unwrap();
    assert!(at.starts_with(&into));
    std::fs::remove_file(at).unwrap();
    assert_eq!(missing(&new).unwrap().files.len(), 2);
    // Everything else is there.
    assert_eq!(missing(&store).unwrap(), lacks);
}

/// Something is refused that would have been the first thing inside of a file, so
/// there is nothing in it. No backup says that something is lost.
#[test]
fn nothing_is_lost_where_nothing_was() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let thing = Record {
        kind: "thing".into(),
        id: "one".into(),
        fields: Default::default(),
    };
    let refused = store.save(Save {
        node: "notes".into(),
        kind: page(),
        by: by(9),
        base: Base::Whole(99),
        runner: None,
        woken: None,
        outcome: Outcome {
            changes: vec![Change::Put(thing)],
            ..Outcome::default()
        },
        blobs: vec![],
        tell: vec![],
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    });
    assert!(refused.is_err(), "{refused:?}");
    let moment = store.moment().unwrap();
    let all = moment.databases().unwrap();
    let notes = all.iter().find(|it| it.name == "nodes/notes.db");
    let notes = notes.expect("it is still marked, or this tests nothing");
    assert!(!notes.there && !notes.expected, "{notes:?}");
    drop(moment);
    let place = Place::new();
    let mut backup = place.open(&key);
    let made = backup.make(&store, &NoFolders, NOW, &GO).unwrap();
    assert_eq!(made.troubles, Vec::<String>::new());
    assert_eq!(missing(&store).unwrap(), Missing::default());
}
