//! Who used which program for what. Only whoever has Write on its node reads it.
//!
//! It is a file of its own, next to the tree. A use is written down before it
//! begins, so one that ended because the server did is there as well.

use nbk_core::{Error, NodeId, Result, Time};
use nbk_tree::Asker;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use std::path::Path;
use std::sync::Mutex;

use crate::hold;

/// How long a line is kept.
const KEPT: Time = 365 * 24 * 3600 * 1000;

/// Something that somebody did with a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// Its ID.
    pub id: String,
    /// The node of the program.
    pub node: NodeId,
    /// What for.
    pub what: String,
    /// Who.
    pub who: Asker,
    /// When it began.
    pub at: Time,
    /// When it was over.
    pub ended: Option<Time>,
    /// Why, if it did not just end.
    pub how: Option<String>,
    /// What it was about, such as the job, as a ref.
    pub about: Option<String>,
}

pub(crate) struct Log(Mutex<Connection>);

fn wrong(e: impl std::fmt::Display) -> Error {
    Error::broken(format!("the log of who used what: {e}"))
}

impl Log {
    pub fn open(file: &Path, now: Time) -> Result<Self> {
        // For this program alone. The index of the log is then in ordinary memory and
        // not in a mapped file, which would end the whole server if the disk went
        // away.
        let conn = match cfg!(unix) {
            true => Connection::open_with_flags_and_vfs(file, OpenFlags::default(), "unix-excl"),
            false => Connection::open(file),
        };
        let conn = conn.map_err(wrong)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS uses (
               number INTEGER PRIMARY KEY AUTOINCREMENT,
               id     TEXT NOT NULL UNIQUE,
               node   TEXT NOT NULL,
               what   TEXT NOT NULL,
               who    TEXT NOT NULL,
               at     INTEGER NOT NULL,
               ended  INTEGER,
               how    TEXT,
               about  TEXT
             ) STRICT;
             CREATE INDEX IF NOT EXISTS uses_by_node ON uses (node, number);
             CREATE INDEX IF NOT EXISTS uses_open ON uses (id) WHERE ended IS NULL;",
        )
        .map_err(wrong)?;
        // Whatever went on when the server ended went no further.
        let how = "the server was started again";
        let sql = "UPDATE uses SET ended = ?1, how = ?2 WHERE ended IS NULL AND what <> 'jobs'";
        conn.execute(sql, params![now, how]).map_err(wrong)?;
        let sql = "DELETE FROM uses WHERE at < ?1 AND ended IS NOT NULL";
        conn.execute(sql, [now - KEPT]).map_err(wrong)?;
        Ok(Self(Mutex::new(conn)))
    }

    /// Writes down that something begins. Again with the same ID, it goes on.
    pub fn begin(&self, it: &Use) -> Result<()> {
        let who = serde_json::to_string(&it.who).map_err(wrong)?;
        let sql =
            "INSERT INTO uses (id, node, what, who, at, about) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                   ON CONFLICT (id) DO UPDATE SET ended = NULL, how = NULL";
        let node = it.node.as_str();
        let done = hold(&self.0).execute(sql, params![it.id, node, it.what, who, it.at, it.about]);
        done.map(drop).map_err(wrong)
    }

    /// Writes down that it is over. The first time counts.
    pub fn end(&self, id: &str, at: Time, how: Option<&str>) -> Result<()> {
        let sql = "UPDATE uses SET ended = ?2, how = ?3 WHERE id = ?1 AND ended IS NULL";
        let done = hold(&self.0).execute(sql, params![id, at, how]);
        done.map(drop).map_err(wrong)
    }

    /// What happened at a node, newest first, starting before the one with an ID.
    pub fn of(&self, node: &NodeId, before: Option<&str>, limit: usize) -> Result<Vec<Use>> {
        let conn = hold(&self.0);
        let before = match before {
            None => i64::MAX,
            Some(id) => {
                let sql = "SELECT number FROM uses WHERE id = ?1 AND node = ?2";
                let found = conn.query_row(sql, [id, node.as_str()], |r| r.get(0));
                let found = found.optional().map_err(wrong)?;
                found.ok_or_else(|| Error::bad_input("after", "is not from here"))?
            }
        };
        let sql = "SELECT id, node, what, who, at, ended, how, about FROM uses
                   WHERE node = ?1 AND number < ?2 ORDER BY number DESC LIMIT ?3";
        let mut find = conn.prepare_cached(sql).map_err(wrong)?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut found = find
            .query(params![node.as_str(), before, limit])
            .map_err(wrong)?;
        let mut out = Vec::new();
        while let Some(r) = found.next().map_err(wrong)? {
            out.push(read(r)?);
        }
        Ok(out)
    }

    /// Forgets what happened at a node that is gone.
    pub fn forget(&self, node: &NodeId) -> Result<()> {
        let done = hold(&self.0).execute("DELETE FROM uses WHERE node = ?1", [node.as_str()]);
        done.map(drop).map_err(wrong)
    }

    /// Every node there is something about.
    pub fn nodes(&self) -> Result<Vec<NodeId>> {
        let conn = hold(&self.0);
        let mut find = conn
            .prepare_cached("SELECT DISTINCT node FROM uses")
            .map_err(wrong)?;
        let found = find.query_map([], |r| r.get::<_, String>(0));
        let found = found.map_err(wrong)?.collect::<rusqlite::Result<Vec<_>>>();
        let ids = found.map_err(wrong)?.into_iter();
        Ok(ids.filter_map(|id| id.parse().ok()).collect())
    }
}

fn read(r: &Row<'_>) -> Result<Use> {
    let text = |at: usize| r.get::<_, String>(at).map_err(wrong);
    Ok(Use {
        id: text(0)?,
        node: text(1)?.parse().map_err(|_| wrong("an ID that is none"))?,
        what: text(2)?,
        who: serde_json::from_str(&text(3)?).map_err(wrong)?,
        at: r.get(4).map_err(wrong)?,
        ended: r.get(5).map_err(wrong)?,
        how: r.get(6).map_err(wrong)?,
        about: r.get(7).map_err(wrong)?,
    })
}
