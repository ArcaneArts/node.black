//! A node's own file: the records inside it, their history, and notes for the
//! central database about what changed.

mod choice;
mod files;
mod history;
mod layout;
mod meet;
mod read;
mod save;

pub(crate) use files::{Alone, Files, Lease};

use crate::central::{Heard, read_json, write_json};
use crate::db::{Db, IfMissing};
use crate::disk::Flush;
use crate::note::Note;
use crate::types::{Rev, Save, Saved, Seen, Was};
use crate::{Hash, Result, hold};
use nbk_driver::Moved;
use nbk_driver::{Query, Record, Tally, Value};
use rusqlite::params;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// One connection to write and one to read, because thousands of these files
/// have to share the few that a program may have open.
const READERS: usize = 1;

pub(crate) struct NodeFile {
    pub node: String,
    db: Db,
    /// The last note the central database has heard, once the two were compared.
    /// Whoever passes notes on holds this, so it is one at a time and in order.
    pub heard: Mutex<Option<i64>>,
    /// How many are looking at the whole store. Meanwhile no note is thrown away.
    looks: Arc<AtomicUsize>,
}

impl NodeFile {
    pub fn open(
        path: &Path,
        node: &str,
        missing: IfMissing,
        flush: Flush,
        looks: Arc<AtomicUsize>,
    ) -> Result<Self> {
        Ok(Self {
            node: node.to_owned(),
            db: Db::open(path, layout::LAYOUT, missing, READERS, flush)?,
            heard: Mutex::default(),
            looks,
        })
    }

    /// Saves a change and the note about it, in one write.
    /// Also returns whether there is a new revision.
    pub fn save(&self, save: Save) -> Result<(Saved, bool)> {
        let mut heard = hold(&self.heard).unwrap_or(0);
        if self.looks.load(Ordering::SeqCst) > 0 {
            heard = 0;
        }
        let (saved, note) = self.db.write(move |conn| {
            // Notes that were heard have no use any more. This goes along with
            // a write that happens anyway.
            let sql = "DELETE FROM outbox WHERE number <= ?1";
            conn.prepare_cached(sql)?.execute([heard])?;
            save::save(conn, save)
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

    /// Every blob this node mentions, or did once.
    pub fn blobs(&self) -> Result<Vec<Hash>> {
        self.db.read(meet::blobs)
    }

    /// The number of the last note this file ever had. 0 if nothing was ever
    /// saved in here, and 1 if there is only what it was made with.
    pub fn noted(&self) -> Result<i64> {
        self.db.read(|conn| Ok(about(conn)?.1))
    }

    /// Compares this file with what the central database has heard from it, and
    /// settles it if one of them is an older copy that was put back. Returns
    /// what the central database does not know and what no waiting note says any
    /// more, as one note.
    pub fn meet(&self, heard: Heard) -> Result<Option<Note>> {
        let (rev, mut noted) = self.db.read(about)?;
        let older = rev < heard.inside || noted < heard.told;
        // As many notes and yet more revisions: this file is from another day.
        let other = rev > heard.inside && noted <= heard.told;
        if older || other {
            self.db.write(move |conn| meet::count_on(conn, heard))?;
            passed!("an older node file counts on");
            noted = self.noted()?;
        }
        if noted <= heard.told {
            return Ok(None);
        }
        self.db.read(|conn| meet::untold(conn, heard))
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
            let (sql, values) = read::question(conn, query)?;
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
    Ok(about(conn)?.0)
}

/// The revision of what is in here, and the number of the last note.
fn about(conn: &rusqlite::Connection) -> Result<(Rev, i64)> {
    let mut find = conn.prepare_cached("SELECT rev, noted FROM about")?;
    Ok(find.query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?)
}
