//! Where jobs are kept: a file of its own next to the tree, and a folder for each
//! job with what goes in and what it printed.
//!
//! It is not part of a backup. A job that was waiting when one was made must not
//! run again because somebody put the backup back.

use crate::{hold, wrong};
use nbk_core::{NodeId, Result, Time};
use nbk_link::words::jobs::{Ended, Spec};
use nbk_tree::Asker;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Where a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// For a computer, or for its next try.
    Waiting,
    Running,
    Done,
    Failed,
    Stopped,
}

const STATES: [(State, &str); 5] = [
    (State::Waiting, "waiting"),
    (State::Running, "running"),
    (State::Done, "done"),
    (State::Failed, "failed"),
    (State::Stopped, "stopped"),
];

impl State {
    pub fn name(self) -> &'static str {
        let found = STATES.iter().find(|(state, _)| *state == self);
        found.map_or("", |(_, name)| name)
    }

    pub fn is_over(self) -> bool {
        !matches!(self, Self::Waiting | Self::Running)
    }
}

/// What somebody asked for. It never changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Wanted {
    pub who: Asker,
    pub title: String,
    /// Without what is secret.
    pub spec: Spec,
    pub tags: Vec<String>,
    /// Only this one.
    pub computer: Option<NodeId>,
    pub tries: u32,
    /// The first pause before trying again, in milliseconds. Each is twice as long
    /// as the one before.
    pub wait: Time,
    /// Its files: where each goes, and how large it is. They are in the folder of
    /// the job under their numbers.
    pub files: Vec<(String, u64)>,
    /// The folder for what it leaves.
    pub into: Option<NodeId>,
    /// Whether a person started it, and not a driver by itself.
    pub by_hand: bool,
    /// The runner that hears how it went, and what its driver calls the job.
    pub over: Option<String>,
    /// Secrets of the node it uses: what the job calls each, and its name there.
    #[serde(default)]
    pub borrowed: std::collections::BTreeMap<String, String>,
    /// What its secrets are called, whichever sort they are.
    #[serde(default)]
    pub secrets: Vec<String>,
    /// Its way back to the node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door: Option<nbk_driver::JobDoor>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Job {
    pub id: String,
    pub number: i64,
    /// The node it belongs to. Who can open that sees the job.
    pub node: NodeId,
    pub state: State,
    pub wanted: Wanted,
    pub asked: Time,
    /// When it may be tried next.
    pub due: Time,
    pub ended: Option<Time>,
    /// Why it waits, or what went wrong. For whoever sees the job, so it names
    /// nothing they may not know.
    pub why: Option<String>,
    /// What it left, as refs.
    pub left: Vec<String>,
}

/// One time that a computer tried.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Turn {
    pub turn: u32,
    pub computer: NodeId,
    pub began: Time,
    pub ended: Option<Time>,
    pub how: How,
}

/// How a try went.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct How {
    #[serde(flatten)]
    pub ended: Ended,
    /// Nothing was heard of the computer any more.
    pub lost: bool,
    /// The computer did not want it, so this was no try.
    pub refused: bool,
}

pub(crate) struct Store {
    pub(crate) conn: Mutex<Connection>,
    pub(crate) folder: PathBuf,
}

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(wrong)
}

fn read<T: DeserializeOwned>(text: String) -> Result<T> {
    serde_json::from_str(&text).map_err(wrong)
}

const COLUMNS: &str = "id, number, node, state, wanted, asked, due, ended, why, left_files";

fn job(r: &Row<'_>) -> Result<Job> {
    let text = |at: usize| r.get::<_, String>(at).map_err(wrong);
    let state = text(3)?;
    let state = STATES.iter().find(|(_, name)| *name == state);
    Ok(Job {
        id: text(0)?,
        number: r.get(1).map_err(wrong)?,
        node: text(2)?.parse().map_err(|_| wrong("an ID that is none"))?,
        state: state
            .map(|(state, _)| *state)
            .ok_or_else(|| wrong("a state nobody knows"))?,
        wanted: read(text(4)?)?,
        asked: r.get(5).map_err(wrong)?,
        due: r.get(6).map_err(wrong)?,
        ended: r.get(7).map_err(wrong)?,
        why: r.get(8).map_err(wrong)?,
        left: read(text(9)?)?,
    })
}

