//! Servers that are busy, full, gone, or tell old news.

use crate::org::*;
use crate::sea::*;
use nbk_safe::{Backup, Error, Keeper, News, NoFolders, Places, StillFolders, restore};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

#[test]
fn a_server_that_fails_now_and_then_is_asked_again() {
    let mut sea = Sea::s3();
    let mut backup = sea.open();
    sea.bucket().now().trips = 4;
    backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
    for n in 0..12 {
        put(&sea.store, "calendar", &format!("n{n}"), &noise(n, 900_000));
    }
    backup
        .make(&sea.store, &NoFolders, NOW + HOUR, &GO)
        .unwrap();
    let checked = sea.open_elsewhere().check(true, &GO).unwrap();
    assert_eq!((checked.whole, checked.troubles), (2, vec![]));
    sea.comes_back(None, &everything(&sea.store));
}

#[test]
fn a_server_that_is_full_says_so_and_keeps_what_it_has() {
    for mut sea in Sea::both() {
        let mut backup = sea.open();
        backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
        let before = everything(&sea.store);
        let room = |more: Option<usize>| match &sea.shelf {
            Shelf::Bucket(bucket) => {
                let now = bucket.now().size();
                bucket.now().room = more.map(|more| now + more as u64);
            }
            Shelf::Disk(disk) => {
                let now = disk.now().size();
                disk.now().room = more.map(|more| now + more);
            }
        };
        room(Some(2_000_000));
        for n in 0..12 {
            put(&sea.store, "calendar", &format!("n{n}"), &noise(n, 900_000));
        }
        let made = backup.make(&sea.store, &NoFolders, NOW + HOUR, &GO);
        let said = made.unwrap_err().to_string();
        assert!(said.contains("full") || said.contains("no room"), "{said}");
        sea.comes_back(None, &before);
        // Somebody made room. The same one goes on.
        room(None);
        backup
            .make(&sea.store, &NoFolders, NOW + HOUR, &GO)
            .unwrap();
        sea.comes_back(None, &everything(&sea.store));
    }
}

#[test]
fn a_server_that_is_gone_is_said_once_and_tried_again() {
    let mut sea = Sea::s3();
    let keeper = Keeper::new(&sea.home.path().join("org")).with(sea.doors());
    let path = keeper.add_away(sea.way.clone(), 60).unwrap();
    let time = Cell::new(NOW);
    let now = || time.get();
    let after = |sea: &Sea, minutes: i64| {
        time.set(time.get() + minutes * HOUR / 60);
        keeper.run(&sea.store, &NoFolders, &now, &GO).unwrap()
    };
    assert_eq!(after(&sea, 0), []);
    assert_eq!(keeper.states(&path).unwrap().len(), 1);
    sea.end();
    let mut news = after(&sea, 60);
    assert_eq!(news, [], "it may only be a moment");
    for _ in 0..30 {
        news.extend(after(&sea, 5));
    }
    let [News::Stopped { place, why }] = &news[..] else {
        panic!("{news:?}")
    };
    assert!(*place == path && why.contains("does not answer"), "{why}");
    sea.start();
    put(&sea.store, "calendar", "one", b"one");
    assert_eq!(after(&sea, 5), []);
    assert_eq!(keeper.states(&path).unwrap().len(), 2);
    assert_eq!(keeper.status().unwrap()[&path].failing, None);
    // Somebody emptied the bucket. That is said, and no new one begins by itself.
    let all = sea.bucket().now().names("backup/");
    all.iter().for_each(|key| sea.bucket().remove(key));
    after(&sea, 60);
    let status = keeper.status().unwrap().remove(&path).unwrap();
    let (_, why) = status.failing.unwrap();
    assert!(why.starts_with("there is no backup at s3+http://"), "{why}");
    assert_eq!(sea.bucket().now().names("backup/"), Vec::<String>::new());
}

