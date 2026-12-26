//! What was kept there comes back, and nobody else can read it.

use crate::org::*;
use crate::sea::*;
use nbk_mount::stand_in::PASSWORD;
use nbk_safe::NoFolders;
use std::time::{Duration, Instant};

#[test]
fn everything_comes_back_from_another_computer() {
    for mut sea in Sea::both() {
        let mut backup = sea.open();
        let first = backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
        let before = everything(&sea.store);
        put(&sea.store, "calendar", "later", b"later");
        std::fs::write(sea.home.path().join("org/folders/code/HEAD"), "other").unwrap();
        let second = backup
            .make(&sea.store, &NoFolders, NOW + HOUR, &GO)
            .unwrap();
        // Only what is new is sent.
        assert!(first.written > 4_000_000, "{first:?}");
        assert!(second.new && second.written < 300_000, "{second:?}");
        let third = backup.make(&sea.store, &NoFolders, NOW + 2 * HOUR, &GO);
        assert!(!third.unwrap().new, "nothing had changed");

        let mut checking = sea.open_elsewhere();
        let checked = checking.check(true, &GO).unwrap();
        assert_eq!((checked.states, checked.whole), (2, 2));
        assert_eq!(checked.troubles, Vec::<String>::new());
        assert!(checked.bytes > 4_000_000);
        sea.comes_back(None, &everything(&sea.store));
        sea.comes_back(Some(&first.state.name), &before);

        // It is in its folder, and what others have there is as it was.
        let there = sea.all_there();
        assert!(there.contains("of theirs"));
        for secret in ["calendar", "Event 7", "very secret", "refs/heads", PASSWORD] {
            assert!(!there.contains(secret), "{secret}");
        }
        let half = there.lines().filter(|line| line.contains("/new/"));
        // Only the folder itself.
        assert!(half.clone().all(|line| line.ends_with("/new/")), "{half:?}");
    }
}

/// Many answers are slow, so nobody asks for each piece alone.
#[test]
fn a_restore_asks_little() {
    let mut sea = Sea::s3();
    let mut backup = sea.open();
    backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
    let packs = sea.bucket().now().names("backup/packs/").len();
    sea.bucket().now().asked.clear();
    sea.comes_back(None, &everything(&sea.store));
    let asked = sea.bucket().now().asked.len();
    assert!(
        asked <= packs * 4 + 8,
        "{asked} questions for {packs} packs"
    );
}

/// Nobody can work in the folder of a repository while it is read. That may not
/// take as long as sending it.
#[test]
fn a_slow_server_keeps_nobody_from_working() {
    struct Timed(std::sync::Mutex<Duration>);
    impl nbk_safe::StillFolders for Timed {
        fn while_still(&self, _: &str, read: &mut dyn FnMut()) -> Result<(), String> {
            let began = Instant::now();
            read();
            *self.0.lock().unwrap() += began.elapsed();
            Ok(())
        }
    }
    let mut sea = Sea::s3();
    let mut backup = sea.open();
    let large = noise(77, 90 << 20);
    std::fs::write(sea.home.path().join("org/folders/code/large"), large).unwrap();
    // The queue in memory is full long before all of that is there.
    sea.bucket().now().speed = 16 << 20;
    let timed = Timed(Default::default());
    let began = Instant::now();
    backup.make(&sea.store, &timed, NOW, &GO).unwrap();
    let (all, still) = (began.elapsed(), *timed.0.lock().unwrap());
    // Nothing that waited on the disk is left there.
    let left: Vec<_> = std::fs::read_dir(sea.remember())
        .unwrap()
        .map(|one| one.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".waiting"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
    let sent = all.saturating_sub(still);
    assert!(
        sent > Duration::from_millis(700),
        "{all:?}, of that still {still:?}"
    );
    sea.bucket().now().speed = 0;
    sea.comes_back(None, &everything(&sea.store));
}
