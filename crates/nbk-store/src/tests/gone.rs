//! The disk is taken away while the store is open, for real: a small disk that is
//! one file, detached by force. Every file that was open on it is of no use from
//! then on.
//!
//! Each of these runs in a program of its own. SQLite knows files by the numbers of
//! their disk and of themselves, and a Mac gives the number of a disk that is gone to
//! the next one. So for as long as a store on such a disk is open, a store on a new
//! disk in the same program can be taken for it. It is then "locked", or its log ends
//! too early (522). The tests that cut the power met that when they ran beside these.
//!
//! Only a Mac can make a small disk without asking for a password.

use super::kill::{finish, start};
use super::kinds::*;
use super::power::{SmallDisk, hdiutil, place_for_disks};
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Change, Query, json};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// So many that they are not all in memory.
const FILES: usize = 1500;

/// Everything there is to read, or the first thing that went wrong.
fn read_all(store: &Store) -> crate::Result<Vec<String>> {
    let mut out = vec![format!("{:?}", store.entry("top")?)];
    for entry in store.children("top", None, 9999)? {
        out.push(format!("{entry:?} {:?}", store.versions(&entry.id)?));
        if let Some(blob) = store.contents(&entry.id)?.it {
            let mut text = Vec::new();
            let mut from = store.read_blob(&blob.id)?;
            from.read_to_end(&mut text).map_err(|e| Error::Disk {
                file: blob.id,
                why: e.to_string(),
            })?;
            out.push(format!("{text:?}"));
        }
    }
    out.push(format!(
        "{:?}",
        store.records("list", &Query::of("thing", 9999))?
    ));
    out.push(format!("{:?}", store.changes(0, 9999)?));
    Ok(out)
}

/// Puts a thing in the list.
fn put(id: &str) -> Save {
    let one = Change::Put(thing(id, json!({ "title": id })));
    save(
        "list",
        things(),
        by(5, ""),
        Base::Touched(i64::MAX),
        vec![one],
    )
}

/// An error that says something about the organization would be a lie: that there is
/// no such thing, or that somebody may not.
#[track_caller]
fn is_about_the_disk<T: std::fmt::Debug>(answer: crate::Result<T>) {
    match answer {
        Err(Error::Disk { .. } | Error::Missing { .. } | Error::Damaged { .. }) => {}
        other => panic!("the disk is gone, and the answer is {other:?}"),
    }
}

#[test]
fn nothing_is_confirmed_and_nothing_is_wrong_while_the_disk_is_gone() {
    let home = place_for_disks();
    finish(start("store: gone", home.path(), &[]));
}

