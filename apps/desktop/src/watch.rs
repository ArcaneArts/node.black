//! Eyes on the folders. When something changes in one, the engine looks at once. Without them it
//! looks every ten seconds, and still does, because no system promises to tell everything.

use nbk_sync::{Folder, FolderState};
use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// What the engine keeps for itself in every folder.
const OURS: &str = ".node.black";

/// What is watched, by the ID of the folder. Without a watcher, the system refused.
#[derive(Default)]
pub(crate) struct Eyes(HashMap<i64, (PathBuf, Option<RecommendedWatcher>)>);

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
            matches!(one.state, New | Fine | Asks { .. } | Leaving)
        };
        let folders: HashMap<i64, &Path> = folders
            .iter()
            .filter(there)
            .map(|one| (one.id, &*one.path))
            .collect();
        self.0
            .retain(|id, (path, _)| folders.get(id).is_some_and(|there| *there == path));
        for (id, path) in folders {
            self.0.entry(id).or_insert_with(|| {
                let changed = changed.clone();
                let mut eye = notify::recommended_watcher(move |event| {
                    if counts(&event) {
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
/// engine does in its own corner.
fn counts(event: &notify::Result<Event>) -> bool {
    let Ok(event) = event else {
        // Something was missed.
        return true;
    };
    if let EventKind::Access(how) = event.kind
        && how != AccessKind::Close(AccessMode::Write)
    {
        return false;
    }
    let ours = |path: &PathBuf| path.iter().any(|part| part == OsStr::new(OURS));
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
        assert!(counts(&event(made, "/home/sam/Harbor photos/pier.jpg")));
        assert!(!counts(&event(
            made,
            "/home/sam/Harbor photos/.node.black/new/x1"
        )));
        let read = EventKind::Access(AccessKind::Open(AccessMode::Read));
        assert!(!counts(&event(read, "/home/sam/Harbor photos/pier.jpg")));
        let written = EventKind::Access(AccessKind::Close(AccessMode::Write));
        assert!(counts(&event(written, "/home/sam/Harbor photos/pier.jpg")));
        // Something moved out of our corner to where people see it.
        let moved = Event::new(EventKind::Modify(ModifyKind::Any))
            .add_path("/f/.node.black/new/x1".into())
            .add_path("/f/pier.jpg".into());
        assert!(counts(&Ok(moved)));
        assert!(counts(&Err(notify::Error::generic("missed some"))));
    }
}
