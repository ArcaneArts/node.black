//! The store: every file together.

mod handoff;
mod nodes;
mod upkeep;

use crate::blobs::Blobs;
use crate::central::{self, Floor};
use crate::db::Db;
use crate::disk::{Disk, ThisDisk, flush_folder};
use crate::inside::{Files, NodeFile};
use crate::logs::Logs;
use crate::types::*;
use crate::{Error, Held, Result, Storage, hold};
use nbk_driver::{Blob, Kind, Query, Record, SyncWay, Tally, Value};
use nodes::let_go;
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, TryLockError};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Everything in one folder.
pub struct Store {
    central: Db,
    files: Files,
    blobs: Blobs,
    logs: Logs,
    /// Whoever takes lines to the logs holds this.
    logging: Mutex<()>,
    /// Changes since that was last done.
    unlogged: AtomicU64,
    /// Node files that are marked, with what the central database had heard
    /// from them by then.
    marked: Mutex<HashMap<String, Floor>>,
    /// Nodes with a note that could not be passed on, and the blobs it
    /// mentions. Those stay held, because nothing else says they are in use.
    behind: Mutex<HashMap<String, Vec<Held>>>,
    /// Let go of last, when every file is closed.
    _lock: Lock,
}

/// How much the store may have open.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Node files open at the same time. Each takes up to 5 of the files the
    /// system lets a program open, which on macOS may be only 256.
    pub node_files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { node_files: 32 }
    }
}

impl Store {
    /// Opens the store in a folder, and makes it if this is the first time.
    /// Whatever was left halfway when the program last ended is finished or
    /// cleared away first.
    pub fn open(folder: &Path) -> Result<Self> {
        Self::open_with(folder, Limits::default())
    }

    /// Opens the store with other limits.
    pub fn open_with(folder: &Path, limits: Limits) -> Result<Self> {
        let folder = &std::path::absolute(folder).map_err(|e| Error::io(folder, &e))?;
        std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, &e))?;
        let lock = lock(folder)?;
        let central = central::open(&folder.join("org.db"))?;
        let (nodes, logs) = (folder.join("nodes"), folder.join("logs"));
        for one in [&nodes, &logs] {
            let made = ThisDisk.make_folder(one);
            made.map_err(|e| Error::io(one, &e))?;
        }
        // Every time, not only when something was made. The program may have
        // died last time between making a folder and flushing it.
        step!("flush the folder of the store");
        flush_folder(folder)?;
        if let Some(above) = folder.parent() {
            flush_folder(above)?;
        }
        let store = Self {
            central,
            files: Files::new(nodes, limits.node_files),
            blobs: Blobs::open(Arc::new(ThisDisk), &folder.join("blobs"))?,
            logs: Logs::new(logs),
            logging: Mutex::default(),
            unlogged: AtomicU64::new(0),
            marked: Mutex::default(),
            behind: Mutex::default(),
            _lock: lock,
        };
        store.pick_up()?;
        // If this does not work now, the lines wait where they are.
        let _ = store.log();
        passed!("the store is open");
        Ok(store)
    }

    #[cfg(test)]
    pub(crate) fn open_node_files(&self) -> usize {
        self.files.open_now()
    }

    /// How SQLite goes about answering a query inside a node.
    #[cfg(test)]
    pub(crate) fn plan(&self, node: &str, query: &Query) -> Result<String> {
        self.inside(node, |file| file.plan(query))
    }

    /// Asks a node's own file. Explains what is wrong if there is none.
    fn inside<T>(&self, node: &str, ask: impl FnOnce(&NodeFile) -> Result<T>) -> Result<T> {
        if check_id(node).is_err() {
            // It would be the path of some other file.
            return Err(Error::not_found(format!("node {node}")));
        }
        let answer = self.files.get(node).and_then(|file| ask(&file));
        match answer {
            Err(Error::Missing { file }) => {
                let entry = self.entry(node)?;
                if entry.inside.is_none() {
                    let why = format!("node {node} keeps no records");
                    return Err(Error::refused(why));
                }
                Err(Error::Missing { file })
            }
            answer => answer,
        }
    }
}

impl Drop for Store {
    /// Leaves less to look at for the next start. If this does not work out,
    /// nothing is lost: every marked file is looked at then.
    fn drop(&mut self) {
        let _ = self.log();
        let _ = self.logs.write_visits();
        if hold(&self.behind).is_empty() {
            let nodes: Vec<String> = hold(&self.marked).drain().map(|(node, _)| node).collect();
            if !nodes.is_empty() {
                passed!("the store is closing");
                let _ = self
                    .central
                    .write(move |conn| central::clear_marks(conn, &nodes));
            }
        }
    }
}

/// Keeps other programs out. The system lets go of it when this one ends,
/// however that happens.
struct Lock(File);

impl Drop for Lock {
    /// Closing the file is not enough. A program that another thread is just
    /// starting has a copy of it for a moment, and would keep the lock.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn lock(folder: &Path) -> Result<Lock> {
    let path = folder.join("lock");
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path);
    let file = file.map_err(|e| Error::io(&path, &e))?;
    // If the last program was killed while it was starting another one, that one
    // still has the lock, and loses it within moments.
    let give_up = Instant::now() + Duration::from_secs(2);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Lock(file)),
            Err(TryLockError::WouldBlock) if Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => {
                let folder = folder.display().to_string();
                return Err(Error::InUse { folder });
            }
            Err(TryLockError::Error(e)) => return Err(Error::io(&path, &e)),
        }
    }
}

