//! Eyes on the folders. When something changes in one, the engine looks at once. Without them it
//! looks every ten seconds, and still does, because no system promises to tell everything.

use nbk_sync::{Folder, FolderState};
use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// What the engine keeps for itself in every folder.
const OURS: &str = ".node.black";

/// What is watched, by the ID of the folder. Without a watcher, the system refused.
#[derive(Default)]
pub(crate) struct Eyes {
    all: HashMap<i64, (PathBuf, Option<RecommendedWatcher>)>,
    /// Where checkouts are. What happens inside one is Git's business, and a build writes
    /// thousands of files there.
    checkouts: Arc<Mutex<Vec<PathBuf>>>,
}

impl Eyes {
    /// Watches these folders from now on, and no others. `changed` hears the ID.
    pub(crate) fn on(
        &mut self,
        folders: &[Folder],
        changed: impl Fn(i64) + Clone + Send + 'static,
    ) {
        // One that was away has to be watched anew, because it may be another one now.
        let there = |one: &&Folder| {
            use FolderState::{Asks, Fine, Leaving, New};
            one.own.is_none() && matches!(one.state, New | Fine | Asks { .. } | Leaving)
        };
        let of_git = folders.iter().filter(|one| one.own.is_some());
        *self
            .checkouts
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = of_git.map(|one| one.path.clone()).collect();
        let folders: HashMap<i64, &Path> = folders
            .iter()
            .filter(there)
            .map(|one| (one.id, &*one.path))
            .collect();
        self.all
            .retain(|id, (path, _)| folders.get(id).is_some_and(|there| *there == path));
        for (id, path) in folders {
            self.all.entry(id).or_insert_with(|| {
                let (changed, checkouts) = (changed.clone(), self.checkouts.clone());
                let mut eye = notify::recommended_watcher(move |event| {
                    let checkouts = checkouts.lock().unwrap_or_else(PoisonError::into_inner);
                    let counts = counts(&event, &checkouts);
                    drop(checkouts);
                    if counts {
                        changed(id);
                    }
                });
                if let Ok(eye) = &mut eye
                    && let Err(error) = eye.watch(path, RecursiveMode::Recursive)
                {
                    eprintln!("could not watch {}: {error}", path.display());
                }
                (path.to_owned(), eye.ok())
            });
        }
    }
}

/// Whether there may be something new for us. Reading a file is not, and neither is what the
/// engine does in its own corner, or what happens inside a checkout.
fn counts(event: &notify::Result<Event>, checkouts: &[PathBuf]) -> bool {
    let Ok(event) = event else {
        // Something was missed.
        return true;
    };
    if let EventKind::Access(how) = event.kind
        && how != AccessKind::Close(AccessMode::Write)
    {
        return false;
    }
    let ours = |path: &PathBuf| {
        let inside = |at: &PathBuf| path != at && path.starts_with(at);
        path.iter().any(|part| part == OsStr::new(OURS)) || checkouts.iter().any(inside)
    };
    event.paths.is_empty() || !event.paths.iter().all(ours)
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, ModifyKind};

    #[test]
    fn only_what_may_be_new_counts() {
        let event = |kind, path: &str| Ok(Event::new(kind).add_path(path.into()));
        let made = EventKind::Create(CreateKind::File);
        assert!(counts(
            &event(made, "/home/sam/Harbor photos/pier.jpg"),
            &[]
        ));
        assert!(!counts(
            &event(made, "/home/sam/Harbor photos/.node.black/new/x1"),
            &[]
        ));
        let read = EventKind::Access(AccessKind::Open(AccessMode::Read));
        assert!(!counts(
            &event(read, "/home/sam/Harbor photos/pier.jpg"),
            &[]
        ));
        let written = EventKind::Access(AccessKind::Close(AccessMode::Write));
        assert!(counts(
            &event(written, "/home/sam/Harbor photos/pier.jpg"),
            &[]
        ));
        // Something moved out of our corner to where people see it.
        let moved = Event::new(EventKind::Modify(ModifyKind::Any))
            .add_path("/f/.node.black/new/x1".into())
            .add_path("/f/pier.jpg".into());
        assert!(counts(&Ok(moved), &[]));
        assert!(counts(&Err(notify::Error::generic("missed some")), &[]));

        // A build in a checkout says nothing. That the checkout itself is gone does.
        let boats = [PathBuf::from("/home/sam/Work/boats")];
        for (path, says) in [
            ("/home/sam/Work/boats/target/debug/x.o", false),
            ("/home/sam/Work/boats/.git/index", false),
            ("/home/sam/Work/boats", true),
            ("/home/sam/Work/boats of ours/plan.md", true),
        ] {
            assert_eq!(counts(&event(made, path), &boats), says, "{path}");
        }
    }
}
