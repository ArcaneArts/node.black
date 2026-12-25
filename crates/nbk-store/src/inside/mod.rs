//! A node's own file: the records inside it, their history, and notes for the
//! central database about what changed.

mod files;
mod history;
mod layout;
mod read;
mod save;

pub(crate) use files::{Alone, Files};

use crate::central::{Floor, read_json, write_json};
use crate::db::{Db, IfMissing};
use crate::note::Note;
use crate::types::{Rev, Save, Saved, Seen, Was};
use crate::{Result, hold};
use nbk_driver::Moved;
use nbk_driver::{Query, Record, Tally, Value};
use rusqlite::params;
use std::path::Path;
use std::sync::Mutex;

/// One connection to write and one to read, because thousands of these files
/// have to share the few that a program may have open.
const READERS: usize = 1;

pub(crate) struct NodeFile {
    pub node: String,
    db: Db,
    /// The last note the central database has heard. Whoever passes notes on
    /// holds this, so it is one at a time and in order.
    pub heard: Mutex<i64>,
}

impl NodeFile {
    pub fn open(path: &Path, node: &str) -> Result<Self> {
        Ok(Self {
            node: node.to_owned(),
            db: Db::open(path, layout::LAYOUT, IfMissing::Fail, READERS)?,
            heard: Mutex::default(),
        })
    }

    /// Saves a change and the note about it, in one write.
    /// Also returns whether there is a new revision.
    pub fn save(&self, save: Save, floor: Floor) -> Result<(Saved, bool)> {
        let heard = *hold(&self.heard);
        let (saved, note) = self.db.write(move |conn| {
            // Notes that were heard have no use any more. This goes along with
            // a write that happens anyway.
            let sql = "DELETE FROM outbox WHERE number <= ?1";
            conn.prepare_cached(sql)?.execute([heard])?;
            save::save(conn, save, floor)
        })?;
        let changed = note.as_ref().is_some_and(|n| n.before != n.after);
        if broken!("saves records and their note separately")
            && let Some(note) = note
        {
            passed!("a change is saved without its note");
            self.db.write(move |conn| leave_note(conn, &note))?;
        }
        Ok((saved, changed))
    }

    /// The answer a request got when it was first saved, if it was.
    pub fn answered(&self, request: &str) -> Result<Option<Saved>> {
        self.db
            .read(|conn| save::answered(conn, &self.node, request))
    }

    /// Whether nothing was ever saved in here.
    pub fn is_empty(&self) -> Result<bool> {
        self.db.read(|conn| {
            let sql = "SELECT noted = 0 FROM about";
            Ok(conn.query_row(sql, [], |r| r.get(0))?)
        })
    }

    /// Notes with a higher number than this, oldest first.
    pub fn notes(&self, heard: i64) -> Result<Vec<Note>> {
        self.db.read(|conn| {
            let sql = "SELECT number, note FROM outbox WHERE number > ?1 ORDER BY number";
            let mut find = conn.prepare_cached(sql)?;
            let mut found = find.query([heard])?;
            let mut notes = Vec::new();
            while let Some(r) = found.next()? {
                let mut note: Note = read_json(&r.get::<_, String>(1)?)?;
                note.number = r.get(0)?;
                notes.push(note);
            }
            Ok(notes)
        })
    }

    pub fn record(&self, kind: &str, id: &str) -> Result<Seen<Option<Record>>> {
        self.db.read(|conn| read::record(conn, kind, id))
    }

    pub fn records(&self, query: &Query) -> Result<Seen<Vec<Record>>> {
        self.db.read(|conn| read::records(conn, query))
    }

    pub fn tally(
        &self,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Seen<Vec<Tally>>> {
        self.db.read(|conn| read::tally(conn, query, by, sums))
    }

    /// How SQLite goes about answering a query.
    #[cfg(test)]
    pub fn plan(&self, query: &Query) -> Result<String> {
        self.db.read(|conn| {
            let (sql, values) = read::question(query);
            let mut explain = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
            let steps = explain.query_map(rusqlite::params_from_iter(values), |r| r.get(3))?;
            Ok(steps.collect::<rusqlite::Result<Vec<String>>>()?.join("; "))
        })
    }

    pub fn changed(&self, kind: &str, after: Rev, limit: usize) -> Result<Seen<Vec<Moved>>> {
        self.db
            .read(|conn| history::changed(conn, kind, after, limit))
    }

    pub fn changed_in(&self, rev: Rev) -> Result<Vec<(String, String, Was)>> {
        self.db.read(|conn| history::changed_in(conn, rev))
    }

    pub fn history(&self, kind: &str, id: &str) -> Result<Vec<Was>> {
        self.db.read(|conn| history::history(conn, kind, id))
    }

    pub fn memo(&self, runner: &str) -> Result<Value> {
        self.db.read(|conn| read::memo(conn, runner))
    }
}

/// Puts a note in the outbox.
fn leave_note(conn: &rusqlite::Connection, note: &Note) -> Result<()> {
    let sql = "INSERT INTO outbox VALUES (?1, ?2)";
    let mut add = conn.prepare_cached(sql)?;
    add.execute(params![note.number, write_json(note)?])?;
    Ok(())
}

fn revision(conn: &rusqlite::Connection) -> Result<Rev> {
    let mut find = conn.prepare_cached("SELECT rev FROM about")?;
    Ok(find.query_row([], |r| r.get(0))?)
}