/// Whatever a list leaves out or still has, no state loses anything.
#[test]
fn an_old_list_costs_nothing() {
    let mut sea = Sea::s3();
    let head = sea.home.path().join("org/folders/code/HEAD");
    let mut backup = sea.open();
    let mut expected = Vec::new();
    let real = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let start = real.unwrap().as_millis() as i64 - 60 * DAY;
    for n in 0..45_i64 {
        let at = start + n * DAY;
        sea.bucket().now().time = Some(at);
        // Every third day the same large thing is back, so a new state needs an old
        // pack that no state between them did.
        std::fs::write(
            &head,
            noise(1000 + (n % 3) as u64 * (n / 20 + 1) as u64, 600_000),
        )
        .unwrap();
        put(&sea.store, "inbox", "same", format!("{n}").as_bytes());
        sea.bucket().now().lags = [0, 1, 3, 7][n as usize % 4];
        let made = backup.make(&sea.store, &NoFolders, at, &GO).unwrap();
        assert!(made.new, "{n}");
        assert_eq!(made.troubles, Vec::<String>::new(), "{n}");
        expected.push((made.state.name, everything(&sea.store)));
        if n % 2 == 1 {
            let cleaned = backup.clean(at + HOUR).unwrap();
            assert_eq!(cleaned.missing, 0, "{n}");
        }
        if n % 5 == 0 {
            // Another computer that looks at the same time finds nothing wrong either.
            let checked = sea.open_elsewhere().check(false, &GO).unwrap();
            assert_eq!(checked.troubles, Vec::<String>::new(), "{n}");
        }
    }
    let full = sea.bucket().now().size();
    // Two days later everybody tells the same, and what nothing needs is gone.
    sea.bucket().now().lags = 0;
    for days in [46, 48, 50] {
        backup.clean(start + days * DAY).unwrap();
    }
    assert!(sea.bucket().now().size() < full);
    let checked = sea.open_elsewhere().check(true, &GO).unwrap();
    assert_eq!((checked.troubles, checked.states), (vec![], checked.whole));
    let left = sea.open_elsewhere().states().unwrap();
    assert!((28..40).contains(&left.len()), "{}", left.len());
    for found in left.iter().step_by(6).chain(left.last()) {
        let (_, expected) = expected
            .iter()
            .find(|(name, _)| *name == found.name)
            .unwrap();
        sea.comes_back(Some(&found.name), expected);
    }
}

/// Two servers with the same organization begin at the same place at once, or one
/// asks for the first file before it can be seen.
#[test]
fn a_backup_that_was_begun_is_never_begun_again() {
    for old in [false, true] {
        let mut sea = Sea::s3();
        sea.bucket().now().is_old = old;
        let mut one = sea.open();
        let about = |sea: &Sea| sea.target().get("backup.json", 0, 9999).unwrap();
        let was = about(&sea);
        // What somebody writes who did not see it.
        sea.target().put_new("backup.json", b"{}").unwrap();
        assert_eq!(about(&sea), was, "old: {old}");
        one.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
        sea.open();
        sea.comes_back(None, &everything(&sea.store));
    }
}

#[test]
fn a_damaged_pack_there_is_found_and_copied_again() {
    let mut sea = Sea::s3();
    let mut backup = sea.open();
    backup.make(&sea.store, &NoFolders, NOW, &GO).unwrap();
    let pack = sea.bucket().now().names("backup/packs/").remove(0);
    sea.bucket().now().damage(&pack);
    let checked = sea.open_elsewhere().check(true, &GO).unwrap();
    assert!(
        checked.troubles[0].contains("not what was written"),
        "{checked:?}"
    );
    drop(backup);
    let made = sea.open().make(&sea.store, &NoFolders, NOW + HOUR, &GO);
    assert!(made.unwrap().troubles[0].contains("copied again"));
    sea.comes_back(None, &everything(&sea.store));
}

/// The server ends while something is on its way, and has to be gone in a moment.
#[test]
fn ending_does_not_wait_for_a_slow_server() {
    let mut sea = Sea::s3();
    let mut backup = sea.open();
    sea.bucket().now().delay = Duration::from_secs(6);
    let stop = sea.stop.clone();
    let ends = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        Instant::now()
    });
    let made = backup.make(&sea.store, &NoFolders, NOW, &sea.stop);
    drop(backup);
    let took = ends.join().unwrap().elapsed();
    assert_eq!(made, Err(Error::Stopped));
    assert!(took < Duration::from_secs(2), "{took:?}");
}

/// A line that ends in the middle of a restore leaves nothing that looks whole.
#[test]
fn a_restore_that_is_cut_off_is_no_organization() {
    let mut sea = Sea::sftp();
    sea.open().make(&sea.store, &NoFolders, NOW, &GO).unwrap();
    let counting = Cut::new(sea.target(), i64::MAX, false);
    let backup = Backup::open(Box::new(counting.clone()), &sea.key, None).unwrap();
    let opened = i64::MAX + counting.asked();
    let into = tempfile::tempdir().unwrap();
    restore(&backup, &sea.key, None, &into.path().join("whole"), NOW).unwrap();
    let steps = i64::MAX + counting.asked();
    for after in opened + 2..=steps {
        let cut = Cut::new(sea.target(), after, false);
        let into = into.path().join(after.to_string());
        let backup = Backup::open(Box::new(cut), &sea.key, None).unwrap();
        assert!(restore(&backup, &sea.key, None, &into, NOW).is_err());
        if !into.exists() {
            continue; // It had not begun.
        }
        let opened = nbk_store::Store::open(&into).err();
        let refused = matches!(opened, Some(nbk_store::Error::Unfinished { .. }));
        assert!(refused, "after {after}: {opened:?}");
    }
}

