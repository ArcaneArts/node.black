//! Backups while people push. Git does not wait for them, so what a backup reads
//! changes under its hands.

use super::*;
use nbk_safe::{Backup, Folder, StillFolders, restore};
use nbk_store::Key;
use std::sync::atomic::AtomicBool;

/// The tree keeps what it runs itself out of the folder. Pushes go on.
struct InUse<'a>(&'a Tree);

impl StillFolders for InUse<'_> {
    fn while_still(&self, node: &str, read: &mut dyn FnMut()) -> Result<(), String> {
        self.0.while_still(node, read).map_err(|e| e.to_string())
    }
    fn copy_last(&self, node: &str) -> Vec<String> {
        self.0.copied_last(node)
    }
}

/// Says that nobody pushes any more, also if that is because one failed.
struct Ends(Arc<AtomicBool>);

impl Drop for Ends {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// How many states are made.
const STATES: usize = 6;

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_in_the_middle_of_pushes_is_a_whole_repository() {
    let place = Arc::new(Place::new().await);
    let node = place.node().await;
    let lab = Arc::new(Lab::new());
    let stop = Arc::new(AtomicBool::new(false));
    // The commits that somebody was told are there, and in which folder.
    let sure: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let mut all = Vec::new();
    for (name, level) in [("Sam", "write"), ("Lee", "write"), ("Kim", "read")] {
        let who = place.person(name, Some(level)).await;
        let me = who.user.to_string();
        let address = place.address(&who);
        let work = clone(&lab, name, &address).await;
        let (stop, sure) = (stop.clone(), sure.clone());
        all.push(tokio::spawn(async move {
            let _ends = Ends(stop.clone());
            let own = format!("{address}/unfinished");
            for round in 0.. {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let commit = work.save("a", format!("{name} {round}"), "more");
                // Whoever may only read has unfinished work as well.
                let to = format!("main:refs/heads/{name}-{}", round % 3);
                if level == "write" {
                    text(run(&work.folder, ["push", "-q", "-f", &address, &to]).await);
                    let done = (String::new(), commit.to_string());
                    sure.lock().unwrap().push(done);
                }
                let to = format!("main:refs/heads/laptop-{}/main", round % 3);
                text(run(&work.folder, ["push", "-q", "-f", &own, &to]).await);
                let done = (format!("unfinished/{me}"), commit.to_string());
                sure.lock().unwrap().push(done);
            }
        }));
    }
    let home = tempfile::tempdir().unwrap();
    let to = home.path().join("copies");
    let (tree, store) = (place.tree.clone(), place.store.clone());
    let (known, root) = (sure.clone(), home.path().to_owned());
    let states = tokio::task::spawn_blocking(move || {
        let key = Key::read_or_make(&place.folder.path().join("key")).unwrap();
        Folder::new(&to).make().unwrap();
        let target = Box::new(Folder::new(&to));
        let mut backup = Backup::begin(target, &key, &root.join("remembered")).unwrap();
        let (ends, mut states) = (Ends(stop.clone()), Vec::new());
        for n in 0..STATES {
            // Everybody got somewhere since the last one.
            let before = known.lock().unwrap().len();
            while known.lock().unwrap().len() < before + 5 {
                assert!(!stop.load(Ordering::SeqCst), "somebody could not push");
                std::thread::sleep(Duration::from_millis(5));
            }
            let sure = known.lock().unwrap().clone();
            let at = 1_798_128_000_000 + n as i64 * 3_600_000;
            let made = backup.make(&store, &InUse(&tree), at, &AtomicBool::new(false));
            let made = made.unwrap();
            assert_eq!(made.troubles, [""; 0]);
            states.push((made.state.name, sure));
        }
        drop(ends);
        for (n, (state, sure)) in states.iter().enumerate() {
            let into = root.join(format!("{n}"));
            let restored = restore(&backup, &key, Some(state), &into, at_the_end()).unwrap();
            assert_eq!(restored.troubles, [""; 0]);
            let folder = into.join("folders").join(&node);
            let mut there = vec![folder.clone()];
            let own = std::fs::read_dir(folder.join("unfinished")).unwrap();
            there.extend(own.map(|one| one.unwrap().path()));
            assert!(there.len() > 1, "nobody had unfinished work yet");
            for folder in there {
                // Every branch, and every commit and file that it leads to.
                let repo = Git::default().open(&folder).unwrap();
                assert_eq!(repo.check().unwrap(), [""; 0], "{state}: {folder:?}");
            }
            for (at, commit) in sure {
                let repo = Git::default().open(&folder.join(at)).unwrap();
                let there = repo.contains(commit.parse().unwrap());
                assert!(there, "{state}: {commit} in {at:?} is gone");
            }
        }
        states.len()
    });
    let states = states.await;
    for one in all {
        one.await.unwrap();
    }
    assert_eq!(states.unwrap(), STATES);
}

fn at_the_end() -> i64 {
    1_799_000_000_000
}
