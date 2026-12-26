//! People go on working while a backup is made.

use crate::org::*;
use crate::places::*;
use nbk_driver::Query;
use nbk_safe::{Backup, NoFolders, restore};
use nbk_store::{Delete, Key, Storage, Store};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

static GO: AtomicBool = AtomicBool::new(false);

#[test]
fn a_backup_in_the_middle_of_work_has_everything_from_before() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    let stop = AtomicBool::new(false);
    // How many changes of each writer were confirmed.
    let done: Vec<AtomicUsize> = (0..4).map(|_| AtomicUsize::new(0)).collect();
    let mut states = Vec::new();
    std::thread::scope(|scope| {
        for (writer, done) in done.iter().enumerate() {
            let (store, stop) = (&store, &stop);
            scope.spawn(move || {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    let text = format!("writer {writer} change {n}");
                    let list = ["calendar", "inbox"][n % 2];
                    put(store, list, &format!("w{writer}n{n}"), text.as_bytes());
                    if writer == 0 {
                        // Nodes come and go as well, with a file each.
                        let id = format!("short{n}");
                        create(store, &id, Some("top"), list_kind());
                        put(store, &id, "one", text.as_bytes());
                        if n % 2 == 0 {
                            let base = store.entry(&id).unwrap().rev;
                            let (by, said) = (by(3), vec![]);
                            let node = id;
                            store
                                .delete(Delete {
                                    node,
                                    by,
                                    base,
                                    said,
                                })
                                .unwrap();
                        }
                        let _ = store.clean_up();
                    }
                    n += 1;
                    done.store(n, Ordering::SeqCst);
                }
            });
        }
        for n in 0..6 {
            // Each writer gets somewhere in between.
            let sum = || {
                done.iter()
                    .map(|done| done.load(Ordering::SeqCst))
                    .sum::<usize>()
            };
            let start = sum();
            while sum() < start + 12 {
                std::thread::yield_now();
            }
            let before: Vec<_> = done
                .iter()
                .map(|done| done.load(Ordering::SeqCst))
                .collect();
            let made = backup
                .make(&store, &NoFolders, NOW + n * HOUR, &GO)
                .unwrap();
            assert_eq!(made.troubles, Vec::<String>::new());
            states.push((made.state.name, before));
        }
        stop.store(true, Ordering::Relaxed);
    });
    let backup = place.open_elsewhere(&key);
    for (name, before) in states {
        let into = place.home.path().join(name.replace('/', " "));
        let restored = restore(&backup, &key, Some(&name), &into, NOW).unwrap();
        assert_eq!(restored.troubles, Vec::<String>::new());
        let store = Store::open(&into).unwrap();
        for (writer, done) in before.iter().enumerate() {
            for n in 0..*done {
                let list = ["calendar", "inbox"][n % 2];
                let found = store
                    .record(list, "thing", &format!("w{writer}n{n}"))
                    .unwrap();
                assert!(
                    found.it.is_some(),
                    "{name}: writer {writer} change {n} is gone"
                );
            }
        }
        // Every node there is opens, agrees with the tree, and has all its files.
        for node in store.all_children("top", None, 9999).unwrap() {
            if node.kind != "list" {
                continue;
            }
            let seen = store.records(&node.id, &Query::of("thing", 9999)).unwrap();
            let entry = store.entry(&node.id).unwrap();
            assert_eq!(entry.inside.unwrap_or(0), seen.rev, "{name}: {}", node.id);
            for thing in seen.it {
                assert!(
                    store.read_blob(thing.text("cover")).is_ok(),
                    "{name}: {thing:?}"
                );
            }
        }
        // Nothing was lost on the way from the files to the list of changes.
        let all = store.changes(0, 99_999).unwrap();
        let inside = all
            .iter()
            .filter(|c| c.what == "inside" && c.node == "calendar");
        assert!(
            inside
                .clone()
                .all(|change| change.after == change.before + 1)
        );
        store.clean_up().unwrap();
    }
}

fn list_kind() -> std::sync::Arc<nbk_driver::Kind> {
    list()
}

/// Somebody pushes while the folder is read. What was read first may point at what
/// comes last, so that has to be there.
struct Pushing<'a> {
    store: &'a Store,
    /// Where the repositories are in the folder, and what they call the folder with
    /// their commits. macOS always lists `objects` before all others here, and `k`
    /// after them. Elsewhere it is a matter of luck.
    to: &'a [(&'a str, &'a str)],
    /// The number of the last commit. It goes on from one backup to the next, or a
    /// commit from before would stand in for one that is missing.
    last: &'a AtomicUsize,
}

/// So many that some are listed before `objects` and some after it, whatever order
/// a disk has.
const BRANCHES: [&str; 8] = [
    "HEAD",
    "a/branch",
    "b/branch",
    "c/branch",
    "hooks/branch",
    "logs/branch",
    "refs/branch",
    "z/branch",
];

