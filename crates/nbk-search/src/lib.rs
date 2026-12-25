//! Finds things by their names and their text, and only what somebody may open.
//!
//! One index for everything: nodes, the records in them, and what drivers list
//! below them. It is a SQLite file next to the others, and never the only copy of
//! anything. Delete it, and it makes itself again while people work.
//!
//! **Nobody learns that something exists which they cannot open.** Every limit,
//! such as "the newest 300", is applied after access and not before, and nothing
//! about a result depends on what else is in the index. So an answer is the same,
//! down to the order, as if everything they cannot open was not there. A test
//! holds the index to that.
//!
//! [`Index`] is the one thing in here. `nbk-tree` owns one, and is its
//! [`Source`]. It has no thread of its own: somebody has to call
//! [`Index::work`] while there is something to do.
//!
//! How it works is in `docs/DESIGN.md`, under "Search".

mod ask;
mod db;
mod expr;
mod feed;
mod find;
mod guess;
mod map;
mod place;
mod rank;
mod sections;
mod show;
mod source;
mod suggest;
mod tags;
#[cfg(test)]
mod tests;
mod used;
mod words;

pub use feed::Progress;
pub use find::{Ask, Found, Results};
pub use sections::pieces;
pub use source::*;
pub use suggest::{Suggest, Suggestion};

use db::{Db, Fault};
use map::Map;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard};

/// Everything there is to find, in one file.
pub struct Index {
    path: PathBuf,
    /// The tree in memory. Whoever looks holds this until they are done, so that
    /// the numbers in it and in the file mean the same.
    map: RwLock<Map>,
    db: RwLock<Arc<Db>>,
    /// What is in the map already, and not in the file yet.
    new: Mutex<feed::New>,
    /// Held while the list of changes is read.
    following: Mutex<()>,
    /// Held while something is put in the file.
    working: Mutex<feed::Worker>,
    /// The file is damaged and has to be made again.
    damaged: AtomicBool,
    used: used::Used,
}

impl Index {
    /// Opens the index, or starts an empty one if there is none, if it is from
    /// another version, or if it is damaged.
    pub fn open(path: &Path) -> nbk_core::Result<Self> {
        let db = Db::open(path)?;
        let opened = db.read(feed::load);
        let (db, (map, new)) = match opened {
            Ok(loaded) => (db, loaded),
            Err(Fault::Damaged) => {
                drop(db);
                Db::remove(path)?;
                let db = Db::open(path)?;
                let loaded = db.read(feed::load)?;
                (db, loaded)
            }
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            path: path.to_owned(),
            map: RwLock::new(map),
            db: RwLock::new(Arc::new(db)),
            new: Mutex::new(new),
            following: Mutex::default(),
            working: Mutex::default(),
            damaged: AtomicBool::new(false),
            used: used::Used::default(),
        })
    }

    fn db(&self) -> Arc<Db> {
        self.db.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn map(&self) -> RwLockReadGuard<'_, Map> {
        self.map.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Remembers damage, so that the next [`work`](Index::work) starts over.
    fn noticed<T>(&self, done: db::Result<T>) -> nbk_core::Result<T> {
        if matches!(done, Err(Fault::Damaged)) {
            self.damaged.store(true, Ordering::Relaxed);
        }
        Ok(done?)
    }
}

/// Takes a lock, even if a thread panicked while it had it.
fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}
