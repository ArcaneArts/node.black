//! `search.db`: what is in it, how it is opened, and what happens if it is
//! damaged.
//!
//! Nothing in here is the only copy of anything. So it is written with fewer
//! flushes than the store: losing power can lose the last moments, and those are
//! read again from the list of changes. If the file itself is damaged, it is
//! thrown away and made again.

use crate::hold;
use rusqlite::config::DbConfig;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Goes up with every change to the layout or to how text becomes words. An index
/// with another number is made again.
const VERSION: i64 = 7;

const LAYOUT: &str = "
CREATE TABLE facts (name TEXT PRIMARY KEY, value INTEGER NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE kinds (num INTEGER PRIMARY KEY, id TEXT NOT NULL) STRICT;

-- Every node, and everybody's own part of a node with personal records.
CREATE TABLE nodes (
  num     INTEGER PRIMARY KEY,
  id      TEXT NOT NULL,
  owner   TEXT NOT NULL,     -- whose part of it, or empty
  parent  INTEGER NOT NULL,
  kind    INTEGER NOT NULL,
  flags   INTEGER NOT NULL,
  name    TEXT NOT NULL,
  changed INTEGER NOT NULL,
  at      INTEGER,           -- when its contents say they are from
  people  TEXT NOT NULL,     -- who it is by, with spaces between
  place   INTEGER NOT NULL,  -- where its name is in the index, or 0
  tags    TEXT NOT NULL,     -- the facts about its own text
  stamp   TEXT NOT NULL DEFAULT '', -- what its own text was made from
  mark    TEXT               -- who can open it, if that is special
) STRICT;
CREATE UNIQUE INDEX nodes_by_id ON nodes (id, owner);
-- What the map in memory needs. Reading only this, a start does not have to go
-- through every name.
CREATE INDEX nodes_in_short ON nodes (parent, kind, flags);
CREATE INDEX nodes_marked ON nodes (num) WHERE mark IS NOT NULL;
-- Only what others can be in. For looking around from the top down.
CREATE INDEX nodes_by_parent ON nodes (parent) WHERE flags & 17 != 0;

-- How far the inside of a node was read.
CREATE TABLE marks (
  num   INTEGER PRIMARY KEY,
  mark  TEXT NOT NULL,
  names TEXT NOT NULL DEFAULT ''  -- what the names of what is listed below it were made from
) STRICT;

-- The text of everything that has any, a part of a long text in each row. This
-- is also what embeddings can be made from without asking a driver again.
CREATE TABLE texts (
  place   INTEGER PRIMARY KEY,
  num     INTEGER NOT NULL,
  part    TEXT NOT NULL,     -- the rest of the ref: empty, /path or #kind/id
  section INTEGER NOT NULL,
  begins  INTEGER NOT NULL,  -- characters of the whole text before this one
  title   TEXT NOT NULL,
  at      INTEGER,           -- when it happened, if its driver said so
  time    INTEGER NOT NULL,  -- the same, or when it last changed
  tags    TEXT NOT NULL,
  text    TEXT NOT NULL,
  stamp   TEXT NOT NULL,     -- what it was made from
  needs   TEXT NOT NULL,     -- types of other records its driver looked at
  author  TEXT NOT NULL,     -- who it is from: a user, or a name and an address
  page    INTEGER NOT NULL,  -- how many pages started before this section
  sheet   TEXT NOT NULL      -- what the last one of those is called
) STRICT;
CREATE UNIQUE INDEX texts_by_part ON texts (num, part, section);

-- The same for all texts in a node together. When a record of such a type
-- changes, whatever was made with it is read again. `own` is for the text of the
-- node itself.
CREATE TABLE needs (
  num  INTEGER NOT NULL,
  kind TEXT NOT NULL,
  own  INTEGER NOT NULL,
  PRIMARY KEY (num, kind, own)
) STRICT, WITHOUT ROWID;

-- What is still to be looked at. `what` is also the order.
CREATE TABLE waiting (
  what INTEGER NOT NULL,
  num  INTEGER NOT NULL,
  mark TEXT NOT NULL,
  PRIMARY KEY (what, num)
) STRICT, WITHOUT ROWID;

-- What a driver could not read. Asked again after the next start.
CREATE TABLE failed (
  num   INTEGER NOT NULL,
  part  TEXT NOT NULL,
  owner TEXT NOT NULL,
  PRIMARY KEY (num, part, owner)
) STRICT, WITHOUT ROWID;

-- What each user opened, how much that counts, and when they were last there
-- themselves, or 0. Read only for that user.
CREATE TABLE used (
  user  TEXT NOT NULL,
  num   INTEGER NOT NULL,
  part  TEXT NOT NULL,
  score REAL NOT NULL,
  last  INTEGER NOT NULL,
  been  INTEGER NOT NULL,
  PRIMARY KEY (user, num, part)
) STRICT, WITHOUT ROWID;

-- Every word and fact there is, to find out which ones start with what was
-- typed, and which ones were meant. Also backwards, for the second half of a
-- compound.
CREATE TABLE words (word TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
CREATE TABLE sdrow (word TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
-- What was written together, in one piece, and how many letters its first part
-- has.
CREATE TABLE joins (
  word  TEXT PRIMARY KEY,
  first INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- The index itself. `more` has other ways to write words, the starts of words,
-- and the facts. SQLite can keep the starts of words as well, but it does so for
-- everything, facts included, and that took more room than all the rest.
CREATE VIRTUAL TABLE names USING fts5(
  title, more, content='', contentless_delete=1,
  tokenize=\"ascii tokenchars '_=-+~^'\");
CREATE VIRTUAL TABLE bodies USING fts5(
  title, body, more, content='', contentless_delete=1,
  tokenize=\"ascii tokenchars '_=-+~^'\");
-- How many bytes of new words are kept in memory before they are written. With
-- the usual 1 MB, many texts at once end up in many small pieces that have to be
-- merged again and again.
INSERT INTO names (names, rank) VALUES ('hashsize', 16777216);
INSERT INTO bodies (bodies, rank) VALUES ('hashsize', 16777216);
";

/// What can go wrong in here.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Fault {
    /// The file is damaged. It has to be made again.
    Damaged,
    /// Anything else, in words.
    Broken(String),
    /// Whoever was asked for something said no.
    Told(nbk_core::Error),
}

pub(crate) type Result<T> = std::result::Result<T, Fault>;

impl From<rusqlite::Error> for Fault {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Self::Damaged,
            _ => Self::Broken(format!("the search index: {e}")),
        }
    }
}

impl From<nbk_core::Error> for Fault {
    fn from(e: nbk_core::Error) -> Self {
        Self::Told(e)
    }
}

impl From<Fault> for nbk_core::Error {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Damaged => Self::Unavailable {
                what: "search".into(),
            },
            Fault::Broken(why) => Self::broken(why),
            Fault::Told(e) => e,
        }
    }
}

/// The open file: one connection that writes and a few that read.
pub(crate) struct Db {
    path: PathBuf,
    /// The folder it is in, open from the start. Windows opens no folders.
    folder: Option<File>,
    writer: Mutex<Connection>,
    idle: Mutex<Vec<Connection>>,
}

/// Connections to keep for the next question.
const IDLE: usize = 8;

impl Db {
    /// Opens the index, or makes an empty one if there is none that can be used.
    pub fn open(path: &Path) -> Result<Self> {
        match Self::try_open(path) {
            Ok(db) => Ok(db),
            Err(Fault::Damaged) => {
                Self::remove(path)?;
                Self::try_open(path)
            }
            Err(e) => Err(e),
        }
    }

    fn try_open(path: &Path) -> Result<Self> {
        let conn = connect(path)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version == 0 {
            // New, or it died before this was finished.
            let empty: bool =
                conn.query_row("SELECT count(*) = 0 FROM sqlite_schema", (), |r| r.get(0))?;
            if !empty {
                return Err(Fault::Damaged);
            }
            let all = format!("BEGIN; {LAYOUT} PRAGMA user_version = {VERSION}; COMMIT;");
            conn.execute_batch(&all)?;
        } else if version != VERSION {
            return Err(Fault::Damaged);
        }
        // Copying the log into the file is most of the work of making a large
        // index, because the pages it changes are all over the file. Done after
        // 64 MB and not after 4, each page is copied far less often.
        let _: i64 = conn.query_row("PRAGMA wal_autocheckpoint = 16000", (), |row| row.get(0))?;
        let folder = path.parent().and_then(|folder| File::open(folder).ok());
        Ok(Self {
            path: path.to_owned(),
            folder,
            writer: Mutex::new(conn),
            idle: Mutex::default(),
        })
    }

    /// Throws the file away.
    pub fn remove(path: &Path) -> Result<()> {
        for ending in ["", "-wal", "-shm"] {
            let mut file = path.as_os_str().to_owned();
            file.push(ending);
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Fault::Broken(format!(
                        "the search index cannot be removed: {e}"
                    )));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Saves all of it, or nothing if it fails.
    pub fn write<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = hold(&self.writer);
        let all = conn.transaction()?;
        let done = work(&all)?;
        all.commit()?;
        Ok(done)
    }

    /// Looks at everything as it is at one moment.
    pub fn read<T>(&self, look: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.is_on_its_disk()?;
        let idle = hold(&self.idle).pop();
        let mut conn = match idle {
            Some(conn) => conn,
            None => connect(&self.path)?,
        };
        let moment = conn.transaction()?;
        let seen = look(&moment)?;
        moment.finish()?;
        let mut idle = hold(&self.idle);
        if idle.len() < IDLE {
            idle.push(conn);
        }
        Ok(seen)
    }

    /// If the disk was pulled out, nothing is read here any more, also once it is
    /// back. SQLite would go on with what it remembers of the file, and another
    /// computer may have changed that. See `ours.rs` in the store.
    fn is_on_its_disk(&self) -> Result<()> {
        match self.folder.as_ref().map(File::metadata) {
            Some(Err(e)) => Err(Fault::Broken(format!(
                "the search index is on a disk that is or was gone: {e}"
            ))),
            _ => Ok(()),
        }
    }
}

/// For this program and no other one. The index of the log is then in ordinary
/// memory and not in a mapped file, which would end the whole program if the disk
/// went away.
fn open_alone(path: &Path) -> rusqlite::Result<Connection> {
    match cfg!(unix) {
        true => Connection::open_with_flags_and_vfs(path, OpenFlags::default(), "unix-excl"),
        false => Connection::open(path),
    }
}

fn connect(path: &Path) -> Result<Connection> {
    let conn = open_alone(path)?;
    conn.busy_timeout(Duration::from_secs(10))?;
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "wal", |r| r.get(0))?;
    if mode != "wal" {
        return Err(Fault::Broken(format!("the search index is in {mode} mode")));
    }
    // Otherwise SQLite plans a statement anew for each value it is given. The
    // text index asks its own tables once for every word and segment, and most of
    // the time went into that.
    conn.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    // Enough to never be damaged by losing power. See the top of this file.
    conn.pragma_update(None, "synchronous", "normal")?;
    conn.pragma_update(None, "trusted_schema", false)?;
    // Kilobytes, for each connection.
    conn.pragma_update(None, "cache_size", -32_768)?;
    conn.set_prepared_statement_cache_capacity(64);
    Ok(conn)
}

/// A value kept under a name.
pub(crate) fn fact(conn: &Connection, name: &str) -> Result<Option<i64>> {
    let mut ask = conn.prepare_cached("SELECT value FROM facts WHERE name = ?1")?;
    Ok(ask.query_row([name], |row| row.get(0)).optional()?)
}

pub(crate) fn set_fact(conn: &Connection, name: &str, value: i64) -> Result<()> {
    let mut set = conn.prepare_cached("INSERT OR REPLACE INTO facts VALUES (?1, ?2)")?;
    set.execute((name, value))?;
    Ok(())
}
