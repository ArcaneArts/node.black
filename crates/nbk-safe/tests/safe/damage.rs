//! Parts of a backup are gone or damaged.

use crate::org::*;
use crate::places::*;
use nbk_safe::{NoFolders, restore};
use nbk_store::{Key, Storage, Store};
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
    drop(store);
    let calendar = home.path().join("nodes/calendar.db");
    let mut bytes = std::fs::read(&calendar).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle..middle + 9000].fill(0xAA);
    std::fs::write(&calendar, bytes).unwrap();
    std::fs::remove_file(
        home.path()
            .join(format!("blobs/{}/{}", &photo[..2], &photo[2..])),
    )
    .unwrap();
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
        said.contains("1 files are missing here, and are safe"),
        "{said}"
    );
    let restored = place.home.path().join("new");
    restore(&place.open_elsewhere(&key), &key, None, &restored, NOW).unwrap();
    let store = Store::open(&restored).unwrap();
    let found = everything(&store);
    // The list of changes goes on, so it is another line.
    let lines = expected.iter().filter(|line| !line.starts_with('['));
    let lost = lines.filter(|line| line.contains("Event") || line.contains("photo"));
    let lost: Vec<_> = lost.filter(|line| !found.contains(line)).collect();
    assert_eq!(lost, Vec::<&String>::new());
    assert_eq!(store.contents("notes").unwrap().it.unwrap().bytes, 13);
}