/// Whether what is inside this kind of node gets a file of its own.
fn has_file(kind: &Kind) -> bool {
    kind.sync != SyncWay::File
}

/// An ID becomes the name of a file. Some systems take `Ab` and `ab` for the
/// same file, and two nodes in one file would be the end of both.
fn check_id(id: &str) -> Result<()> {
    let fine = |c: u8| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_');
    if id.is_empty() || id.len() > 64 || !id.bytes().all(fine) {
        let why = format!(
            "{id:?} cannot be an ID. Use up to 64 lowercase letters, digits, dashes and underscores."
        );
        return Err(Error::refused(why));
    }
    Ok(())
}

impl Storage for Store {
    fn create(&self, create: Create) -> Result<Saved> {
        check_id(&create.id)?;
        let made = if has_file(&create.kind) {
            self.create_with_file(create)
        } else {
            let held = create.blobs.clone();
            let made = self
                .central
                .write(move |conn| central::create(conn, create, None));
            let_go(held, &made);
            made
        }?;
        self.after_a_change();
        Ok(made)
    }

    fn save(&self, save: Save) -> Result<Saved> {
        let saved = if has_file(&save.kind) {
            self.save_inside(save)
        } else {
            let held = save.blobs.clone();
            let saved = self.central.write(move |conn| central::save(conn, save));
            let_go(held, &saved);
            saved
        }?;
        self.after_a_change();
        Ok(saved)
    }

    fn edit(&self, edit: Edit) -> Result<Saved> {
        let saved = self.central.write(move |conn| central::edit(conn, edit))?;
        self.after_a_change();
        Ok(saved)
    }

    fn delete(&self, delete: Delete) -> Result<Saved> {
        let by = delete.by.clone();
        if let Some(before) = self.central.read(|conn| central::first_answer(conn, &by))? {
            return Ok(before);
        }
        let saved = if self.entry(&delete.node)?.inside.is_some() {
            self.delete_with_file(delete)
        } else {
            self.central
                .write(move |conn| central::delete(conn, delete))
        }?;
        self.after_a_change();
        Ok(saved)
    }

    fn put_blob(&self, label: &str, from: &mut dyn Read) -> Result<Held> {
        self.blobs.put(label, from)
    }

    fn read_blob(&self, id: &str) -> Result<Box<dyn Read + Send>> {
        self.blobs.read(central::named(id)?)
    }

    fn entry(&self, node: &str) -> Result<Entry> {
        self.central.read(|conn| central::entry(conn, node))
    }

    fn children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>> {
        self.central
            .read(|conn| central::children(conn, node, after, limit))
    }

    fn settings(&self, node: &str) -> Result<Value> {
        self.central.read(|conn| central::settings(conn, node))
    }

    fn shares(&self, node: &str) -> Result<BTreeMap<String, Share>> {
        self.central.read(|conn| central::shares(conn, node))
    }

    fn accounts(&self) -> Result<BTreeMap<String, Account>> {
        self.central.read(central::accounts)
    }

    fn usage(&self, node: &str) -> Result<BTreeMap<String, Usage>> {
        self.central.read(|conn| central::usage_of(conn, node))
    }

    fn changes(&self, after: i64, limit: usize) -> Result<Vec<Changed>> {
        self.central
            .read(|conn| central::changes(conn, after, limit))
    }

    fn contents(&self, node: &str) -> Result<Seen<Option<Blob>>> {
        self.central.read(|conn| central::contents(conn, node))
    }

    fn versions(&self, node: &str) -> Result<Vec<Version>> {
        self.central.read(|conn| central::versions(conn, node))
    }

    fn memo(&self, node: &str, runner: &str) -> Result<Value> {
        if self.entry(node)?.inside.is_some() {
            self.inside(node, |file| file.memo(runner))
        } else {
            self.central.read(|conn| central::memo(conn, node, runner))
        }
    }

    fn record(&self, node: &str, kind: &str, id: &str) -> Result<Seen<Option<Record>>> {
        self.inside(node, |file| file.record(kind, id))
    }

    fn records(&self, node: &str, query: &Query) -> Result<Seen<Vec<Record>>> {
        self.inside(node, |file| file.records(query))
    }

    fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Seen<Vec<Tally>>> {
        self.inside(node, |file| file.tally(query, by, sums))
    }

    fn history(&self, node: &str, kind: &str, id: &str) -> Result<Vec<Was>> {
        self.inside(node, |file| file.history(kind, id))
    }

    fn opened(&self, opened: Opened) {
        self.logs.opened(opened);
    }

    fn activity(&self, ask: &Ask) -> Result<Vec<Logged>> {
        // First the lines that are still on their way, so nothing is missing.
        self.log()?;
        self.logs.activity(ask)
    }

    fn openings(&self, ask: &Ask) -> Result<Vec<Opening>> {
        self.logs.write_visits()?;
        self.logs.openings(ask)
    }

    fn tidy(&self) -> Result<()> {
        self.keep_tidy()
    }

    fn clean_up(&self) -> Result<Cleaned> {
        self.remove_unused_blobs()
    }
}
