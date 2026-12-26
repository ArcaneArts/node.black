//! Cuts the power, as far as a program can.
//!
//! The store is on a small disk that is really one file. A copy of that file,
//! made in one step while several writers are at work, is what would be on the
//! disk if the power had gone at that moment: what programs had handed over to
//! the system, and the system had not handed over to the disk, is not in it.
//!
//! What this cannot show: a disk that keeps writes in its own memory, or does
//! them in another order. `NBK_CUTS=200` cuts that many times.
//!
//! Only a Mac can make a small disk without asking for a password.

use super::crowd::{WRITERS, look_between, prepare};
use super::faults::BROKEN;
use super::kill::{chance, start};
use super::kinds::*;
use crate::types::*;
use crate::{Secret, Storage, Store};
use std::os::unix::fs::MetadataExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Not wherever tests usually are: that may be a disk in memory, and the system
/// does not mount a disk that is a file on such a one.
pub fn place_for_disks() -> tempfile::TempDir {
    tempfile::tempdir_in("/private/tmp").unwrap()
}

/// A disk in a file, and where it is mounted.
pub struct SmallDisk(PathBuf);

pub fn hdiutil(args: &[&str]) {
    let done = Command::new("hdiutil").args(args).output().unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{args:?}: {said}");
}

impl SmallDisk {
    pub fn mount(image: &Path, at: PathBuf) -> Self {
        std::fs::create_dir(&at).unwrap();
        hdiutil(&[
            "attach",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
            at.to_str().unwrap(),
            image.to_str().unwrap(),
        ]);
        Self(at)
    }
}

impl Drop for SmallDisk {
    fn drop(&mut self) {
        // A test may have taken it away. Then this is a folder on another disk.
        let disk = |path: &Path| path.metadata().map(|it| it.dev()).ok();
        if disk(&self.0) == self.0.parent().and_then(disk) {
            return;
        }
        let mut detach = Command::new("hdiutil");
        let _ = detach.args(["detach", "-force"]).arg(&self.0).output();
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// How many changes each writer has written down with this word. Nobody tries one
/// twice here, so counting lines is enough, and quick.
fn count(journal: &Path, word: &str) -> [usize; WRITERS] {
    let mut all = [0; WRITERS];
    let text = std::fs::read_to_string(journal).unwrap_or_default();
    for line in text.lines() {
        // The last line may be only half there.
        let who = line.strip_prefix(word).and_then(|l| l.strip_prefix(" ["));
        let whole = who.filter(|who| who.ends_with(']'));
        if let Some((who, _)) = whole.and_then(|who| who.split_once(',')) {
            all[who.parse::<usize>().unwrap()] += 1;
        }
    }
    all
}

/// Cuts the power so many times, and says what was wrong afterwards.
fn cut(times: usize, flaw: &str) -> Vec<String> {
    let home = place_for_disks();
    let image = home.path().join("disk.dmg");
    let on = image.to_str().unwrap();
    hdiutil(&[
        "create", "-size", "600m", "-fs", "APFS", "-volname", "small", on,
    ]);
    let disk = SmallDisk::mount(&image, home.path().join("disk"));
    let real = disk.0.join("store");
    std::fs::create_dir(&real).unwrap();
    prepare(&real);
    // That the folder of the store is there at all is up to whoever made it.
    std::fs::File::open(&disk.0).unwrap().sync_all().unwrap();
    // The journal is not on that disk, so it knows everything.
    let folder = home.path().join("work");
    std::fs::create_dir(&folder).unwrap();
    std::os::unix::fs::symlink(&real, folder.join("store")).unwrap();

    let mut child = start("store: crowd", &folder, &[(BROKEN, flaw)]);
    let journal = folder.join("journal");
    let confirmed = || count(&journal, "confirmed");
    let mut wrong = Vec::new();
    for number in 0..times {
        // Wait for something to happen, and then a little longer.
        let enough = confirmed().iter().sum::<usize>() + 5 + chance(40);
        while confirmed().iter().sum::<usize>() < enough {
            let ended = child.try_wait().unwrap();
            assert!(ended.is_none(), "it ended by itself: {ended:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_micros(chance(20_000) as u64));
        let copy = home.path().join(format!("cut {number}.dmg"));
        let before = confirmed();
        // On APFS this is one step, however large the file is.
        std::fs::copy(&image, &copy).unwrap();
        let after = count(&journal, "trying");
        let left = SmallDisk::mount(&copy, home.path().join(format!("cut {number}")));
        let looked = catch_unwind(AssertUnwindSafe(|| {
            look_between(&left.0.join("store"), &before, &after);
        }));
        if let Err(panic) = looked {
            let said = panic.downcast_ref::<String>().cloned();
            wrong.push(format!("cut {number}: {}", said.unwrap_or_default()));
        }
        drop(left);
        std::fs::remove_file(copy).unwrap();
    }
    child.kill().unwrap();
    child.wait().unwrap();
    wrong
}

/// A secret is confirmed, and the power goes right then. The key was made for it
/// a moment before.
#[test]
fn a_power_cut_after_the_first_secret_keeps_the_key() {
    let home = place_for_disks();
    let image = home.path().join("disk.dmg");
    let on = image.to_str().unwrap();
    hdiutil(&[
        "create", "-size", "100m", "-fs", "APFS", "-volname", "small", on,
    ]);
    let disk = SmallDisk::mount(&image, home.path().join("disk"));
    let folder = disk.0.join("store");
    let store = Store::open(&folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    std::fs::File::open(&disk.0).unwrap().sync_all().unwrap();
    let edit = Edit {
        node: "top".into(),
        by: by(2, ""),
        base: 1,
        to: To::Secret {
            name: "mail".into(),
            secret: Some(Secret::new("a password")),
        },
        said: vec![],
        tell: vec![],
    };
    store.edit(edit).unwrap();
    let copy = home.path().join("cut.dmg");
    std::fs::copy(&image, &copy).unwrap();
    let left = SmallDisk::mount(&copy, home.path().join("cut"));
    let after = Store::open(&left.0.join("store")).unwrap();
    let secret = after.secret("top", "mail").unwrap().unwrap();
    assert_eq!(secret.reveal(), b"a password");
}

#[test]
fn a_power_cut_at_a_random_moment_loses_nothing() {
    let times = std::env::var("NBK_CUTS").map_or(6, |n| n.parse().unwrap());
    assert_eq!(cut(times, ""), Vec::<String>::new());
}

/// Killing the program never notices this one, because the system still finishes
/// its writes.
#[test]
fn a_power_cut_notices_a_store_that_never_flushes() {
    assert_ne!(cut(6, "does not flush at all"), Vec::<String>::new());
}
