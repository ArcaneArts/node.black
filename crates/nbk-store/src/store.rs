//! The store: every file together, and the handoff between them.

use crate::blobs::Blobs;
use crate::central::{self, Begun, Floor};
use crate::db::Db;
use crate::disk::{Disk, ThisDisk, flush_folder};
use crate::inside::{Files, NodeFile};
use crate::types::*;
use crate::{Error, Held, Result, Storage, hold};
use nbk_driver::{Blob, Kind, Query, Record, SyncWay, Tally, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs::{File, TryLockError};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Everything in one folder.
pub struct Store {
    central: Db,
    files: Files,
    blobs: Blobs,
    /// Node files that are marked, with what the central database had heard
    /// from them by then.
    marked: Mutex<HashMap<String, Floor>>,
    /// Nodes with a note that could not be passed on, and the blobs it
    /// mentions. Those stay held, because nothing else says they are in use.
    behind: Mutex<HashMap<String, Vec<Held>>>,
    /// Keeps other programs out. The system lets go of it when this one ends,
    /// however that happens.
    _lock: File,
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
        let nodes = folder.join("nodes");
        let made = ThisDisk.make_folder(&nodes);
        made.map_err(|e| Error::io(&nodes, &e))?;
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
            marked: Mutex::default(),
            behind: Mutex::default(),
            _lock: lock,
        };
        store.pick_up()?;
        Ok(store)
    }

    /// Finishes what was left halfway: passes on notes, and removes files of
    /// nodes that were half made or half removed.
    ///
    /// Only a mark allows a file to be removed. So if an older central database
    /// is put back, files it knows nothing about are left alone.
    fn pick_up(&self) -> Result<()> {
        let mut done = Vec::new();
        for (node, in_the_tree) in self.central.read(central::marks)? {
            let picked_up = if in_the_tree {
                self.files.get(&node).and_then(|f| self.pass_on(&f, &[]))
            } else {
                self.files.alone(&node).remove()
            };
            // One damaged calendar must not keep everybody else out. Its mark
            // stays, so it is tried again next time.
            match picked_up {
                Ok(()) => done.push(node),
                Err(_) => drop(hold(&self.behind).entry(node).or_default()),
            }
        }
        if !done.is_empty() {
            passed!("everything left halfway is picked up");
            self.central
                .write(move |conn| central::clear_marks(conn, &done))?;
        }
        Ok(())
    }

    /// Makes sure a node file is marked before it changes.
    fn mark(&self, node: &str) -> Result<Floor> {
        if let Some(floor) = hold(&self.marked).get(node) {
            return Ok(*floor);
        }
        if broken!("does not mark a file before changing it") {
            return Ok(Floor::default());
        }
        let name = node.to_owned();
        let floor = self.central.write(move |conn| central::mark(conn, &name))?;
        passed!("a node file is marked");
        hold(&self.marked).insert(node.to_owned(), floor);
        Ok(floor)
    }

    /// Passes on every note in a node file that the central database has not
    /// heard. `held` are the blobs of the change that was just saved.
    fn pass_on(&self, file: &NodeFile, held: &[Held]) -> Result<()> {
        // Somebody else may be passing on our note right now, along with
        // theirs. Then there is nothing left to do once they are done.
        let mut heard = hold(&file.heard);
        let passed = self.pass_on_after(file, *heard);
        match &passed {
            Ok(last) => {
                *heard = *last;
                hold(&self.behind).remove(&file.node);
            }
            Err(_) => {
                let mut behind = hold(&self.behind);
                let blobs = behind.entry(file.node.clone()).or_default();
                blobs.extend(held.iter().cloned());
            }
        }
        passed.map(drop)
    }

    fn pass_on_after(&self, file: &NodeFile, heard: i64) -> Result<i64> {
        let notes = file.notes(heard)?;
        let Some(last) = notes.last().map(|note| note.number) else {
            return Ok(heard);
        };
        let node = file.node.clone();
        self.central
            .write(move |conn| central::take(conn, &node, notes))?;
        passed!("a note is passed on");
        Ok(last)
    }

    /// Tries again for nodes whose notes could not be passed on earlier. Called
    /// after every change that did work, so things come right by themselves
    /// once there is room again.
    fn catch_up(&self) {
        let behind: Vec<String> = hold(&self.behind).keys().cloned().collect();
        for node in behind {
            if let Ok(file) = self.files.get(&node) {
                let _ = self.pass_on(&file, &[]);
            }
        }
    }

    fn create_with_file(&self, create: Create) -> Result<Saved> {
        let mut alone = self.files.alone(&create.id);
        let there = alone.is_there()?;
        let new = create.clone();
        let begun = self
            .central
            .write(move |conn| central::begin(conn, &new, there))?;
        let again = match begun {
            Begun::Before(saved) => return Ok(saved),
            Begun::Marked { again } => again,
        };
        passed!("a new node is marked");
        if again {
            alone.remove()?;
        }
        let file = alone.make()?;
        let first = first_save(&create);
        let notes = file
            .save(first, Floor::default())
            .and_then(|_| file.notes(0));
        let notes = match notes {
            Ok(notes) => notes,
            Err(e) => {
                // Nothing mentions the file yet. If this fails too, the mark
                // has it removed at the next start.
                let _ = alone.remove();
                return Err(e);
            }
        };
        passed!("a new node's file is filled");
        let last = notes.last().map_or(0, |note| note.number);
        let (id, held) = (create.id.clone(), create.blobs.clone());
        let created = self
            .central
            .write(move |conn| central::create(conn, create, Some(notes)));
        match &created {
            Ok(saved) if !saved.repeated => {
                *hold(&alone.open()?.heard) = last;
                hold(&self.marked).insert(id, Floor::default());
            }
            // Someone else made it first, or it cannot be made. Not after an
            // error from the disk: then the node may still turn up after a
            // crash, and it must not be without its file.
            Ok(_) => drop(alone.remove()),
            Err(e) if e.is_refusal() => drop(alone.remove()),
            Err(_) => alone.close(),
        }
        let_go(held, &created);
        created
    }

    fn save_inside(&self, save: Save) -> Result<Saved> {
        let floor = self.mark(&save.node)?;
        let held = save.blobs.clone();
        let file = self.files.get(&save.node)?;
        let saved = file.save(save, floor);
        if saved.is_err() {
            let_go(held, &saved);
            return saved;
        }
        let mut saved = saved?;
        passed!("a change is in its node file");
        // From here on the change is safe, whatever happens. So this is not an
        // error for whoever made it.
        saved.shown = self.pass_on(&file, &held).is_ok();
        Ok(saved)
    }

    fn delete_with_file(&self, delete: Delete) -> Result<Saved> {
        let mut alone = self.files.alone(&delete.node);
        self.pass_on(alone.open()?, &[])?;
        let node = delete.node.clone();
        if broken!("removes a file before its node") {
            alone.remove()?;
            passed!("a file is gone before its node");
        }
        let saved = self
            .central
            .write(move |conn| central::delete(conn, delete))?;
        passed!("a node is removed from the tree");
        // The node is gone, which is what was asked. If its file cannot be
        // removed now, the mark has that done at the next start.
        let _ = alone.remove();
        hold(&self.marked).remove(&node);
        Ok(saved)
    }

    /// How SQLite goes about answering a query inside a node.
    #[cfg(test)]
    pub fn plan(&self, node: &str, query: &Query) -> Result<String> {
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

fn lock(folder: &Path) -> Result<File> {
    let path = folder.join("lock");
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path);
    let file = file.map_err(|e| Error::io(&path, &e))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::InUse {
            folder: folder.display().to_string(),
        }),
        Err(TryLockError::Error(e)) => Err(Error::io(&path, &e)),
    }
}

/// Whether what is inside this kind of node gets a file of its own.
fn has_file(kind: &Kind) -> bool {
    kind.sync != SyncWay::File
}

/// Ends the hold on blobs, now that a change was saved or refused.
///
/// Not after an error from the disk. Then the change may still turn up when the
/// store is next opened, so its blobs stay held for as long as this program
/// runs.
fn let_go(held: Vec<Held>, saved: &Result<Saved>) {
    if saved.as_ref().is_err_and(|e| !e.is_refusal()) {
        std::mem::forget(held);
    }
}

/// What goes in the file of a new node. The request is remembered with the node
/// and not in its file, because a second try would come with another ID.
fn first_save(create: &Create) -> Save {
    Save {
        node: create.id.clone(),
        kind: create.kind.clone(),
        by: By {
            request: None,
            ..create.by.clone()
        },
        base: Base::Whole(0),
        runner: None,
        outcome: create.outcome.clone(),
        blobs: create.blobs.clone(),
    }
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
        self.catch_up();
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
        self.catch_up();
        Ok(saved)
    }

    fn edit(&self, edit: Edit) -> Result<Saved> {
        let saved = self.central.write(move |conn| central::edit(conn, edit))?;
        self.catch_up();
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
        self.catch_up();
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
}