impl nbk_safe::StillFolders for Pushing<'_> {
    fn while_still(&self, _: &str, read: &mut dyn FnMut()) -> Result<(), String> {
        let folder = self.store.folder("code").unwrap();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let (began, begins) = std::sync::mpsc::channel();
            let done = &done;
            for (to, objects) in self.to {
                let (folder, mut began) = (folder.join(to), Some(began.clone()));
                scope.spawn(move || {
                    // First the commit, then the branch, then something for a moment.
                    for pushes in 0.. {
                        if done.load(Ordering::Relaxed) {
                            break;
                        }
                        // The backup has to read all of them. At full speed there can
                        // be more every second than it reads, until the disk is full.
                        std::thread::sleep(Duration::from_micros(pushes * 10));
                        let n = self.last.fetch_add(1, Ordering::Relaxed) + 1;
                        std::fs::write(folder.join(format!("{objects}/{n}")), "a commit").unwrap();
                        for branch in BRANCHES {
                            let branch = folder.join(branch);
                            std::fs::write(folder.join("new"), format!("{n}")).unwrap();
                            std::fs::rename(folder.join("new"), branch).unwrap();
                        }
                        let short = folder.join(format!("{objects}/incoming{n}"));
                        std::fs::create_dir(&short).unwrap();
                        std::fs::remove_dir(&short).unwrap();
                        if let Some(began) = began.take() {
                            began.send(()).unwrap();
                        }
                    }
                });
            }
            // Every branch leads to a commit from here on. This computer may be so
            // busy that nobody has pushed anything for a while.
            self.to.iter().for_each(|_| begins.recv().unwrap());
            read();
            done.store(true, Ordering::Relaxed);
        });
        Ok(())
    }
    fn copy_last(&self, _: &str) -> Vec<String> {
        ["unfinished", "objects", "k"].map(Into::into).into()
    }
}

fn every_branch_has_its_commit(to: &[(&str, &str)]) {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let code = store.folder("code").unwrap();
    for (to, objects) in to {
        std::fs::create_dir_all(code.join(to).join(objects)).unwrap();
        for branch in BRANCHES {
            let branch = code.join(to).join(branch);
            std::fs::create_dir_all(branch.parent().unwrap()).unwrap();
        }
    }
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    let last = AtomicUsize::new(0);
    let pushing = Pushing {
        store: &store,
        to,
        last: &last,
    };
    for n in 0..8 {
        let made = backup.make(&store, &pushing, NOW + n * HOUR, &GO).unwrap();
        assert_eq!(made.troubles, Vec::<String>::new());
        let into = place.home.path().join(format!("{n}"));
        restore(&backup, &key, None, &into, NOW).unwrap();
        for (to, objects) in to {
            let folder = into.join("folders/code").join(to);
            for branch in BRANCHES {
                let commit = std::fs::read_to_string(folder.join(branch)).unwrap();
                assert!(
                    folder.join(objects).join(&commit).exists(),
                    "{to}/{branch}: commit {commit:?} is missing"
                );
            }
        }
        assert!(into.join("folders/code/objects/pack/one").exists());
    }
}

#[test]
fn what_the_rest_points_at_is_read_last() {
    every_branch_has_its_commit(&[(".", "objects")]);
    every_branch_has_its_commit(&[(".", "k")]);
}

/// Everybody has a repository of their own in the folder of the shared one, for
/// what is not finished. Somebody can push there as well.
#[test]
fn it_is_read_last_in_every_repository_of_a_folder() {
    let to = [
        (".", "objects"),
        ("unfinished/sam", "objects"),
        ("unfinished/dana", "k"),
    ];
    every_branch_has_its_commit(&to);
}

/// The disk with the backup is away for a moment, just when something in a folder
/// is copied there. That is not a file of the folder that is gone.
#[test]
fn a_backup_that_goes_away_for_a_moment_leaves_nothing_out() {
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    // More than one pack, so that one is written on the way.
    let code = store.folder("code").unwrap();
    for n in 0..4 {
        std::fs::write(code.join(format!("objects/{n}")), noise(90 + n, 4 << 20)).unwrap();
    }
    let expected = everything(&store);
    let place = Place::new();
    let mut tried = 0;
    for nth in 0.. {
        let blinking = Blinking::new(&place.path(), nth);
        let remember = place.home.path().join(format!("remembered {nth}"));
        let mut backup = Backup::begin(Box::new(blinking.clone()), &key, &remember).unwrap();
        let made = backup.make(&store, &NoFolders, NOW + nth * HOUR, &GO);
        drop(backup);
        let into = place.home.path().join(format!("{nth}"));
        if made.is_ok() {
            let backup = place.open_elsewhere(&key);
            let restored = restore(&backup, &key, None, &into, NOW).unwrap();
            assert_eq!(restored.troubles, Vec::<String>::new());
            same(&everything(&Store::open(&into).unwrap()), &expected);
        }
        // Everything is written again for the next one.
        for folder in ["packs", "states"] {
            for file in place.files(folder) {
                std::fs::remove_file(file).unwrap();
            }
        }
        if !blinking.blinked() {
            break; // There were fewer steps than that.
        }
        tried += 1;
    }
    assert!(tried > 2, "{tried}");
}

/// The folder of the organization goes away while it is read, as with a disk that is
/// pulled out. Most of it only looks damaged or gone then, and nothing of that may
/// become a state.
#[test]
fn an_organization_that_goes_away_leaves_no_state() {
    struct Pulled<'a>(&'a std::path::Path, bool);
    impl nbk_safe::StillFolders for Pulled<'_> {
        fn while_still(&self, _: &str, read: &mut dyn FnMut()) -> Result<(), String> {
            let away = self.0.with_extension("away");
            if self.1 {
                read();
            }
            std::fs::rename(self.0, &away).unwrap();
            if !self.1 {
                read();
            }
            Ok(())
        }
    }
    let home = tempfile::tempdir().unwrap();
    let here = home.path().join("org");
    let store = make(&here);
    let key = Key::read(&here.join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    for after in [true, false] {
        let made = backup.make(&store, &Pulled(&here, after), NOW, &GO);
        assert!(made.is_err(), "{made:?}");
        assert_eq!(backup.states().unwrap(), []);
        std::fs::rename(here.with_extension("away"), &here).unwrap();
    }
    let made = backup.make(&store, &NoFolders, NOW, &GO).unwrap();
    assert_eq!((made.new, made.troubles), (true, vec![]));
}