impl Store {
    pub fn open(folder: &Path) -> Result<Self> {
        std::fs::create_dir_all(folder).map_err(wrong)?;
        // For this program alone, as in `nbk_dial::log`. Otherwise the whole server ends
        // without a word if the disk goes away.
        let file = folder.join("jobs.db");
        let conn = match cfg!(unix) {
            true => Connection::open_with_flags_and_vfs(file, OpenFlags::default(), "unix-excl"),
            false => Connection::open(file),
        };
        let conn = conn.map_err(wrong)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS jobs (
               number     INTEGER PRIMARY KEY AUTOINCREMENT,
               id         TEXT NOT NULL UNIQUE,
               node       TEXT NOT NULL,
               state      TEXT NOT NULL,
               wanted     TEXT NOT NULL,
               secrets    BLOB,             -- encrypted, and gone once it is over
               asked      INTEGER NOT NULL,
               due        INTEGER NOT NULL,
               ended      INTEGER,
               why        TEXT,
               left_files TEXT NOT NULL,
               untold     INTEGER NOT NULL  -- 1 if its driver still has to hear of the end
             ) STRICT;
             CREATE INDEX IF NOT EXISTS jobs_by_node ON jobs (node, number);
             CREATE INDEX IF NOT EXISTS jobs_open ON jobs (due) WHERE state = 'waiting';
             CREATE INDEX IF NOT EXISTS jobs_untold ON jobs (number) WHERE untold = 1;
             CREATE TABLE IF NOT EXISTS turns (
               job      TEXT NOT NULL REFERENCES jobs (id) ON DELETE CASCADE,
               turn     INTEGER NOT NULL,
               computer TEXT NOT NULL,
               began    INTEGER NOT NULL,
               ended    INTEGER,
               how      TEXT NOT NULL,
               PRIMARY KEY (job, turn)
             ) STRICT, WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS turns_open ON turns (job) WHERE ended IS NULL;",
        )
        .map_err(wrong)?;
        conn.execute_batch(crate::kept::TABLE).map_err(wrong)?;
        Ok(Self {
            conn: Mutex::new(conn),
            folder: folder.to_owned(),
        })
    }

    /// The folder of a job.
    pub fn folder(&self, id: &str) -> PathBuf {
        self.folder.join("files").join(id)
    }

    /// A file that goes in.
    pub fn file(&self, id: &str, number: usize) -> PathBuf {
        self.folder(id).join(format!("in-{number}"))
    }

    /// What one try said about its steps.
    pub fn report(&self, id: &str, turn: u32) -> PathBuf {
        self.folder(id).join(format!("report-{turn}"))
    }

    /// What one try printed.
    pub fn printed(&self, id: &str, turn: u32) -> PathBuf {
        self.folder(id).join(format!("printed-{turn}"))
    }

    /// Adds a job. Whether it is a new one: again with the same ID, nothing
    /// happens.
    pub fn add(
        &self,
        id: &str,
        node: &NodeId,
        wanted: &Wanted,
        secrets: Option<Vec<u8>>,
        now: Time,
    ) -> Result<bool> {
        let sql =
            "INSERT INTO jobs (id, node, state, wanted, secrets, asked, due, left_files, untold)
                   VALUES (?1, ?2, 'waiting', ?3, ?4, ?5, ?5, '[]', 0) ON CONFLICT DO NOTHING";
        let added =
            hold(&self.conn).execute(sql, params![id, node.as_str(), json(wanted)?, secrets, now]);
        added.map(|rows| rows > 0).map_err(wrong)
    }

    fn some(&self, rest: &str, with: impl rusqlite::Params) -> Result<Vec<Job>> {
        let conn = hold(&self.conn);
        let sql = format!("SELECT {COLUMNS} FROM jobs {rest}");
        let mut find = conn.prepare_cached(&sql).map_err(wrong)?;
        let mut found = find.query(with).map_err(wrong)?;
        let mut out = Vec::new();
        while let Some(r) = found.next().map_err(wrong)? {
            out.push(job(r)?);
        }
        Ok(out)
    }

    pub fn job(&self, id: &str) -> Result<Option<Job>> {
        Ok(self.some("WHERE id = ?1", [id])?.pop())
    }

    /// Jobs that may be tried by now, the one that waits longest first.
    pub fn waiting(&self, now: Time, limit: usize) -> Result<Vec<Job>> {
        let rest = "WHERE state = 'waiting' AND due <= ?1 ORDER BY due, number LIMIT ?2";
        self.some(rest, params![now, limit as i64])
    }

    /// Everything that is not over, for looking whether it still may go on.
    pub fn open_ones(&self) -> Result<Vec<Job>> {
        self.some("WHERE state IN ('waiting', 'running') ORDER BY number", [])
    }

    pub fn untold(&self) -> Result<Vec<Job>> {
        self.some("WHERE untold = 1 ORDER BY number LIMIT 100", [])
    }

    pub fn told(&self, id: &str) -> Result<()> {
        let sql = "UPDATE jobs SET untold = 0 WHERE id = ?1";
        hold(&self.conn).execute(sql, [id]).map(drop).map_err(wrong)
    }

    /// Jobs, the newest first, starting before a number. All of them, or of one
    /// node.
    pub fn list(&self, node: Option<&NodeId>, before: i64, limit: usize) -> Result<Vec<Job>> {
        let limit = limit as i64;
        match node {
            Some(node) => self.some(
                "WHERE node = ?1 AND number < ?2 ORDER BY number DESC LIMIT ?3",
                params![node.as_str(), before, limit],
            ),
            None => self.some(
                "WHERE number < ?1 ORDER BY number DESC LIMIT ?2",
                params![before, limit],
            ),
        }
    }

    pub fn secrets(&self, id: &str) -> Result<Option<Vec<u8>>> {
        let sql = "SELECT secrets FROM jobs WHERE id = ?1";
        let conn = hold(&self.conn);
        let found = conn.query_row(sql, [id], |r| r.get(0)).optional();
        found.map(Option::flatten).map_err(wrong)
    }

    /// Why a job waits, if that is something else now. Whether it was.
    pub fn waits_because(&self, id: &str, why: &str) -> Result<bool> {
        let sql = "UPDATE jobs SET why = ?2 WHERE id = ?1 AND state = 'waiting' AND why IS NOT ?2";
        let done = hold(&self.conn).execute(sql, [id, why]);
        done.map(|rows| rows > 0).map_err(wrong)
    }

    /// A computer gets a job. Written down before the computer hears of it, so that
    /// nothing can run that nobody knows of. Gives which try it is, or nothing if
    /// the job does not wait any more.
    pub fn begin(&self, id: &str, computer: &NodeId, now: Time) -> Result<Option<u32>> {
        let mut conn = hold(&self.conn);
        let all = conn.transaction().map_err(wrong)?;
        let sql =
            "UPDATE jobs SET state = 'running', why = NULL WHERE id = ?1 AND state = 'waiting'";
        if all.execute(sql, [id]).map_err(wrong)? == 0 {
            return Ok(None);
        }
        let sql = "SELECT coalesce(max(turn), 0) + 1 FROM turns WHERE job = ?1";
        let turn: u32 = all.query_row(sql, [id], |r| r.get(0)).map_err(wrong)?;
        let sql =
            "INSERT INTO turns (job, turn, computer, began, how) VALUES (?1, ?2, ?3, ?4, '{}')";
        all.execute(sql, params![id, turn, computer.as_str(), now])
            .map_err(wrong)?;
        all.commit().map_err(wrong)?;
        Ok(Some(turn))
    }

    /// A try is over, and what becomes of the job.
    pub fn end(&self, id: &str, turn: u32, how: &How, now: Time, next: Next) -> Result<()> {
        let mut conn = hold(&self.conn);
        let all = conn.transaction().map_err(wrong)?;
        let sql =
            "UPDATE turns SET ended = ?3, how = ?4 WHERE job = ?1 AND turn = ?2 AND ended IS NULL";
        all.execute(sql, params![id, turn, now, json(how)?])
            .map_err(wrong)?;
        become_next(&all, id, now, next)?;
        all.commit().map_err(wrong)
    }

    /// The same for a job that nobody is trying.
    pub fn finish(&self, id: &str, now: Time, next: Next) -> Result<()> {
        let mut conn = hold(&self.conn);
        let all = conn.transaction().map_err(wrong)?;
        become_next(&all, id, now, next)?;
        all.commit().map_err(wrong)
    }

    pub fn left(&self, id: &str, left: &[String]) -> Result<()> {
        let sql = "UPDATE jobs SET left_files = ?2 WHERE id = ?1";
        let done = hold(&self.conn).execute(sql, [id, &json(&left)?]);
        done.map(drop).map_err(wrong)
    }

    pub fn turns(&self, id: &str) -> Result<Vec<Turn>> {
        let conn = hold(&self.conn);
        let sql =
            "SELECT turn, computer, began, ended, how FROM turns WHERE job = ?1 ORDER BY turn";
        let mut find = conn.prepare_cached(sql).map_err(wrong)?;
        let mut found = find.query([id]).map_err(wrong)?;
        let mut out = Vec::new();
        while let Some(r) = found.next().map_err(wrong)? {
            let computer: String = r.get(1).map_err(wrong)?;
            out.push(Turn {
                turn: r.get(0).map_err(wrong)?,
                computer: computer.parse().map_err(|_| wrong("an ID that is none"))?,
                began: r.get(2).map_err(wrong)?,
                ended: r.get(3).map_err(wrong)?,
                how: read(r.get(4).map_err(wrong)?)?,
            });
        }
        Ok(out)
    }

    /// Forgets a job and everything it printed.
    pub fn forget(&self, id: &str) -> Result<()> {
        let done = hold(&self.conn).execute("DELETE FROM jobs WHERE id = ?1", [id]);
        done.map_err(wrong)?;
        match std::fs::remove_dir_all(self.folder(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(wrong(e)),
            _ => Ok(()),
        }
    }

    /// Jobs that are over since before a time, and those of a node past the newest
    /// so many.
    pub fn old_ones(&self, before: Time, most: usize) -> Result<Vec<String>> {
        let conn = hold(&self.conn);
        let sql = "SELECT id FROM (
                     SELECT id, ended, row_number() OVER (PARTITION BY node ORDER BY number DESC) AS place
                     FROM jobs WHERE ended IS NOT NULL AND untold = 0)
                   WHERE ended < ?1 OR place > ?2";
        let mut find = conn.prepare_cached(sql).map_err(wrong)?;
        let found = find.query_map(params![before, most as i64], |r| r.get(0));
        found
            .map_err(wrong)?
            .collect::<rusqlite::Result<_>>()
            .map_err(wrong)
    }

    /// Every node with jobs.
    pub fn nodes(&self) -> Result<Vec<NodeId>> {
        let conn = hold(&self.conn);
        let mut find = conn
            .prepare_cached("SELECT DISTINCT node FROM jobs")
            .map_err(wrong)?;
        let found = find
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(wrong)?;
        let found = found.collect::<rusqlite::Result<Vec<_>>>().map_err(wrong)?;
        Ok(found.into_iter().filter_map(|id| id.parse().ok()).collect())
    }
}

/// What becomes of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Next {
    /// It waits for another try, from some time on.
    Again { due: Time, why: Option<String> },
    /// It is over.
    Over { state: State, why: Option<String> },
}

fn become_next(conn: &Connection, id: &str, now: Time, next: Next) -> Result<()> {
    let done = match next {
        Next::Again { due, why } => conn.execute(
            "UPDATE jobs SET state = 'waiting', due = ?2, why = ?3
             WHERE id = ?1 AND ended IS NULL",
            params![id, due, why],
        ),
        // The secrets go with it. Nobody can use them again.
        Next::Over { state, why } => conn.execute(
            "UPDATE jobs SET state = ?2, ended = ?3, why = ?4, secrets = NULL,
               untold = json_extract(wanted, '$.over') IS NOT NULL
             WHERE id = ?1 AND ended IS NULL",
            params![id, state.name(), now, why],
        ),
    };
    done.map(drop).map_err(wrong)
}
