//! Backups that go on by themselves, and what is said when they do not.

use crate::org::*;
use crate::places::{HOUR, NOW};
use nbk_safe::{Error, Keeper, News, NoFolders, StillFolders};
use nbk_store::Store;
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

static GO: AtomicBool = AtomicBool::new(false);
const MINUTE: i64 = HOUR / 60;

struct Kept {
    home: tempfile::TempDir,
    store: Store,
    keeper: Keeper,
    now: Cell<i64>,
}

impl Kept {
    fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        let here = home.path().join("here");
        let (store, keeper) = (make(&here), Keeper::new(&here));
        let now = Cell::new(NOW);
        Self {
            home,
            store,
            keeper,
            now,
        }
    }

    fn place(&self) -> PathBuf {
        self.home.path().join("place")
    }

    /// Some time later, the way the server looks every few seconds.
    fn after(&self, minutes: i64) -> Vec<News> {
        self.now.set(self.now.get() + minutes * MINUTE);
        let now = || self.now.get();
        self.keeper.run(&self.store, &NoFolders, &now, &GO).unwrap()
    }

    fn states(&self) -> usize {
        self.keeper.states(&self.place()).unwrap().len()
    }

    fn status(&self) -> nbk_safe::Status {
        self.keeper.status().unwrap().remove(&self.place()).unwrap()
    }
}

#[test]
fn a_backup_is_made_when_it_is_due() {
    let kept = Kept::new();
    assert_eq!(kept.after(0), [], "nobody asked for any");
    kept.keeper.add(&kept.place(), 60).unwrap();
    assert_eq!(kept.states(), 0);
    kept.after(0);
    assert_eq!(kept.states(), 1);
    put(&kept.store, "calendar", "one", b"one");
    kept.after(59);
    assert_eq!(kept.states(), 1);
    kept.after(1);
    assert_eq!((kept.states(), kept.status().good), (2, Some(NOW + HOUR)));
    // Nothing happened, so there is no new state, and still it is known to be good.
    kept.after(60);
    assert_eq!(
        (kept.states(), kept.status().good),
        (2, Some(NOW + 2 * HOUR))
    );
    // Somebody does not want to wait.
    put(&kept.store, "calendar", "two", b"two");
    kept.after(1);
    assert_eq!(kept.states(), 2);
    kept.keeper.ask().unwrap();
    kept.after(0);
    assert_eq!(kept.states(), 3);
    put(&kept.store, "calendar", "three", b"three");
    kept.after(1);
    assert_eq!(kept.states(), 3, "asked once, made once");
    // The clock was set back a year. It does not stop for a year.
    // The new state still counts as the newest, right after the last one, and takes
    // its place, because only one stays for an hour.
    kept.after(-365 * 24 * 60);
    assert_eq!(kept.status().good, Some(kept.now.get()));
    assert_eq!(kept.states(), 3);
    assert!(kept.keeper.forget(&kept.place()).unwrap());
    assert!(!kept.keeper.forget(&kept.place()).unwrap());
    put(&kept.store, "calendar", "four", b"four");
    kept.after(600);
    assert_eq!(kept.states(), 3);
}

#[test]
fn one_notice_when_it_stops_working() {
    let kept = Kept::new();
    kept.keeper.add(&kept.place(), 60).unwrap();
    assert_eq!(kept.after(0), []);
    let away = kept.home.path().join("away");
    std::fs::rename(kept.place(), &away).unwrap();
    assert_eq!(kept.after(60), [], "it may only be a moment");
    let mut news = Vec::new();
    for _ in 0..40 {
        news.extend(kept.after(5));
    }
    let [News::Stopped { place, why }] = &news[..] else {
        panic!("{news:?}")
    };
    assert!(*place == kept.place() && why.contains("connected"), "{why}");
    assert!(kept.status().failing.is_some());
    // Plugged in again, it goes on within minutes, and nobody has to hear of that.
    std::fs::rename(&away, kept.place()).unwrap();
    put(&kept.store, "calendar", "one", b"one");
    assert_eq!(kept.after(5), []);
    assert_eq!((kept.states(), kept.status().failing), (2, None));
    // The next time is news again.
    std::fs::rename(kept.place(), &away).unwrap();
    let news: Vec<_> = (0..40).flat_map(|_| kept.after(5)).collect();
    assert_eq!(news.len(), 1, "{news:?}");
}

/// Somebody asks for a backup while one is being made, a minute after it began.
struct Asks<'a>(&'a Keeper, AtomicI64);

impl StillFolders for Asks<'_> {
    fn while_still(&self, _: &str, copy: &mut dyn FnMut()) -> Result<(), String> {
        copy();
        self.1.fetch_add(MINUTE, Ordering::SeqCst);
        self.0.ask().map_err(|e| e.to_string())
    }
}

#[test]
fn whoever_asks_while_one_is_made_gets_another() {
    let kept = Kept::new();
    kept.keeper.add(&kept.place(), 60).unwrap();
    let asks = Asks(&kept.keeper, AtomicI64::new(NOW));
    let now = || asks.1.load(Ordering::SeqCst);
    let run = |folders: &dyn StillFolders| {
        let news = kept.keeper.run(&kept.store, folders, &now, &GO);
        assert_eq!(news.unwrap(), []);
        (kept.status().began.unwrap(), kept.status().tried.unwrap())
    };
    let (began, ended) = run(&asks);
    let asked = now();
    assert!(began < asked && ended >= asked, "{began} {asked} {ended}");
    // Nothing is due yet, and still there is one that begins after that.
    assert!(run(&NoFolders).0 >= asked);
}

/// A folder of a repository that is never still.
struct Busy;

impl StillFolders for Busy {
    fn while_still(&self, _: &str, _: &mut dyn FnMut()) -> Result<(), String> {
        Err("somebody pushes all the time".into())
    }
}

#[test]
fn what_is_wrong_here_is_said_once() {
    let kept = Kept::new();
    kept.keeper.add(&kept.place(), 60).unwrap();
    kept.after(0);
    let now = || kept.now.get();
    let run = |hours: i64| {
        kept.now.set(kept.now.get() + hours * HOUR);
        put(&kept.store, "calendar", "one", now().to_string().as_bytes());
        kept.keeper.run(&kept.store, &Busy, &now, &GO).unwrap()
    };
    let news = run(1);
    let [News::Damaged { what, .. }] = &news[..] else {
        panic!("{news:?}")
    };
    assert!(what.contains("never still") && what.contains("as it was before"));
    assert_eq!(run(1), []);
    assert_eq!(kept.states(), 3, "the rest is safe all the same");
}

#[test]
fn a_place_that_is_lost_with_the_organization_is_no_backup() {
    let kept = Kept::new();
    let here = kept.home.path().join("here");
    for bad in [here.join("backups"), here.clone(), kept.home.path().into()] {
        let refused = kept.keeper.add(&bad, 60);
        assert!(
            matches!(refused, Err(Error::Refused(_))),
            "{bad:?}: {refused:?}"
        );
    }
    assert!(!here.join("backups").exists());
    assert_eq!(kept.keeper.wishes().unwrap().places, []);
    // Another organization has its backup there.
    let other = Kept::new();
    other.keeper.add(&other.place(), 60).unwrap();
    let taken = kept.keeper.add(&other.place(), 60);
    assert_eq!(taken, Err(Error::WrongKey));
}