/// Runs in the child.
pub fn gone(home: &Path) {
    let image = home.join("disk.dmg");
    let on = image.to_str().unwrap();
    hdiutil(&[
        "create", "-size", "300m", "-fs", "APFS", "-volname", "small", on,
    ]);
    let at = home.join("disk");
    let disk = SmallDisk::mount(&image, at.clone());
    let folder = at.join("store");
    let store = Store::open(&folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    let files = (0..FILES).map(|n| create(&format!("n{n}"), Some("top"), page(), by(2, "")));
    store.create_all(files.collect()).unwrap();
    store
        .create(create("list", Some("top"), things(), by(3, "")))
        .unwrap();
    for n in 0..20 {
        let held = store.put_blob("text", &mut format!("text {n}").as_bytes());
        let (held, node) = (held.unwrap(), format!("n{n}"));
        let base = Base::Whole(store.entry(&node).unwrap().rev);
        let text = vec![Change::Contents(held.blob().clone())];
        let mut write = save(&node, page(), by(4, ""), base, text);
        write.blobs = vec![held];
        store.save(write).unwrap();
        store.save(put(&format!("t{n}"))).unwrap();
    }
    assert_eq!(store.disk(), DiskIs::There);
    let before = read_all(&store).unwrap();

    hdiutil(&["detach", "-force", at.to_str().unwrap()]);
    let began = Instant::now();
    for n in 0..50 {
        let new = create(&format!("late{n}"), Some("top"), page(), by(9, ""));
        is_about_the_disk(store.create(new));
        let new = create(&format!("later{n}"), Some("top"), things(), by(9, ""));
        is_about_the_disk(store.create(new));
        is_about_the_disk(store.save(put(&format!("late{n}"))));
        is_about_the_disk(store.put_blob("text", &mut &b"late"[..]));
        // What it still has in memory is right. Anything else is an error, and never
        // that there is less than there was.
        match read_all(&store) {
            Ok(now) => assert!(now == before, "it reads something else"),
            now => is_about_the_disk(now),
        }
        is_about_the_disk(store.clean_up());
        assert!(matches!(store.disk(), DiskIs::Gone { .. }));
    }
    assert!(
        began.elapsed() < Duration::from_secs(60),
        "it waits for something"
    );

    // Back at the same place. What was open does not work any more.
    std::fs::remove_dir(&at).ok();
    let again = SmallDisk::mount(&image, at);
    assert_eq!(store.disk(), DiskIs::Back);
    is_about_the_disk(store.put_blob("text", &mut &b"late"[..]).and_then(|_| {
        let new = create("late", Some("top"), page(), by(9, ""));
        store.create(new)
    }));
    drop(store);
    let store = Store::open(&folder).unwrap();
    assert_eq!(store.disk(), DiskIs::There);
    let now = read_all(&store).unwrap();
    assert!(now == before, "something else is there now");
    store
        .create(create("new", Some("top"), page(), by(10, "")))
        .unwrap();
    drop(store);
    drop((again, disk));
}

/// What the program that lost the disk has in its log, and the other computer in its
/// own.
const HOW: &str = "NBK_HOW";
/// How many pages there are in the store that is used elsewhere.
const PAGES: usize = 300;

/// A disk that loses its place and gets another one, or the same one again. Every
/// file that is open on it is lost each time, as with a cable that is pulled. It
/// keeps its number, which it otherwise only does if no other disk took it.
struct Pulled(String);

impl Pulled {
    fn new(at: &Path) -> Self {
        let said = Command::new("df").arg(at).output().unwrap().stdout;
        let said = String::from_utf8(said).unwrap();
        let device = said.lines().nth(1).and_then(|l| l.split(' ').next());
        let it = Self(device.unwrap().to_owned());
        it.diskutil(&["unmount", "force"]);
        it
    }

    fn diskutil(&self, args: &[&str]) {
        let done = Command::new("diskutil").args(args).arg(&self.0).output();
        let done = done.unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{args:?}: {said}");
    }

    fn put(&self, at: &Path) {
        std::fs::create_dir_all(at).unwrap();
        self.diskutil(&["mount", "nobrowse", "-mountPoint", at.to_str().unwrap()]);
    }
}

impl Drop for Pulled {
    fn drop(&mut self) {
        let mut detach = Command::new("hdiutil");
        let _ = detach.args(["detach", "-force", &self.0]).output();
    }
}

/// Gives a page another name, of the same length as the one before.
fn rename(store: &Store, n: usize, word: &str) {
    let node = format!("n{n}");
    let to = To::Place {
        parent: "top".into(),
        name: format!("{word} {n:04}"),
    };
    let edit = Edit {
        base: store.entry(&node).unwrap().rev,
        node,
        by: by(20, ""),
        to,
        said: vec![],
        tell: vec![],
    };
    store.edit(edit).unwrap();
}

/// How many of them get another name there.
fn renamed(how: &str) -> usize {
    if how == "little" { 9 } else { PAGES }
}

/// Runs in a program of its own, as on another computer: pages get another name. It
/// ends without closing the store, so there is a log.
pub fn elsewhere(folder: &Path) {
    let how = std::env::var(HOW).unwrap();
    let first = if how == "short" { PAGES - 3 } else { 3 };
    let store = Store::open(folder).unwrap();
    (0..first).for_each(|n| rename(&store, n, "newer"));
    drop(store);
    let store = Store::open(folder).unwrap();
    (first..renamed(&how)).for_each(|n| rename(&store, n, "newer"));
    std::process::exit(0);
}

/// A disk goes away, is used by another computer, and comes back while the program
/// that had it still runs. What that one remembers of its files is wrong now. It
/// must neither tell it to anybody, nor write any of it to the disk.
///
/// - With a short log from the other computer, it looks for things after its end.
/// - With a long one there is something at every place, and it is something else.
/// - If the program had little in its own log, not even the first page of the file is
///   in it, and nothing looks strange.
#[test]
fn a_disk_that_was_used_elsewhere_is_left_alone() {
    for how in ["short", "long", "little"] {
        let home = place_for_disks();
        finish(start("store: used elsewhere", home.path(), &[(HOW, how)]));
    }
}

/// Runs in the child.
pub fn used_elsewhere(home: &Path) {
    let image = home.join("disk.dmg");
    let on = image.to_str().unwrap();
    hdiutil(&[
        "create", "-size", "300m", "-fs", "APFS", "-volname", "small", on,
    ]);
    let at = home.join("disk");
    let disk = SmallDisk::mount(&image, at.clone());
    let folder = at.join("store");
    let store = Store::open(&folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    for n in 0..PAGES {
        let new = create(&format!("n{n}"), Some("top"), page(), by(2, ""));
        store.create(new).unwrap();
    }
    (0..PAGES).for_each(|n| rename(&store, n, "older"));
    let mut last = 1 + 3 * PAGES as i64;
    if std::env::var(HOW).is_ok_and(|how| how == "little") {
        // Once the log is long, all of it goes into the file, and it starts over.
        let start = || std::fs::read(folder.join("org.db-wal")).unwrap()[..32].to_vec();
        let (was, mut n) = (start(), 0);
        while start() == was {
            rename(&store, n % PAGES, "small");
            n += 1;
        }
        (0..3).for_each(|n| rename(&store, n, "again"));
        last += n as i64 + 3 - (PAGES - renamed("little")) as i64;
    }
    let ids = |path: &Path| path.metadata().map(|it| (it.dev(), it.ino())).ok();
    let was = ids(&folder.join("org.db"));
    let pulled = Pulled::new(&at);

    let there = home.join("other");
    pulled.put(&there);
    let how = std::env::var(HOW).unwrap();
    let there = there.join("store");
    finish(start("store: elsewhere", &there, &[(HOW, &how)]));
    pulled.diskutil(&["unmount", "force"]);
    pulled.put(&at);
    assert_eq!(
        ids(&folder.join("org.db")),
        was,
        "SQLite can tell them apart"
    );

    let names = |store: &Store| -> crate::Result<Vec<String>> {
        let all = store.all_children("top", None, 9999)?;
        Ok(all.into_iter().map(|entry| entry.name).collect())
    };
    let newer = |all: &[String]| all.iter().filter(|name| name.starts_with("newer")).count();
    let (mut wrong, mut answers, mut single) = (Vec::new(), Vec::new(), Vec::new());
    for n in 0..20 {
        // Several at once, so that there are not enough connections from before.
        let all: Vec<_> = std::thread::scope(|scope| {
            let all: Vec<_> = (0..12).map(|_| scope.spawn(|| names(&store))).collect();
            all.into_iter().map(|one| one.join().unwrap()).collect()
        });
        for read in all {
            match read {
                Ok(now) => answers.push(now),
                Err(e) => is_about_the_disk::<()>(Err(e)),
            }
        }
        for id in (0..PAGES).map(|n| format!("n{n}")) {
            match store.entry(&id) {
                Ok(entry) => single.push((id, entry.name)),
                Err(e) => is_about_the_disk::<()>(Err(e)),
            }
        }
        // As a backup does.
        match store.moment().map(|moment| moment.last_change()) {
            Ok(now) if now == last => {}
            Ok(now) => wrong.push(format!("backup {n}: the last change is {now}, not {last}")),
            Err(e) => is_about_the_disk::<()>(Err(e)),
        }
        for kind in [page(), things()] {
            let new = create(&format!("late{n}"), Some("top"), kind, by(30, ""));
            if store.create(new).is_ok() {
                wrong.push(format!("write {n}: it is confirmed"));
            }
        }
    }
    drop(store);
    // Everything from elsewhere is there, whatever the old program did at its end.
    let store = Store::open(&folder);
    match store.and_then(|store| Ok((names(&store)?, store))) {
        Ok((now, store)) => {
            let (all, new) = (now.len(), newer(&now));
            if (all, new) != (PAGES, renamed(&how)) {
                wrong.push(format!("AFTER: {all} names, {new} of them from elsewhere"));
            }
            for answer in answers.iter().filter(|answer| **answer != now) {
                let (all, new) = (answer.len(), newer(answer));
                wrong.push(format!("read: {all} names, {new} of them from elsewhere"));
            }
            for (id, name) in single {
                let now = store.entry(&id).unwrap().name;
                if name != now {
                    wrong.push(format!("read: {id} is {name:?}, and really {now:?}"));
                }
            }
            if let Err(e) = store.moment().unwrap().check_database("org.db") {
                wrong.push(format!("AFTER: {e}"));
            }
        }
        Err(e) => wrong.push(format!("AFTER: {e}")),
    }
    let many = wrong.len();
    wrong.truncate(12);
    assert!(wrong.is_empty(), "{how}, {many} wrong: {wrong:#?}");
    drop((pulled, disk));
}
