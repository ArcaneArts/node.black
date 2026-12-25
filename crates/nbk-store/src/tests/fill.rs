//! A new store that is flushed at the end: that it is as good as any other
//! afterwards, and that nobody can open it before.

use super::dump::{everything, recount};
use super::faults::{self, QUICK};
use super::kill::{die_at, places, side_by_side};
use super::settings::all_safe;
use super::steps::{Files, pack, story};
use crate::{Error, Storage, Store, Unfinished};
use std::path::Path;

/// In the child: fills a store with the story, and finishes it.
pub fn scenario(folder: &Path) {
    let (store, filling) = Store::open_to_fill(&folder.join("store")).unwrap();
    story(&store);
    drop(store);
    filling.finish().unwrap();
}

/// What the files hold if the same is done in an ordinary store.
fn ordinary() -> Vec<String> {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(home.path()).unwrap();
    story(&store);
    drop(store);
    everything(home.path())
}

/// Everything in a folder, apart from the lock, which opening makes.
fn bytes(folder: &Path) -> Files {
    let mut files = pack(folder);
    files.remove(Path::new("lock"));
    files
}

#[track_caller]
fn is_unfinished(folder: &Path) {
    let before = bytes(folder);
    let opened = Store::open(folder).err();
    assert!(
        matches!(opened, Some(Error::Unfinished { .. })),
        "{opened:?}"
    );
    // Neither by looking nor by trying to fill it once more is it touched.
    let again = Store::open_to_fill(folder).err();
    assert!(matches!(again, Some(Error::Unfinished { .. })), "{again:?}");
    assert!(bytes(folder) == before, "it was touched");
}

#[test]
fn a_filled_store_is_like_any_other_afterwards() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("filled");
    let (store, filling) = Store::open_to_fill(&folder).unwrap();
    story(&store);
    drop(store);
    is_unfinished(&folder);
    filling.finish().unwrap();
    assert_eq!(everything(&folder), ordinary());
    assert_eq!(recount(&folder), Vec::<String>::new());
    // No log has anything in it that the file does not have.
    for (name, file) in pack(&folder) {
        let log = name.to_str().is_some_and(|name| name.ends_with("-wal"));
        assert!(!log || file.is_none_or(|b| b.is_empty()), "{name:?}");
    }
    // Under another name, so that only what is opened from here on is looked at.
    // From now on it flushes before it confirms, like any other.
    let used = home.path().join("in use");
    std::fs::rename(&folder, &used).unwrap();
    let store = Store::open(&used).unwrap();
    assert!(all_safe(&used).len() > 1);
    drop(store);
    assert_eq!(everything(&used), ordinary());
}

#[test]
fn only_a_new_store_can_be_filled() {
    let home = tempfile::tempdir().unwrap();
    let store = Store::open(home.path()).unwrap();
    story(&store);
    // While somebody has it open, and after.
    let taken = Store::open_to_fill(home.path()).err();
    assert!(matches!(taken, Some(Error::InUse { .. })), "{taken:?}");
    drop(store);
    let before = bytes(home.path());
    let refused = Store::open_to_fill(home.path()).err();
    assert!(
        refused.as_ref().is_some_and(Error::is_refusal),
        "{refused:?}"
    );
    assert!(bytes(home.path()) == before, "it was touched");
    assert_eq!(everything(home.path()), ordinary());

    // Without its central database it is still somebody's store.
    std::fs::remove_file(home.path().join("org.db")).unwrap();
    assert!(Store::open_to_fill(home.path()).is_err());
    // One with nothing in it was opened before, and may be in use tomorrow.
    let empty = tempfile::tempdir().unwrap();
    drop(Store::open(empty.path()).unwrap());
    assert!(Store::open_to_fill(empty.path()).is_err());
    assert!(Store::open(empty.path()).is_ok());
}

/// Nobody can finish a store that somebody still has open, or could be writing
/// to at that moment.
#[test]
fn a_store_is_closed_before_it_is_finished() {
    let home = tempfile::tempdir().unwrap();
    let (store, filling) = Store::open_to_fill(home.path()).unwrap();
    story(&store);
    let early = filling.finish().err();
    assert!(matches!(early, Some(Error::InUse { .. })), "{early:?}");
    drop(store);
    is_unfinished(home.path());
}

#[test]
fn a_disk_that_fails_leaves_it_unfinished() {
    for step in [
        "empty the log of a filled file",
        "hand over everything below a folder",
        "flush everything below a folder",
        "remove the mark of an unfinished store",
    ] {
        let home = tempfile::tempdir().unwrap();
        let (store, filling) = Store::open_to_fill(home.path()).unwrap();
        story(&store);
        drop(store);
        faults::fails_once(step, 1);
        assert!(filling.finish().is_err(), "{step}");
        faults::works_again();
        is_unfinished(home.path());
    }
    // Without the mark there is no store either.
    let home = tempfile::tempdir().unwrap();
    faults::fails_once("flush the mark of an unfinished store", 1);
    assert!(Store::open_to_fill(home.path()).is_err());
    faults::works_again();
    assert!(!home.path().join("org.db").exists());
}

