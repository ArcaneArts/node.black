//! The program dies, or the disk is pulled out, at every step.

use crate::org::*;
use crate::places::*;
use nbk_safe::{Backup, NoFolders, restore};
use nbk_store::{Key, Store};
use std::sync::atomic::{AtomicBool, Ordering};

static GO: AtomicBool = AtomicBool::new(false);

#[test]
fn a_backup_that_was_cut_off_costs_nothing() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let first = place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    let before = everything(&store);
    for n in 0..12 {
        put(
            &store,
            "calendar",
            &format!("new{n}"),
            &noise(300 + n, 900_000),
        );
    }
    let after = everything(&store);
    let remember = place.home.path().join("remembered");
    // How much it asks of the place if nothing goes wrong, on a copy.
    let copy = Place::new();
    copy_all(&place.path(), &copy.path());
    let counting = Failing::new(&copy.path(), -1, false);
    let mut backup = Backup::open(Box::new(counting.clone()), &key, None).unwrap();
    backup.make(&store, &NoFolders, NOW + HOUR, &GO).unwrap();
    let steps = counting.done.load(Ordering::Relaxed) as i64;
    assert!(steps > 8, "{steps}");

    for after_steps in 1..=steps {
        for happens in [true, false] {
            let context = format!("after {after_steps} steps, {happens}");
            let failing = Failing::new(&place.path(), after_steps, happens);
            let cut = Backup::open(Box::new(failing), &key, Some(&remember))
                .and_then(|mut backup| backup.make(&store, &NoFolders, NOW + HOUR, &GO));
            // The state from before is as good as ever.
            let backup = place.open_elsewhere(&key);
            let into = tempfile::tempdir().unwrap();
            let old = into.path().join("old");
            restore(&backup, &key, Some(&first.state.name), &old, NOW).unwrap();
            same(&everything(&Store::open(&old).unwrap()), &before);
            // If there is a new one, it is whole, also if nobody heard of it.
            for found in backup.states().unwrap() {
                if found.name != first.state.name {
                    let new = into.path().join("new");
                    let came = restore(&backup, &key, Some(&found.name), &new, NOW).unwrap();
                    assert_eq!(came.troubles, Vec::<String>::new(), "{context}");
                    same(&everything(&Store::open(&new).unwrap()), &after);
                    std::fs::remove_file(place.path().join(&found.name)).unwrap();
                }
            }
            drop(cut);
        }
    }
    // And the next one goes on with what is there.
    let made = place
        .open(&key)
        .make(&store, &NoFolders, NOW + HOUR, &GO)
        .unwrap();
    assert!(made.new && made.written < 500_000, "{made:?}");
    let into = place.home.path().join("last");
    let backup = place.open_elsewhere(&key);
    assert_eq!(
        restore(&backup, &key, None, &into, NOW).unwrap().troubles,
        Vec::<String>::new()
    );
    same(&everything(&Store::open(&into).unwrap()), &after);
}

#[test]
fn a_restore_that_was_cut_off_is_never_taken_for_a_whole_one() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    place.open(&key).make(&store, &NoFolders, NOW, &GO).unwrap();
    let counting = Failing::new(&place.path(), -1, false);
    let backup = Backup::open(Box::new(counting.clone()), &key, None).unwrap();
    let opened = counting.done.load(Ordering::Relaxed) as i64;
    restore(&backup, &key, None, &place.home.path().join("whole"), NOW).unwrap();
    let steps = counting.done.load(Ordering::Relaxed) as i64;
    let every = ((steps - opened) / 40).max(1) as usize;
    for after in (opened + 1..=steps).step_by(every) {
        let failing = Failing::new(&place.path(), after, false);
        let backup = Backup::open(Box::new(failing), &key, None).unwrap();
        let into = tempfile::tempdir().unwrap();
        let into = into.path().join("new");
        assert!(
            restore(&backup, &key, None, &into, NOW).is_err(),
            "after {after}"
        );
        // Before anything was written it is simply not there, so this makes a new one,
        // with a key of its own.
        let there = into.join("key").exists();
        let opened = Store::open(&into).err();
        let nothing = !there && opened.is_none() && {
            std::fs::read_dir(into.join("nodes")).unwrap().count() == 0
                && Key::read(&into.join("key")).unwrap() != key
        };
        let refused = matches!(opened, Some(nbk_store::Error::Unfinished { .. }));
        assert!(refused || nothing, "after {after}: {opened:?}");
    }
}

pub fn copy_all(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for one in std::fs::read_dir(from).unwrap() {
        let one = one.unwrap();
        let to = to.join(one.file_name());
        if one.file_type().unwrap().is_dir() {
            copy_all(&one.path(), &to);
        } else {
            std::fs::copy(one.path(), to).unwrap();
        }
    }
}
