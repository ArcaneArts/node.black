//! Which node files are open. A program may have few files open at once, 256 on
//! some systems, so the ones that nobody is using make room for others.

use super::NodeFile;
use crate::db::IfMissing;
use crate::disk::Flush;
use crate::{Error, Result, hold};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

pub(crate) struct Files {
    folder: PathBuf,
    max: usize,
    flush: Flush,
    state: Mutex<State>,
    changed: Condvar,
    /// How many are looking at the whole store.
    looks: Arc<AtomicUsize>,
}

#[derive(Default)]
struct State {
    slots: HashMap<String, Slot>,
    /// Goes up each time somebody asks for a file.
    clock: u64,
    /// What the clock said when idle files were last closed.
    tidied: u64,
}

enum Slot {
    /// Being opened, closed or removed. Wait until that is done.
    Busy,
    Open {
        file: Arc<NodeFile>,
        last_used: u64,
        /// Somebody waits to have it alone, so nobody new gets it.
        wanted: bool,
    },
}

/// An open file, which stays open for as long as this exists.
pub(crate) struct Lease<'a> {
    files: &'a Files,
    file: Option<Arc<NodeFile>>,
}

/// A file that nobody else has, and nobody can get.
pub(crate) struct Alone<'a> {
    files: &'a Files,
    node: String,
    file: Option<NodeFile>,
}

impl Files {
    pub fn new(folder: PathBuf, max: usize, flush: Flush, looks: Arc<AtomicUsize>) -> Self {
        Self {
            folder,
            max: max.max(1),
            flush,
            state: Mutex::default(),
            changed: Condvar::new(),
            looks,
        }
    }

    fn path(&self, node: &str) -> PathBuf {
        self.folder.join(format!("{node}.db"))
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        let waited = self.changed.wait(state);
        waited.unwrap_or_else(|broken| broken.into_inner())
    }

    /// Whether a node has a file on disk.
    pub fn is_there(&self, node: &str) -> Result<bool> {
        let path = self.path(node);
        path.try_exists().map_err(|e| Error::io(&path, &e))
    }

    /// Opens a node's file, or shares it if it is open. Waits if too many
    /// others are in use, so do not ask for a second one while holding a first.
    pub fn get(&self, node: &str) -> Result<Lease<'_>> {
        let mut state = hold(&self.state);
        loop {
            state.clock += 1;
            let now = state.clock;
            match state.slots.get_mut(node) {
                Some(Slot::Open {
                    file,
                    last_used,
                    wanted: false,
                }) => {
                    *last_used = now;
                    let file = Some(file.clone());
                    return Ok(Lease { files: self, file });
                }
                Some(_) => state = self.wait(state),
                None => match self.make_room(state, node) {
                    Ok(mut alone) => {
                        // If this fails, dropping `alone` frees the slot.
                        alone.open()?;
                        drop(alone);
                        state = hold(&self.state);
                    }
                    Err(again) => state = again,
                },
            }
        }
    }

    /// Waits until nobody else has a node's file. It may not even be there.
    pub fn alone(&self, node: &str) -> Alone<'_> {
        let mut state = hold(&self.state);
        loop {
            match state.slots.get_mut(node) {
                Some(Slot::Open { file, wanted, .. }) if Arc::strong_count(file) > 1 => {
                    *wanted = true;
                    state = self.wait(state);
                }
                Some(Slot::Open { .. }) => {
                    let slot = state.slots.insert(node.to_owned(), Slot::Busy);
                    let file = match slot {
                        Some(Slot::Open { file, .. }) => Arc::into_inner(file),
                        _ => None,
                    };
                    let (files, node) = (self, node.to_owned());
                    return Alone { files, node, file };
                }
                Some(Slot::Busy) => state = self.wait(state),
                None => match self.make_room(state, node) {
                    Ok(alone) => return alone,
                    Err(again) => state = again,
                },
            }
        }
    }

    /// Takes a free slot for a node. If there is none, closes the file that was
    /// not used for the longest time, or waits, and has the caller look again.
    fn make_room<'a>(
        &'a self,
        mut state: MutexGuard<'a, State>,
        node: &str,
    ) -> std::result::Result<Alone<'a>, MutexGuard<'a, State>> {
        if state.slots.len() < self.max {
            state.slots.insert(node.to_owned(), Slot::Busy);
            let (files, node, file) = (self, node.to_owned(), None);
            return Ok(Alone { files, node, file });
        }
        let idle = state.slots.iter().filter_map(|(node, slot)| match slot {
            Slot::Open {
                file, last_used, ..
            } if Arc::strong_count(file) == 1 => Some((*last_used, node.clone())),
            _ => None,
        });
        let Some((_, oldest)) = idle.min() else {
            return Err(self.wait(state));
        };
        let closing = state.slots.insert(oldest.clone(), Slot::Busy);
        // Closing flushes, so everybody else goes on in the meantime.
        drop(state);
        drop(closing);
        passed!("a node file is closed");
        let mut state = hold(&self.state);
        state.slots.remove(&oldest);
        self.changed.notify_all();
        Err(state)
    }

    /// Closes the files that nobody asked for since this was last called.
    pub fn close_idle(&self) {
        let mut state = hold(&self.state);
        let since = std::mem::replace(&mut state.tidied, 0);
        state.tidied = state.clock;
        let idle = |(node, slot): (&String, &Slot)| match slot {
            Slot::Open {
                file, last_used, ..
            } if Arc::strong_count(file) == 1 && *last_used <= since => Some(node.clone()),
            _ => None,
        };
        let idle: Vec<String> = state.slots.iter().filter_map(idle).collect();
        let closing: Vec<_> = idle
            .iter()
            .map(|node| state.slots.insert(node.clone(), Slot::Busy))
            .collect();
        drop(state);
        drop(closing);
        let mut state = hold(&self.state);
        for node in idle {
            state.slots.remove(&node);
        }
        drop(state);
        self.changed.notify_all();
    }

    #[cfg(test)]
    pub fn open_now(&self) -> usize {
        hold(&self.state).slots.len()
    }

    /// The nodes that have a file on disk.
    pub fn on_disk(&self) -> Result<Vec<String>> {
        let about = |e| Error::io(&self.folder, &e);
        let mut nodes = Vec::new();
        for file in std::fs::read_dir(&self.folder).map_err(about)? {
            let name = file.map_err(about)?.file_name();
            if let Some(node) = name.to_str().and_then(|n| n.strip_suffix(".db")) {
                nodes.push(node.to_owned());
            }
        }
        Ok(nodes)
    }

    /// Removes a node's file from the disk, and its log. None of it may be open.
    pub fn remove(&self, node: &str) -> Result<()> {
        let path = self.path(node);
        for ending in ["", "-wal", "-shm"] {
            let mut name = path.clone().into_os_string();
            name.push(ending);
            step!("remove a node file");
            match std::fs::remove_file(&name) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::io(Path::new(&name), &e));
                }
                _ => {}
            }
        }
        self.flush.folder(&self.folder)
    }
}

