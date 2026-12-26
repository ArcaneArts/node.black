//! The store: every file together.

mod fill;
mod folders;
mod handoff;
mod moment;
mod nodes;
mod reached;
mod sealing;
mod there;
mod unfinished;
mod upkeep;

pub use fill::Filling;
pub use unfinished::Unfinished;

use crate::blobs::Blobs;
use crate::central::{self, Found};
use crate::db::{Db, IfMissing, remember};
use crate::disk::{Disk, Flush, ThisDisk, make_folders};
use crate::inside::{Files, NodeFile};
use crate::key::key_file;
use crate::logs::Logs;
use crate::seal::Seal;
use crate::types::*;
use crate::{Error, Held, Result, Secret, Storage, hold};
use moment::Looks;
pub use moment::{Database, Moment};
use nbk_driver::{Blob, Change, Kind, Moved, Query, Record, SyncWay, Tally, Time, Value};
use nodes::let_go;
pub use reached::say_restored;
pub use sealing::not_sealed;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{File, TryLockError};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Everything in one folder.
pub struct Store {
    /// Always, except while it is filled for the first time.
    flush: Flush,
    folder: PathBuf,
    central: Db,
    files: Files,
    /// Where nodes that sync in their own way have their folders.
    folders: PathBuf,
    blobs: Blobs,
    seal: Arc<Seal>,
    /// The file with the key.
    key: PathBuf,
    logs: Logs,
    /// Whoever takes lines to the logs holds this.
    logging: Mutex<()>,
    /// Changes since that was last done.
    unlogged: AtomicU64,
    /// Node files that are marked.
    marked: Mutex<HashSet<String>>,
    /// Node files whose blobs the central database is known to have heard of,
    /// since the store was opened.
    met: Mutex<HashSet<String>>,
    /// Who looks at everything, and what has to wait for them.
    looks: Looks,
    /// A change that the central database is known to have had, on disk outside
    /// of it.
    reached: Mutex<i64>,
    /// Nodes with a note that could not be passed on, and the blobs it
    /// mentions. Those stay held, because nothing else says they are in use.
    behind: Mutex<HashMap<String, Vec<Held>>>,
    /// Nodes that somebody tried to delete, with an error from the disk. The
    /// deletion may still turn up if the program dies now. So a change to one of
    /// these only counts once the central database has taken it in, because
    /// that settles it.
    in_doubt: Mutex<HashSet<String>>,
    /// Let go of last, when every file is closed.
    lock: Lock,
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
        Self::open_with_key(folder, limits, &key_file(folder)?)
    }

    /// Opens the store with the key in this file, wherever [`key_file`] says it is.
    /// The key is made there with a new store, and never for one that has something
    /// sealed already.
    ///
    /// Files and secrets are sealed with it. So keep a copy of it somewhere else:
    /// without it they are gone.
    pub fn open_with_key(folder: &Path, limits: Limits, key: &Path) -> Result<Self> {
        let (store, _) = Self::open_in(folder, limits, key, Flush::Always)?;
        Ok(store)
    }

    /// Also gives the mark, if the store is only being filled.
    fn open_in(
        folder: &Path,
        limits: Limits,
        key: &Path,
        flush: Flush,
    ) -> Result<(Self, Option<Unfinished>)> {
        let folder = &std::path::absolute(folder).map_err(|e| Error::io(folder, &e))?;
        make_folders(folder)?;
        let lock = lock(folder)?;
        let unfinished = match flush {
            Flush::Always => {
                unfinished::refuse(folder)?;
                None
            }
            Flush::AtTheEnd => Some(Unfinished::mark(folder)?),
        };
        // Made only if there is nothing yet that it could be missing for.
        // Starting over would take everything there is for unused.
        let missing = if is_used(folder)? {
            IfMissing::Fail
        } else {
            IfMissing::Make
        };
        let central = central::open(&folder.join("org.db"), missing, flush)?;
        let (nodes, logs) = (folder.join("nodes"), folder.join("logs"));
        let folders = folder.join("folders");
        for one in [&nodes, &logs, &folders] {
            let made = ThisDisk.make_folder(one);
            made.map_err(|e| Error::io(one, &e))?;
        }
        // Every time, not only when something was made. The program may have
        // died last time between making a folder and flushing it.
        step!("flush the folder of the store");
        flush.folder(folder)?;
        flush.folder(&folders)?;
        if let Some(above) = folder.parent() {
            flush.folder(above)?;
        }
        let looks = Looks::default();
        let store = Self {
            folder: folder.clone(),
            flush,
            central,
            files: Files::new(nodes, limits.node_files, flush, looks.count.clone()),
            looks,
            folders,
            seal: Arc::new(Seal::new(key.to_owned(), flush)),
            key: key.to_owned(),
            blobs: Blobs::open(flush.disk(), &folder.join("blobs"))?,
            logs: Logs::new(logs, flush),
            logging: Mutex::default(),
            unlogged: AtomicU64::new(0),
            marked: Mutex::default(),
            met: Mutex::default(),
            reached: Mutex::default(),
            behind: Mutex::default(),
            in_doubt: Mutex::default(),
            lock,
        };
        store.look_for_restored()?;
        store.find_the_key(key)?;
        store.look_for_older()?;
        store.pick_up()?;
        // If this does not work now, the lines wait where they are.
        let _ = store.log();
        passed!("the store is open");
        Ok((store, unfinished))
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

    /// Asks a node's own file. If there is none, nothing was ever put in this
    /// node, so the answer is nothing.
    pub(super) fn inside<T: Default>(
        &self,
        node: &str,
        ask: impl FnOnce(&NodeFile) -> Result<T>,
    ) -> Result<T> {
        if check_id(node).is_err() {
            // It would be the path of some other file.
            return Err(Error::not_found(format!("node {node}")));
        }
        let answer = self.file(node).and_then(|file| ask(&file));
        match answer {
            Err(Error::Missing { file }) => {
                let entry = self.entry(node)?;
                match entry.inside {
                    None => Ok(T::default()),
                    Some(_) => Err(Error::Missing { file }),
                }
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
        let _ = self.write_visits();
        let _ = self.write_reached();
        if hold(&self.behind).is_empty() {
            let nodes: Vec<String> = hold(&self.marked).drain().collect();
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
struct Lock(Arc<File>);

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
            Ok(()) => {
                let file = Arc::new(file);
                remember(folder, &file);
                return Ok(Lock(file));
            }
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

/// Whether there is anything in this folder that a central database would know
/// about. Without one it is all unexplained, and the database is missing.
fn is_used(folder: &Path) -> Result<bool> {
    let list = |folder: &Path| match std::fs::read_dir(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        found => {
            let files = found.and_then(|files| files.collect::<std::io::Result<Vec<_>>>());
            files.map_err(|e| Error::io(folder, &e))
        }
    };
    for name in ["nodes", "logs", "folders"] {
        if !list(&folder.join(name))?.is_empty() {
            return Ok(true);
        }
    }
    // The folders for blobs, apart from the one for half-written files.
    let blobs = list(&folder.join("blobs"))?;
    let reached = folder.join(reached::REACHED).exists();
    // Changes that were not moved into the database yet, and it is gone.
    let log = std::fs::metadata(folder.join("org.db-wal"));
    let only_log = !folder.join("org.db").exists() && log.is_ok_and(|log| log.len() > 0);
    Ok(reached || only_log || blobs.iter().any(|one| one.file_name() != "new"))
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
        self.clear_leftovers(&create.id)?;
        let made = if has_file(&create.kind) {
            self.create_with_file(create)
        } else {
            let held = create.blobs.clone();
            let seal = self.seal.clone();
            let made = self
                .central
                .write(move |conn| central::create(conn, create, None, &seal));
            let_go(held, made.as_ref().err());
            made
        }?;
        self.after_a_change();
        Ok(made)
    }

    fn save(&self, save: Save) -> Result<Saved> {
        let records = |c: &Change| !matches!(c, Change::Contents(_));
        let saved = if has_file(&save.kind) || save.outcome.changes.iter().any(records) {
            self.save_inside(save)
        } else {
            let held = save.blobs.clone();
            let saved = self.central.write(move |conn| central::save(conn, save));
            let_go(held, saved.as_ref().err());
            saved
        }?;
        self.after_a_change();
        Ok(saved)
    }

    fn edit(&self, edit: Edit) -> Result<Saved> {
        let seal = self.seal.clone();
        let saved = self
            .central
            .write(move |conn| central::edit(conn, edit, &seal))?;
        self.after_a_change();
        Ok(saved)
    }

    fn create_all(&self, all: Vec<Create>) -> Result<Vec<Saved>> {
        for create in &all {
            check_id(&create.id)?;
            if has_file(&create.kind) {
                let why = format!("a {} is made by itself", create.kind.id);
                return Err(Error::refused(why));
            }
            self.clear_leftovers(&create.id)?;
        }
        let held: Vec<_> = all.iter().flat_map(|it| it.blobs.clone()).collect();
        let seal = self.seal.clone();
        let made = self
            .central
            .write(move |conn| central::create_all(conn, all, &seal));
        let_go(held, made.as_ref().err());
        let made = made?;
        self.after_a_change();
        Ok(made)
    }

    fn delete(&self, delete: Delete) -> Result<Saved> {
        let saved = self.delete_all(delete)?;
        self.after_a_change();
        Ok(saved)
    }

    fn put_blob(&self, label: &str, from: &mut dyn Read) -> Result<Held> {
        self.blobs.put(label, from)
    }

    fn mark(&self, label: &str, what: &str, bytes: u64) -> Held {
        self.blobs.mark(label, what, bytes)
    }

    fn settle(&self, node: &str, rev: Rev, to: Settled) -> Result<()> {
        let held = match &to {
            Settled::Here(held) => vec![held.clone()],
            Settled::There => vec![],
        };
        let node = node.to_owned();
        let settled = self
            .central
            .write(move |conn| central::settle(conn, &node, rev, &to));
        let_go(held, settled.as_ref().err());
        settled
    }

    fn read_blob(&self, id: &str) -> Result<Box<dyn Read + Send>> {
        self.blobs.read(central::named(id)?)
    }

    fn blob_size(&self, id: &str) -> Result<u64> {
        self.blobs.size(central::named(id)?)
    }

    fn read_blob_from(&self, id: &str, from: u64) -> Result<Box<dyn Read + Send>> {
        self.blobs.read_from(central::named(id)?, from)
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

    fn last_change(&self) -> Result<i64> {
        self.central.read(central::last_change)
    }

    fn contents(&self, node: &str) -> Result<Seen<Option<Blob>>> {
        self.central.read(|conn| central::contents(conn, node))
    }

    fn versions(&self, node: &str) -> Result<Vec<Version>> {
        self.central.read(|conn| central::versions(conn, node))
    }

    fn memo(&self, node: &str, runner: &str) -> Result<Value> {
        // Kinds that are made of records keep it with them, and the others in
        // the central database. A runner is of one kind, so it is in one place.
        let here = self
            .central
            .read(|conn| central::memo(conn, node, runner))?;
        match here {
            Some(memo) => Ok(memo),
            None => self.inside(node, |file| file.memo(runner)),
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
        let failed = self.log()?;
        self.logs.activity(ask, failed)
    }

    fn openings(&self, ask: &Ask) -> Result<Vec<Opening>> {
        let failed = self.write_visits()?;
        self.logs.openings(ask, failed)
    }

    fn disk(&self) -> DiskIs {
        self.look_at_disk()
    }

    fn tidy(&self) -> Result<()> {
        self.keep_tidy()
    }

    fn clean_up(&self) -> Result<Cleaned> {
        self.remove_unused_blobs()
    }

    fn secret(&self, node: &str, name: &str) -> Result<Option<Secret>> {
        let sealed = self
            .central
            .read(|conn| central::sealed(conn, node, name))?;
        sealed
            .map(|sealed| self.seal.open(node, name, &sealed))
            .transpose()
    }

    fn secrets(&self, node: &str) -> Result<Vec<String>> {
        self.central.read(|conn| central::secrets(conn, node))
    }

    fn seal(&self, node: &str, about: &str, secret: &Secret) -> Result<Vec<u8>> {
        // Written down before the first one leaves here. What was sealed is in a
        // record, where nobody looks for it when the key is missing.
        let others = self.central.read(central::has_sealed)?;
        let sealed = self.seal.close(node, &sealed_as(about), secret, others)?;
        if !self.central.read(central::has_sealed_records)? {
            self.central.write(central::note_sealed)?;
        }
        Ok(sealed)
    }

    fn unseal(&self, node: &str, about: &str, sealed: &[u8]) -> Result<Secret> {
        self.seal.open(node, &sealed_as(about), sealed)
    }

    fn folder(&self, node: &str) -> Result<PathBuf> {
        self.make_folder(node)
    }

    fn measure(&self, node: &str) -> Result<u64> {
        self.measure_folder(node)
    }

    fn tell(&self, node: &str, by: By, tell: Vec<Tell>) -> Result<()> {
        let node = node.to_owned();
        self.central.write(move |conn| {
            central::entry(conn, &node)?;
            let has = |hash| central::node_mentions(conn, &node, hash);
            central::blobs_are_known(&tell, &[], has)?;
            central::tell(conn, &node, &by, &tell)
        })
    }

    fn notices(
        &self,
        user: &str,
        unseen: bool,
        kinds: Option<&[String]>,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<Notice>> {
        self.central
            .read(|conn| central::notices(conn, user, unseen, kinds, before, limit))
    }

    fn count_unseen(&self, user: &str) -> Result<u64> {
        self.central.read(|conn| central::count_unseen(conn, user))
    }

    fn see(&self, user: &str, which: Which, at: Time) -> Result<()> {
        let user = user.to_owned();
        self.central
            .write(move |conn| central::see(conn, &user, &which, at))
    }

    fn due(&self, by: Time, limit: usize) -> Result<Vec<Due>> {
        let next = self.next_wake()?;
        if next.is_none_or(|next| next > by) {
            return Ok(Vec::new()); // Nothing to write down.
        }
        self.central
            .write(move |conn| central::due(conn, by, limit))
    }

    fn next_wake(&self) -> Result<Option<Time>> {
        self.central.read(central::next_wake)
    }

    fn edit_all(&self, edits: Vec<Edit>) -> Result<Vec<Saved>> {
        let seal = self.seal.clone();
        let saved = self
            .central
            .write(move |conn| central::edit_all(conn, edits, &seal))?;
        self.after_a_change();
        Ok(saved)
    }

    fn child(&self, node: &str, name: &str) -> Result<Option<Entry>> {
        self.central.read(|conn| central::child(conn, node, name))
    }

    fn all_children(&self, node: &str, after: Option<&str>, limit: usize) -> Result<Vec<Entry>> {
        self.central
            .read(|conn| central::all_children(conn, node, after, limit))
    }

    fn ids_in(
        &self,
        node: &str,
        kinds: &[&str],
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>> {
        self.central
            .read(|conn| central::ids_in(conn, node, kinds, after, limit))
    }

    fn trashed(&self, before: Option<(Time, String)>, limit: usize) -> Result<Vec<Entry>> {
        self.central
            .read(|conn| central::trashed(conn, before, limit))
    }

    fn of_kinds(
        &self,
        kinds: &[&str],
        after: Option<(&str, &str)>,
        limit: usize,
    ) -> Result<Vec<Entry>> {
        self.central
            .read(|conn| central::of_kinds(conn, kinds, after, limit))
    }

    fn shared_with(&self, user: &str) -> Result<Vec<(String, Share)>> {
        self.central.read(|conn| central::shared_with(conn, user))
    }

    fn all_limited(&self) -> Result<Vec<String>> {
        self.central.read(central::all_limited)
    }

    fn mentions(&self, node: &str, blob: &str) -> Result<bool> {
        let hash = central::named(blob)?;
        self.central
            .read(|conn| central::node_mentions(conn, node, hash))
    }

    fn changes_of(&self, node: &str, before: Option<i64>, limit: usize) -> Result<Vec<Changed>> {
        self.central
            .read(|conn| central::changes_of(conn, node, before, limit))
    }

    fn moves(&self, node: &str) -> Result<Vec<Changed>> {
        self.central.read(|conn| central::moves(conn, node))
    }

    fn changes_by(
        &self,
        user: &str,
        through: Option<&str>,
        since: Time,
        limit: usize,
    ) -> Result<Vec<Changed>> {
        self.central
            .read(|conn| central::changes_by(conn, user, through, since, limit))
    }

    fn changed_by_request(&self, request: &str) -> Result<Vec<i64>> {
        self.central
            .read(|conn| central::changed_by_request(conn, request))
    }

    fn changed_in(&self, node: &str, rev: Rev) -> Result<Vec<(String, String, Was)>> {
        self.inside(node, |file| file.changed_in(rev))
    }

    fn keep(&self, all: Vec<Keep>) -> Result<()> {
        self.central.write(move |conn| central::keep(conn, &all))
    }

    fn kept(&self, kind: &str, key: &str) -> Result<Option<Kept>> {
        self.central.read(|conn| central::kept(conn, kind, key))
    }

    fn kept_by(&self, kind: &str, owner: Option<&str>) -> Result<Vec<Kept>> {
        self.central
            .read(|conn| central::kept_by(conn, kind, owner))
    }

    fn total(&self, node: &str) -> Result<Usage> {
        self.central.read(|conn| central::total(conn, node))
    }

    fn point(&self, from: &str, to: Vec<String>) -> Result<()> {
        // Texts are read again after every change, and few of them point somewhere
        // else then. Most point nowhere.
        let points = |conn: &_| central::points_there(conn, from, Found::Text, &to);
        if self.central.read(points)? {
            return Ok(());
        }
        let from = from.to_owned();
        self.central
            .write(move |conn| central::point(conn, &from, Found::Text, &to))
    }

    fn pointing_at(
        &self,
        node: &str,
        after: Option<&Pointer>,
        limit: usize,
    ) -> Result<Vec<Pointer>> {
        self.central
            .read(|conn| central::pointing_at(conn, node, after, limit))
    }

    fn changed(
        &self,
        node: &str,
        kind: &str,
        after: Rev,
        limit: usize,
    ) -> Result<Seen<Vec<Moved>>> {
        self.inside(node, |file| file.changed(kind, after, limit))
    }

    fn answered(&self, node: &str, request: &str) -> Result<Option<Saved>> {
        self.first_answer(node, request)
    }

    fn change(&self, number: i64) -> Result<Option<Changed>> {
        self.central.read(|conn| central::change(conn, number))
    }
}

/// What something in a record is sealed as. No secret can have such a name, so
/// neither opens in the place of the other.
fn sealed_as(about: &str) -> String {
    format!("record {about}")
}
