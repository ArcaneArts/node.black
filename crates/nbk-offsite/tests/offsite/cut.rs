//! The program dies, or the line is cut, at every step.

use crate::org::*;
use crate::sea::*;
use nbk_safe::{Backup, NoFolders};

fn cut_off_anywhere(mut sea: Sea) {
    let mut backup = sea.open();
    let first = backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
    drop(backup);
    let before = everything(&sea.store);
    // Enough for a few packs that are sent at the same time.
    for n in 0..30 {
        let name = format!("new{n}");
        put(&sea.store, "calendar", &name, &noise(300 + n, 900_000));
    }
    let after = everything(&sea.store);
    let mut whole = 0;
    for step in 1.. {
        let happens = step % 2 == 0;
        let cut = Cut::new(sea.target(), step, happens);
        let made = Backup::open(Box::new(cut), &sea.key, Some(&sea.remember()));
        let made =
            made.and_then(|mut backup| backup.make(&sea.store, &NoFolders, NOW + HOUR, &GO));
        // Whatever happened, what is there is whole.
        let mut there = sea.open_elsewhere();
        let checked = there.check(false, &GO).unwrap();
        assert_eq!(checked.troubles, Vec::<String>::new(), "after {step}");
        assert_eq!(checked.states, checked.whole);
        for found in there.states().unwrap() {
            if found.name != first.state.name {
                whole += 1;
                sea.comes_back(Some(&found.name), &after);
                // As if it had never come that far, for the steps that follow.
                sea.target().remove(&found.name).unwrap();
            }
        }
        if step % 8 == 1 {
            sea.comes_back(Some(&first.state.name), &before);
        }
        if made.is_ok() {
            assert!(step > 8, "{step}");
            break;
        }
    }
    assert!(whole >= 1);
    // The next one goes on with what is there.
    let made = sea.open().make(&sea.store, &NoFolders, NOW + HOUR, &GO);
    let made = made.unwrap();
    assert!(made.new && made.written < 500_000, "{made:?}");
    sea.comes_back(None, &after);
    sea.comes_back(Some(&first.state.name), &before);
}

#[test]
fn a_bucket_that_is_cut_off_has_only_whole_states() {
    cut_off_anywhere(Sea::s3());
}

#[test]
fn a_server_that_is_cut_off_has_only_whole_states() {
    cut_off_anywhere(Sea::sftp());
}

/// The line breaks in the middle of a pack, and not between two questions.
#[test]
fn half_a_file_is_never_taken_for_a_whole_one() {
    let mut sea = Sea::sftp();
    let mut backup = sea.open();
    let Shelf::Disk(disk) = &sea.shelf else {
        unreachable!()
    };
    let disk = disk.clone();
    for bytes in [10_000, 100_000, 1_500_000, 3_000_000] {
        disk.now().breaks_after = Some(bytes);
        // It tries again by itself, on a new connection.
        let at = NOW + bytes as i64;
        put(&sea.store, "inbox", "same", &noise(bytes as u64, 3_000_000));
        backup.make(&sea.store, &NoFolders, at, &GO).unwrap();
        assert!(disk.now().breaks_after.is_none(), "{bytes}");
    }
    let checked = sea.open_elsewhere().check(true, &GO).unwrap();
    assert_eq!((checked.whole, checked.troubles), (4, vec![]));
    sea.comes_back(None, &everything(&sea.store));
}