impl std::ops::Deref for Lease<'_> {
    type Target = Arc<NodeFile>;

    fn deref(&self) -> &Arc<NodeFile> {
        match &self.file {
            Some(file) => file,
            None => unreachable!("a lease has its file until it is dropped"),
        }
    }
}

impl Drop for Lease<'_> {
    fn drop(&mut self) {
        // Under the lock, or the count could be seen while it is half done.
        let state = hold(&self.files.state);
        self.file = None;
        drop(state);
        self.files.changed.notify_all();
    }
}

impl Alone<'_> {
    /// The file, opened if it is not open yet. It has to be there, with something
    /// in it.
    pub fn open(&mut self) -> Result<&NodeFile> {
        self.open_if(IfMissing::Fail)
    }

    /// The same for a file that may be only half made, by a program that died.
    pub fn open_new(&mut self) -> Result<&NodeFile> {
        self.open_if(IfMissing::Make)
    }

    fn open_if(&mut self, missing: IfMissing) -> Result<&NodeFile> {
        let file = match self.file.take() {
            Some(file) => file,
            None => {
                let (path, looks) = (self.files.path(&self.node), self.files.looks.clone());
                NodeFile::open(&path, &self.node, missing, self.files.flush, looks)?
            }
        };
        Ok(self.file.insert(file))
    }

    /// Whether there is a file on disk.
    pub fn is_there(&self) -> Result<bool> {
        self.files.is_there(&self.node)
    }

    /// Makes the file. It must not be there yet. If that does not work out, what
    /// was made of it is removed again. If that fails too, the mark has it
    /// removed at the next start.
    pub fn make(&mut self) -> Result<&NodeFile> {
        let path = self.files.path(&self.node);
        step!("make a node file");
        std::fs::File::create_new(&path).map_err(|e| Error::io(&path, &e))?;
        passed!("a node file is made");
        if let Err(e) = self.open_new() {
            let _ = self.remove();
            return Err(e);
        }
        self.open()
    }

    /// Closes the file and leaves it on the disk.
    pub fn close(&mut self) {
        self.file = None;
    }

    /// Closes the file and removes it from the disk.
    pub fn remove(&mut self) -> Result<()> {
        self.close();
        self.files.remove(&self.node)
    }
}

impl Drop for Alone<'_> {
    /// If the file is still open now, others may have it from here on.
    fn drop(&mut self) {
        let mut state = hold(&self.files.state);
        state.clock += 1;
        let last_used = state.clock;
        match self.file.take() {
            Some(file) => {
                let slot = Slot::Open {
                    file: Arc::new(file),
                    last_used,
                    wanted: false,
                };
                state.slots.insert(self.node.clone(), slot);
            }
            None => {
                state.slots.remove(&self.node);
            }
        }
        drop(state);
        self.files.changed.notify_all();
    }
}
