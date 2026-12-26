//! The one SQLite file a device has.

use crate::{Error, Result, hold};
use nbk_core::NodeId;
use rusqlite::{Connection, OpenFlags, Row, ToSql};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Steps are only ever added at the end. Never change one that was released.
const LAYOUT: &[&str] = &[
    "
-- One row.
CREATE TABLE about (
  one     INTEGER PRIMARY KEY CHECK (one = 1),
  -- The number of the last change of the server that is in here. Null before
  -- anything was asked.
  last    INTEGER,
  -- Goes up by one with every change on this device. Used wherever an order is
  -- needed, because clocks jump.
  tick    INTEGER NOT NULL,
  -- What people here can open may have changed, so look at everything again.
  again   INTEGER NOT NULL,
  -- Everything waits until somebody says otherwise.
  paused  INTEGER NOT NULL,
  -- Who we are, as `me` last said, and every kind of node, as JSON.
  me      TEXT,
  kinds   TEXT
) STRICT;
INSERT INTO about VALUES (1, NULL, 0, 0, 0, NULL, NULL);

-- Every node this device knows of.
CREATE TABLE nodes (
  id          TEXT PRIMARY KEY,
  -- What the server said last, as JSON. Null while it has not heard of it.
  told        TEXT,
  told_parent TEXT,
  -- What it is here: what the server said, and on top of that everything that
  -- waits to go out.
  parent      TEXT,
  name        TEXT NOT NULL,
  key         TEXT NOT NULL,
  kind        TEXT NOT NULL,
  holds       INTEGER NOT NULL,
  hash        TEXT,
  bytes       INTEGER,
  -- The revision by which the server had these contents.
  since       INTEGER NOT NULL,
  gone        INTEGER NOT NULL,
  -- Whether everything in it is known.
  listed      INTEGER NOT NULL,
  -- Somebody chose to always sync it.
  chosen      INTEGER NOT NULL,
  -- 0 is only known, 1 was opened, 2 is always synced, here or from above.
  keep        INTEGER NOT NULL,
  -- The revision of the records that are here, and whether that is all of them.
  have        INTEGER,
  whole       INTEGER NOT NULL,
  -- The tick at which we heard that somebody else made it or changed what is in
  -- it.
  news        INTEGER NOT NULL,
  -- The tick at which it was last used here.
  used        INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX nodes_in ON nodes (parent, key);
CREATE INDEX nodes_told_in ON nodes (told_parent);
CREATE INDEX nodes_with ON nodes (hash) WHERE hash IS NOT NULL;
CREATE INDEX nodes_kept ON nodes (keep, used) WHERE keep > 0;

-- Records in nodes. `fields` is what a record is here, or null if it was removed
-- here. `told` is what the server has, or null if it has none, and only counts
-- while something waits. Otherwise `same` is 1.
CREATE TABLE records (
  node   TEXT NOT NULL,
  kind   TEXT NOT NULL,
  id     TEXT NOT NULL,
  fields TEXT,
  told   TEXT,
  same   INTEGER NOT NULL,
  PRIMARY KEY (node, kind, id)
) STRICT, WITHOUT ROWID;

-- What waits to go out, in order.
CREATE TABLE waiting (
  seq     INTEGER PRIMARY KEY AUTOINCREMENT,
  -- The ID it is sent with, every time, so that it is done once.
  request TEXT NOT NULL UNIQUE,
  node    TEXT,
  -- The folder it goes into, if it does.
  into_   TEXT,
  what    TEXT NOT NULL,
  at      INTEGER NOT NULL,
  tick    INTEGER NOT NULL,
  -- Set if the server refused it and it stays here, as JSON.
  stuck   TEXT
) STRICT;
CREATE INDEX waiting_on ON waiting (node);
CREATE INDEX waiting_into ON waiting (into_);

-- Which records the waiting changes are about.
CREATE TABLE waiting_records (
  node TEXT NOT NULL,
  kind TEXT NOT NULL,
  id   TEXT NOT NULL,
  seq  INTEGER NOT NULL,
  PRIMARY KEY (node, kind, id, seq)
) STRICT, WITHOUT ROWID;

-- What people should know: a change that was refused, both versions kept, work
-- of yours that has nowhere to go.
CREATE TABLE notes (
  id   INTEGER PRIMARY KEY AUTOINCREMENT,
  at   INTEGER NOT NULL,
  what TEXT NOT NULL
) STRICT;

-- Contents in the folder next to this file.
CREATE TABLE contents (
  hash  TEXT PRIMARY KEY,
  bytes INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- What there is to do, apart from what waits to go out.
CREATE TABLE todo (
  what TEXT NOT NULL,
  node TEXT NOT NULL,
  PRIMARY KEY (what, node)
) STRICT, WITHOUT ROWID;

-- Nodes that turned out to be another one, when two devices made the same.
CREATE TABLE alias (
  id  TEXT PRIMARY KEY,
  now TEXT NOT NULL
) STRICT, WITHOUT ROWID;

-- The kind of one node, where people define its fields.
CREATE TABLE kinds (
  node TEXT PRIMARY KEY,
  kind TEXT NOT NULL
) STRICT, WITHOUT ROWID;
",
    "
-- 1 if the server said that we are signed out. Then nothing is shown until the same
-- person is back. 2 if we were cut off, and the copies of what it has are removed.
ALTER TABLE about ADD COLUMN out INTEGER NOT NULL DEFAULT 0;

-- Contents that an app gave us, until the server has something that mentions
-- them. Nothing else may know of them, so they are never cleared.
CREATE TABLE handed (
  hash TEXT PRIMARY KEY,
  tick INTEGER NOT NULL,
  -- By the clock of this device.
  at   INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
",
    "
-- The hashes of contents that the server has or had. So they are safe there.
CREATE TABLE versions (
  hash TEXT PRIMARY KEY
) STRICT, WITHOUT ROWID;

-- Folders on this computer that are kept in step with a node.
CREATE TABLE folders (
  id    INTEGER PRIMARY KEY AUTOINCREMENT,
  node  TEXT NOT NULL,
  path  TEXT NOT NULL UNIQUE,
  -- We put it there.
  made  INTEGER NOT NULL,
  -- Somebody wants it gone from this computer.
  leaving INTEGER NOT NULL DEFAULT 0,
  -- Is also in a file inside it, so we know it again.
  mark  TEXT NOT NULL,
  state TEXT NOT NULL
) STRICT;

-- What was on the disk when we last looked, or put it there.
CREATE TABLE files (
  folder    INTEGER NOT NULL,
  node      TEXT NOT NULL,
  -- The node of the folder it is in. Null if it is not there yet.
  parent    TEXT,
  name      TEXT NOT NULL,
  -- The name without the differences that some disks do not see.
  key       TEXT NOT NULL,
  is_folder INTEGER NOT NULL,
  hash      TEXT,
  seen      TEXT,
  -- What is about to be done with it.
  next      TEXT,
  PRIMARY KEY (folder, node)
) STRICT, WITHOUT ROWID;
CREATE INDEX files_in ON files (folder, parent, key);
CREATE INDEX files_with ON files (hash) WHERE hash IS NOT NULL;

-- What is not kept in step in a folder, and why.
CREATE TABLE problems (
  folder INTEGER NOT NULL,
  path   TEXT NOT NULL,
  why    TEXT NOT NULL,
  at     INTEGER NOT NULL,
  PRIMARY KEY (folder, path)
) STRICT, WITHOUT ROWID;
",
    "
-- Contents that are on another server, and that nobody there or here had read. The
-- server gives them a mark in place of a hash. Once they arrived here, this says
-- which contents it stands for.
CREATE TABLE marks (
  mark TEXT PRIMARY KEY,
  hash TEXT NOT NULL
) STRICT, WITHOUT ROWID;
",
    "
-- The kind of a folder that something else keeps in step, such as Git.
ALTER TABLE folders ADD COLUMN own TEXT;
-- The folder that it came to this computer with. Null if somebody chose it by itself.
ALTER TABLE folders ADD COLUMN inside INTEGER;
-- The number that the disk gave it, to know it again after somebody moved it. Null if
-- it was never there.
ALTER TABLE folders ADD COLUMN file INTEGER;
-- Where it was, while it is on its way to another place.
ALTER TABLE folders ADD COLUMN was TEXT;
-- How it stood the last time.
ALTER TABLE folders ADD COLUMN said TEXT;
",
    "
-- Stands for the change with the number in `last`, so that the server can tell
-- whether it still has the same past.
ALTER TABLE about ADD COLUMN mark TEXT;

-- What the server called its last start, and the tick up to which everything it
-- told us is in `last`. What came after that is lost if it was put back from a
-- backup in between, and `last` does not show it.
ALTER TABLE about ADD COLUMN started TEXT;
ALTER TABLE about ADD COLUMN sure INTEGER NOT NULL DEFAULT 0;

-- When the server last confirmed a change of ours, and when it last told us
-- something new about a node, as ticks.
ALTER TABLE about ADD COLUMN sent INTEGER NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN told_at INTEGER NOT NULL DEFAULT 0;

-- 1 if the server was put back from a backup since it told us about a node. Then
-- nothing about it is sent before it was asked for again.
ALTER TABLE nodes ADD COLUMN before INTEGER NOT NULL DEFAULT 0;

-- The number of the last change after which somebody else may have lost access to
-- something here, and what stands for it. If the server was put back from before
-- that, `held` is 1 until a person decides: what goes back would be open to them.
ALTER TABLE about ADD COLUMN closed INTEGER;
ALTER TABLE about ADD COLUMN closed_mark TEXT;
ALTER TABLE about ADD COLUMN held INTEGER NOT NULL DEFAULT 0;

-- 1 if what a change brings was written before the server was put back.
ALTER TABLE waiting ADD COLUMN before INTEGER NOT NULL DEFAULT 0;

-- The records the server had before that, until they were compared with the ones
-- it has now.
CREATE TABLE records_before (
  node   TEXT NOT NULL,
  kind   TEXT NOT NULL,
  id     TEXT NOT NULL,
  fields TEXT NOT NULL,
  PRIMARY KEY (node, kind, id)
) STRICT, WITHOUT ROWID;
",
];

/// An open file, with one writer and a few readers.
pub(crate) struct Db {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
    /// Something was forgotten, so there may be contents that nothing needs.
    pub dropped: AtomicBool,
    _lock: File,
}

/// The inside of a change to the file.
pub(crate) struct Tx<'a> {
    pub conn: &'a Connection,
    /// Nodes that look different now, to tell whoever shows them.
    pub touched: RefCell<BTreeSet<NodeId>>,
    /// See [`Db::dropped`].
    pub dropped: Cell<bool>,
}

impl std::ops::Deref for Tx<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Tx<'_> {
    /// Says that a node looks different now.
    pub fn touch(&self, node: &NodeId) {
        self.touched.borrow_mut().insert(node.clone());
    }

    /// The next number in the order of what happens on this device.
    pub fn tick(&self) -> Result<i64> {
        let sql = "UPDATE about SET tick = tick + 1 RETURNING tick";
        Ok(self.prepare_cached(sql)?.query_row([], |r| r.get(0))?)
    }
}

impl Db {
    pub fn open(folder: &Path) -> Result<Self> {
        let path = folder.join("device.db");
        let lock = folder.join("device.lock");
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock)
            .map_err(|e| Error::io(&lock, &e))?;
        if file.try_lock().is_err() {
            let folder = folder.display().to_string();
            return Err(Error::InUse { folder });
        }
        let writer = connect(&path)?;
        let version =
            writer.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
        if version > LAYOUT.len() {
            return Err(Error::Newer);
        }
        if version < LAYOUT.len() {
            let tx = writer.unchecked_transaction()?;
            for step in &LAYOUT[version..] {
                tx.execute_batch(step)?;
            }
            tx.pragma_update(None, "user_version", LAYOUT.len() as u32)?;
            tx.commit()?;
        }
        Ok(Self {
            path,
            writer: Mutex::new(writer),
            readers: Mutex::default(),
            dropped: AtomicBool::new(true),
            _lock: file,
        })
    }

    /// Changes something that only exists here, such as what somebody just wrote.
    /// When it returns, that survives losing power.
    pub fn save<T>(
        &self,
        work: impl FnOnce(&Tx<'_>) -> Result<T>,
    ) -> Result<(T, BTreeSet<NodeId>)> {
        self.write(true, work)
    }

    /// Changes something that can be found out again. It survives the end of the
    /// program, and may be lost with the power. What was saved after it never
    /// survives without it.
    pub fn note<T>(
        &self,
        work: impl FnOnce(&Tx<'_>) -> Result<T>,
    ) -> Result<(T, BTreeSet<NodeId>)> {
        self.write(false, work)
    }

    fn write<T>(
        &self,
        flush: bool,
        work: impl FnOnce(&Tx<'_>) -> Result<T>,
    ) -> Result<(T, BTreeSet<NodeId>)> {
        let conn = hold(&self.writer);
        let flush = if cfg!(test) {
            // The system keeps running when a test ends the program.
            "off"
        } else if flush {
            "full"
        } else {
            "normal"
        };
        conn.pragma_update(None, "synchronous", flush)?;
        let within = conn.unchecked_transaction()?;
        let tx = Tx {
            conn: &within,
            touched: RefCell::default(),
            dropped: Cell::default(),
        };
        let done = work(&tx)?;
        let (touched, dropped) = (tx.touched.into_inner(), tx.dropped.get());
        within.commit()?;
        if dropped {
            self.dropped.store(true, Ordering::Release);
        }
        Ok((done, touched))
    }

    /// Makes sure that nothing of what was deleted is left in the file or next to it.
    pub fn scrub(&self) -> Result<()> {
        let conn = hold(&self.writer);
        // Fails if somebody is reading, and then the next time does it.
        conn.pragma_update_and_check(None, "wal_checkpoint", "truncate", |_| Ok(()))?;
        Ok(())
    }

    /// Looks at the file as it is at one moment. Never waits for a write.
    pub fn read<T>(&self, look: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let kept = hold(&self.readers).pop();
        let conn = match kept {
            Some(conn) => conn,
            None => connect(&self.path)?,
        };
        let within = conn.unchecked_transaction()?;
        let seen = look(&within);
        drop(within);
        let mut readers = hold(&self.readers);
        if readers.len() < 4 {
            readers.push(conn);
        }
        seen
    }
}

fn connect(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    // On Apple systems an ordinary flush stops at the disk's own cache.
    conn.pragma_update(None, "fullfsync", !cfg!(test))?;
    conn.pragma_update(None, "checkpoint_fullfsync", !cfg!(test))?;
    conn.pragma_update_and_check(None, "journal_mode", "wal", |_| Ok(()))?;
    conn.pragma_update(None, "trusted_schema", false)?;
    // What is deleted here can be something that somebody may not see any more.
    conn.pragma_update_and_check(None, "secure_delete", true, |_| Ok(()))?;
    conn.set_prepared_statement_cache_capacity(128);
    Ok(conn)
}

/// Every row a question finds.
pub(crate) fn all<T>(
    conn: &Connection,
    sql: &str,
    values: &[&dyn ToSql],
    mut read: impl FnMut(&Row<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query(values)?;
    let mut out = Vec::new();
    while let Some(row) = found.next()? {
        out.push(read(row)?);
    }
    Ok(out)
}

/// The first row a question finds.
pub(crate) fn one<T>(
    conn: &Connection,
    sql: &str,
    values: &[&dyn ToSql],
    read: impl FnOnce(&Row<'_>) -> Result<T>,
) -> Result<Option<T>> {
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query(values)?;
    found.next()?.map(read).transpose()
}

/// Does something to the file, and says how many rows it was about.
pub(crate) fn run(conn: &Connection, sql: &str, values: &[&dyn ToSql]) -> Result<usize> {
    Ok(conn.prepare_cached(sql)?.execute(values)?)
}

/// An ID from the file.
pub(crate) fn id(row: &Row<'_>, column: usize) -> Result<NodeId> {
    let text: String = row.get(column)?;
    text.parse()
        .map_err(|_| Error::broken(format!("{text:?} is not an ID")))
}

/// An ID from the file, if there is one.
pub(crate) fn maybe_id(row: &Row<'_>, column: usize) -> Result<Option<NodeId>> {
    let text: Option<String> = row.get(column)?;
    match text {
        Some(_) => id(row, column).map(Some),
        None => Ok(None),
    }
}