/// Killed at every step of finishing, and at some while it is filled: it cannot
/// be opened, or it is whole.
#[test]
fn killed_at_any_step_it_is_unfinished_or_whole() {
    let home = tempfile::tempdir().unwrap();
    let first = home.path().join("trace");
    std::fs::create_dir(&first).unwrap();
    let all = places("store: fill", &first, &[QUICK]);
    let ordinary = ordinary();
    assert_eq!(everything(&first.join("store")), ordinary);

    let at = |name: &str| {
        let is = |place: &String| place.split('#').next() == Some(name);
        let first = all.iter().position(is);
        first.unwrap_or_else(|| panic!("it never came to {name}"))
    };
    let last = |name: &str| {
        let is = |place: &String| place.split('#').next() == Some(name);
        all.iter().rposition(is).unwrap()
    };
    // Killing a program cannot show what losing power does, so this is about the
    // order. The mark is there before the first file is opened, and everything
    // is on disk before it goes.
    assert!(at("an unfinished store is marked") < at("a file is open"));
    let gone = at("remove the mark of an unfinished store");
    let handed = at("hand over everything below a folder");
    assert!(last("empty the log of a filled file") < handed);
    assert!(handed < at("flush everything below a folder"));
    assert!(at("flush everything below a folder") < gone);
    assert!(at("an unfinished store is on disk") < gone);
    assert!(gone < at("flush the folder of a finished store"));

    let closed = at("a filled store is closed");
    let some = all[..closed].iter().step_by(closed.div_ceil(12));
    let try_at: Vec<&String> = some.chain(&all[closed..]).collect();
    side_by_side(&try_at, |place| {
        let home = tempfile::tempdir().unwrap();
        die_at(place, "store: fill", home.path(), &[QUICK]);
        let folder = home.path().join("store");
        match Store::open(&folder) {
            Err(Error::Unfinished { .. }) => {
                let here = all.iter().position(|p| p == *place).unwrap();
                assert!(here <= gone, "it was finished at {place}");
            }
            // Killed before there was a mark, there is nothing in it.
            Ok(store) if store.entry("top").is_err() => {
                assert!(
                    all.iter().position(|p| p == *place)
                        < Some(at("an unfinished store is marked"))
                );
            }
            Ok(store) => {
                drop(store);
                assert_eq!(everything(&folder), ordinary, "at {place}");
                assert_eq!(recount(&folder), Vec::<String>::new(), "at {place}");
            }
            Err(e) => panic!("at {place}: {e}"),
        }
    });
}

/// What restoring a backup needs: the files are written by somebody else, and
/// there is no store until all of them are there.
#[test]
fn files_from_elsewhere_become_a_store_all_at_once() {
    let home = tempfile::tempdir().unwrap();
    let from = home.path().join("from");
    let store = Store::open(&from).unwrap();
    story(&store);
    drop(store);

    let to = home.path().join("deep/inside/to");
    let unfinished = Unfinished::begin(&to).unwrap();
    // Nobody gets in while files are written.
    assert!(matches!(Store::open(&to), Err(Error::InUse { .. })));
    for (name, file) in bytes(&from) {
        match file {
            None => std::fs::create_dir(to.join(name)).unwrap(),
            Some(bytes) => std::fs::write(to.join(name), bytes).unwrap(),
        }
    }
    unfinished.finish().unwrap();
    let store = Store::open(&to).unwrap();
    drop(store);
    assert_eq!(everything(&to), ordinary());

    // One that was given up stays closed, and so does its folder.
    let half = home.path().join("half");
    drop(Unfinished::begin(&half).unwrap());
    is_unfinished(&half);
    let again = Unfinished::begin(&half).err();
    assert!(matches!(again, Some(Error::Unfinished { .. })), "{again:?}");
    // And nothing is put over a store that is there.
    let before = bytes(&from);
    assert!(Unfinished::begin(&from).is_err_and(|e| e.is_refusal()));
    assert!(bytes(&from) == before, "it was touched");
}

/// A store is only as safe as the name of the folder it is in, and of those
/// above that.
#[test]
fn every_folder_that_is_made_is_flushed() {
    let name = "flush the name of a new folder";
    type Make = fn(&Path) -> crate::Result<()>;
    let ways: [Make; 3] = [
        |to| Unfinished::begin(to).map(drop),
        |to| Store::open_to_fill(to).map(drop),
        |to| Store::open(to).map(drop),
    ];
    for make in ways {
        let home = tempfile::tempdir().unwrap();
        let to = home.path().join("deep/inside/to");
        for made in ["deep", "deep/inside", "deep/inside/to"] {
            // Those above are there from the last time.
            faults::fails_once(name, 1);
            assert!(make(&to).is_err(), "{made}");
            faults::works_again();
            assert!(!home.path().join(made).exists(), "{made}");
            std::fs::create_dir(home.path().join(made)).unwrap();
        }
        // Nothing is left to be made, so nothing can fail.
        faults::fails_once(name, 1);
        assert!(make(&to).is_ok());
        faults::works_again();
    }
}