/// The first backup to another server takes long, and the one on the disk beside it is
/// still made. Neither writes over what the other says.
#[test]
fn a_slow_server_does_not_keep_a_folder_waiting() {
    let sea = Sea::s3();
    let keeper = Keeper::new(&sea.home.path().join("org")).with(sea.doors());
    let away = keeper.add_away(sea.way.clone(), 60).unwrap();
    let folder = sea.home.path().join("copies");
    keeper.add(&folder, 60).unwrap();
    sea.bucket().now().delay = Duration::from_millis(1500);
    let run = |which, at| keeper.run_only(which, &sea.store, &NoFolders, &|| at, &GO);
    std::thread::scope(|scope| {
        let slow = scope.spawn(|| run(Places::Away, NOW).unwrap());
        for n in 0..3 {
            put(&sea.store, "inbox", "same", &[n]);
            run(Places::Here, NOW + i64::from(n) * HOUR).unwrap();
        }
        assert!(!slow.is_finished());
        assert_eq!(keeper.states(&folder).unwrap().len(), 3);
        assert_eq!(slow.join().unwrap(), []);
    });
    let status = keeper.status().unwrap();
    assert_eq!(status[&folder].good, Some(NOW + 2 * HOUR));
    assert_eq!(status[&away].good, Some(NOW));
    // Whoever does not want to wait means both.
    keeper.ask().unwrap();
    put(&sea.store, "inbox", "same", b"again");
    sea.bucket().now().delay = Duration::ZERO;
    keeper
        .run(&sea.store, &NoFolders, &|| NOW + 2 * HOUR + 1, &GO)
        .unwrap();
    let status = keeper.status().unwrap();
    assert_eq!(status[&folder].good, status[&away].good);
}

/// A backup that is on its way already lacks what changed since it began. Whoever asks
/// meanwhile gets another one, and can tell the two apart.
#[test]
fn whoever_asks_while_a_slow_one_is_sent_gets_another() {
    for mut sea in Sea::both() {
        let keeper = Keeper::new(&sea.home.path().join("org")).with(sea.doors());
        let path = keeper.add_away(sea.way.clone(), 60).unwrap();
        let time = AtomicI64::new(NOW);
        let now = || time.load(Ordering::Relaxed);
        let run = || keeper.run_only(Places::Away, &sea.store, &NoFolders, &now, &GO);
        // It waits in the middle of the folder of a repository, where a test can hold it.
        let held = Held::default();
        std::thread::scope(|scope| {
            let sending =
                scope.spawn(|| keeper.run_only(Places::Away, &sea.store, &held, &now, &GO));
            held.wait_until_there();
            put(&sea.store, "calendar", "too late", b"for that one");
            time.store(NOW + 1000, Ordering::Relaxed);
            keeper.ask().unwrap();
            held.go_on();
            sending.join().unwrap().unwrap();
        });
        let asked = NOW + 1000;
        let status = keeper.status().unwrap().remove(&path).unwrap();
        assert!(status.began < Some(asked) && status.tried >= Some(asked));
        time.store(asked + 1000, Ordering::Relaxed);
        run().unwrap();
        let status = keeper.status().unwrap().remove(&path).unwrap();
        assert!(status.began >= Some(asked), "{status:?}");
        sea.way.settings = keeper
            .wishes()
            .unwrap()
            .places
            .remove(0)
            .away
            .unwrap()
            .settings;
        sea.comes_back(None, &everything(&sea.store));
    }
}

/// Holds a backup where it reads the folder of a repository.
#[derive(Default)]
struct Held {
    there: AtomicBool,
    free: AtomicBool,
}

impl Held {
    fn wait_until_there(&self) {
        while !self.there.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn go_on(&self) {
        self.free.store(true, Ordering::SeqCst);
    }
}

impl StillFolders for Held {
    fn while_still(&self, _: &str, read: &mut dyn FnMut()) -> Result<(), String> {
        self.there.store(true, Ordering::SeqCst);
        while !self.free.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        read();
        Ok(())
    }
}
