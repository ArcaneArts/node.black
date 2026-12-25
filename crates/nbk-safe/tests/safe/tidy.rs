//! Old states go, and the ones that stay lose nothing.

use crate::org::*;
use crate::places::*;
use nbk_safe::{Backup, NoFolders, restore};
use nbk_store::{Key, Store};
use std::sync::atomic::{AtomicBool, Ordering};

static GO: AtomicBool = AtomicBool::new(false);
const DAY: i64 = 24 * HOUR;

#[test]
fn cleaning_up_gives_room_back_and_breaks_nothing() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    let mut states = Vec::new();
    // Two a day, so only the last of each day stays in the end.
    for n in 0..50 {
        // History keeps every file that was ever attached, so nothing but what is in
        // a folder is ever really gone.
        std::fs::write(
            home.path().join("folders/code/HEAD"),
            noise(1000 + n, 400_000),
        )
        .unwrap();
        put(&store, "inbox", "same", format!("{n}").as_bytes());
        let at = NOW + n as i64 * DAY / 2;
        let made = backup.make(&store, &NoFolders, at, &GO).unwrap();
        states.push((made.state.name, everything(&store)));
    }
    // The list there is asked, and it says that all of this is from today. A day
    // later it may go.
    let size = || -> u64 {
        let files = place.files("packs").into_iter();
        files.map(|file| file.metadata().unwrap().len()).sum()
    };
    let full = size();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let now = now.as_millis() as i64;
    let young = backup.clean(now).unwrap();
    assert!(young.states > 0 && young.bytes == 0, "{young:?}");
    let old = backup.clean(now + 2 * DAY).unwrap();
    assert!(old.states == 0 && old.bytes > 2_000_000, "{old:?}");
    assert!(size() + 2_000_000 < full, "{} of {full}", size());
    let mut checking = place.open_elsewhere(&key);
    let checked = checking.check(true, &GO).unwrap();
    assert_eq!(checked.troubles, Vec::<String>::new());
    assert_eq!(checked.states, checked.whole);

    let left: Vec<_> = checking.states().unwrap();
    assert!((30..45).contains(&left.len()), "{}", left.len());
    for found in left.iter().step_by(9).chain(left.last()) {
        let (_, expected) = states.iter().find(|(name, _)| *name == found.name).unwrap();
        let into = tempfile::tempdir().unwrap();
        let into = into.path().join("new");
        restore(&checking, &key, Some(&found.name), &into, NOW).unwrap();
        same(&everything(&Store::open(&into).unwrap()), expected);
    }
    // It goes on as before.
    put(&store, "inbox", "same", b"later");
    assert!(
        backup
            .make(&store, &NoFolders, NOW + 99 * DAY, &GO)
            .unwrap()
            .new
    );
    assert!(
        place
            .open_elsewhere(&key)
            .check(true, &GO)
            .unwrap()
            .troubles
            .is_empty()
    );
}

#[test]
fn cleaning_up_can_be_cut_off_anywhere() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let full = Place::new();
    let mut backup = full.open(&key);
    for n in 0..34 {
        std::fs::write(
            home.path().join("folders/code/HEAD"),
            noise(2000 + n, 700_000),
        )
        .unwrap();
        put(
            &store,
            "calendar",
            &format!("s{n}"),
            &noise(3000 + n, 60_000),
        );
        backup
            .make(&store, &NoFolders, NOW + n as i64 * DAY / 3, &GO)
            .unwrap();
    }
    let expected = everything(&store);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let now = now.as_millis() as i64 + 2 * DAY;
    let try_it = |after: i64, happens: bool| {
        let place = Place::new();
        crate::dying::copy_all(&full.path(), &place.path());
        let failing = Failing::new(&place.path(), after, happens);
        let done = failing.done.clone();
        let backup = Backup::open(Box::new(failing), &key, None);
        let cleaned = backup.and_then(|mut backup| backup.clean(now));
        (place, cleaned, done.load(Ordering::Relaxed) as i64)
    };
    let (_, cleaned, steps) = try_it(-1, false);
    assert!(cleaned.unwrap().bytes > 0);
    for after in (1..=steps).step_by((steps as usize / 25).max(1)) {
        let (place, cut, _) = try_it(after, after % 2 == 0);
        assert!(cut.is_err());
        let mut backup = place.open_elsewhere(&key);
        let checked = backup.check(false, &GO).unwrap();
        assert_eq!(checked.troubles, Vec::<String>::new(), "after {after}");
        let into = place.home.path().join("new");
        restore(&backup, &key, None, &into, NOW).unwrap();
        same(&everything(&Store::open(&into).unwrap()), &expected);
        // And the next time gets to the end.
        backup.clean(now).unwrap();
        assert!(backup.check(true, &GO).unwrap().troubles.is_empty());
    }
}
