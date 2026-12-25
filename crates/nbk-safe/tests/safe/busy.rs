//! People go on working while a backup is made.

use crate::org::*;
use crate::places::*;
use nbk_driver::Query;
use nbk_safe::{NoFolders, restore};
use nbk_store::{Delete, Key, Storage, Store};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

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
#[test]
fn what_the_rest_points_at_is_read_last() {
    struct Pushing<'a>(&'a Store);
    impl nbk_safe::StillFolders for Pushing<'_> {
        fn while_still(&self, _: &str, read: &mut dyn FnMut()) -> Result<(), String> {
            let folder = self.0.folder("code").unwrap();
            let done = AtomicBool::new(false);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    // First the commit, then the branch, then something for a moment.
                    let mut n = 0;
                    while !done.load(Ordering::Relaxed) {
                        n += 1;
                        std::fs::write(folder.join(format!("objects/{n}")), "a commit").unwrap();
                        std::fs::write(folder.join("new"), format!("{n}")).unwrap();
                        std::fs::rename(folder.join("new"), folder.join("HEAD")).unwrap();
                        let short = folder.join(format!("objects/incoming{n}"));
                        std::fs::create_dir(&short).unwrap();
                        std::fs::remove_dir(&short).unwrap();
                    }
                });
                std::thread::sleep(std::time::Duration::from_millis(20));
                read();
                done.store(true, Ordering::Relaxed);
            });
            Ok(())
        }
        fn copy_last(&self, _: &str) -> Vec<String> {
            vec!["objects".into()]
        }
    }
    let home = tempfile::tempdir().unwrap();
    let store = make(home.path());
    let key = Key::read(&home.path().join("key")).unwrap();
    let place = Place::new();
    let mut backup = place.open(&key);
    for n in 0..8 {
        let made = backup
            .make(&store, &Pushing(&store), NOW + n * HOUR, &GO)
            .unwrap();
        assert_eq!(made.troubles, Vec::<String>::new());
        let into = place.home.path().join(format!("{n}"));
        restore(&backup, &key, None, &into, NOW).unwrap();
        let folder = into.join("folders/code");
        let branch = std::fs::read_to_string(folder.join("HEAD")).unwrap();
        assert!(
            folder.join("objects").join(&branch).exists(),
            "commit {branch} is missing"
        );
        assert!(folder.join("objects/pack/one").exists());
    }
}
