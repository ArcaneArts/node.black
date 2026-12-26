//! Saving what a driver returned for a node with a file of its own: records, a
//! memo, history, totals and the note about it, in one write.

use super::{about, history, leave_note, read};
use crate::central::{
    blobs_are_known, held, named, nobody_is_forgotten, ran, read_json, write_json,
};
use crate::note::{Note, Points, Wakes};
use crate::types::{Base, By, Did, Line, Rev, Save, Saved, Usage};
use crate::{Error, Hash, Held, Result};
use nbk_core::Ref;
use nbk_driver::{Change, Fields, Holds, Kind, RecordDef, SyncWay, Undo, Value};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet};

/// What the records themselves are counted under, next to the labels that
/// drivers give to blobs.
pub(crate) const RECORDS: &str = "records";

/// Saves it all. Returns the note as well, which is already in the outbox.
pub(super) fn save(conn: &Connection, save: Save) -> Result<(Saved, Option<Note>)> {
    if let Some(before) = first_answer(conn, &save.node, &save.by)? {
        return Ok((before, None));
    }
    let (current, noted) = about(conn)?;

    let mut saving = Saving {
        conn,
        node: &save.node,
        kind: &save.kind,
        base: save.base,
        current,
        held: &save.blobs,
        touched: BTreeMap::new(),
        usage: read::usage(conn)?,
        new_blobs: Vec::new(),
        points: Vec::new(),
    };
    if matches!(save.base, Base::Whole(base) if base != current) {
        return Err(saving.stale(format!("node {}", save.node)));
    }
    nobody_is_forgotten(&save.outcome)?;
    let ran = ran(&save);
    let outcome = save.outcome;
    let (asked, jobs) = (outcome.wakes, outcome.jobs);
    let way = save.by.way.clone();
    let wakes = Wakes { ran, asked, way };
    for change in outcome.changes {
        saving.apply(change)?;
    }
    let changed = saving.write(&save.by)?;
    blobs_are_known(&save.tell, &save.blobs, |hash| {
        Ok(saving.known(hash)?.is_some())
    })?;
    let after = current + Rev::from(changed);

    let mut memo = None;
    if let Some(runner) = save.runner {
        if save.kind.sync == SyncWay::File {
            memo = Some((runner, outcome.memo));
        } else {
            let sql = "INSERT INTO memos VALUES (?1, ?2)
                       ON CONFLICT DO UPDATE SET memo = excluded.memo";
            let memo = write_json(&outcome.memo)?;
            conn.prepare_cached(sql)?.execute([runner, memo])?;
        }
    }
    let lines = outcome.activity.into_iter();
    let lines = lines.map(|said| Line::from_driver(&save.kind, said));
    let lines = lines.collect::<Result<Vec<_>>>()?;

    // A runner that only updates its memo, perhaps every minute, leaves no
    // revision, no history and no note. The first save always leaves one, so the
    // central database knows there is a file.
    let worth_a_note = changed
        || !(lines.is_empty() && save.tell.is_empty() && wakes.is_empty() && jobs.is_empty())
        || memo.is_some()
        || noted == 0;
    let note = worth_a_note.then(|| Note {
        number: noted + 1,
        by: save.by.clone(),
        request: save.by.request.clone(),
        only_for: save.only_for,
        undo: (save.undo != Undo::Automatic).then_some(save.undo),
        needs: save.needs,
        before: current,
        after,
        usage: saving.usage,
        blobs: saving.new_blobs,
        points: saving.points,
        memo,
        lines,
        tell: save.tell,
        wakes,
        jobs,
    });
    if let Some(note) = &note {
        let sql = "UPDATE about SET rev = ?1, noted = ?2";
        conn.prepare_cached(sql)?.execute([after, note.number])?;
        if !broken!("saves records and their note separately") {
            leave_note(conn, note)?;
        }
    }
    if let Some(request) = &save.by.request {
        let sql = "INSERT INTO requests VALUES (?1, ?2, ?3)";
        let reply = write_json(&outcome.reply)?;
        conn.prepare_cached(sql)?
            .execute(params![request, after, reply])?;
    }
    let saved = Saved {
        node: save.node,
        rev: after,
        change: None, // The central database gives the number.
        reply: outcome.reply,
        repeated: false,
        shown: false,
    };
    Ok((saved, note))
}

fn first_answer(conn: &Connection, node: &str, by: &By) -> Result<Option<Saved>> {
    match &by.request {
        Some(request) => answered(conn, node, request),
        None => Ok(None),
    }
}

/// The answer a request got when it was first saved, if it was.
pub(super) fn answered(conn: &Connection, node: &str, request: &str) -> Result<Option<Saved>> {
    let mut find = conn.prepare_cached("SELECT rev, reply FROM requests WHERE id = ?1")?;
    let found = find.query_row([request], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)));
    let Some((rev, reply)) = found.optional()? else {
        return Ok(None);
    };
    Ok(Some(Saved {
        node: node.to_owned(),
        rev,
        change: None,
        reply: read_json(&reply)?,
        repeated: true,
        shown: false,
    }))
}

/// One save on its way. Changes are first worked out in memory, so a record
/// that is changed twice is written once and has one entry in history.
struct Saving<'a> {
    conn: &'a Connection,
    node: &'a str,
    kind: &'a Kind,
    base: Base,
    current: Rev,
    held: &'a [Held],
    touched: BTreeMap<(String, String), Touched>,
    usage: BTreeMap<String, Usage>,
    new_blobs: Vec<Hash>,
    points: Vec<Points>,
}

struct Touched {
    before: Option<Fields>,
    /// The size of `before` as it is stored.
    bytes: u64,
    after: Option<Fields>,
}

impl Saving<'_> {
    fn stale(&self, what: String) -> Error {
        let current = self.current;
        Error::Stale { what, current }
    }

    fn apply(&mut self, change: Change) -> Result<()> {
        match change {
            Change::Put(mut record) => {
                record.fields.retain(|_, value| !value.is_null());
                self.touch(&record.kind, &record.id)?.after = Some(record.fields);
            }
            Change::Patch(record) => {
                let after = &mut self.touch(&record.kind, &record.id)?.after;
                let missing = || Error::not_found(format!("{} {}", record.kind, record.id));
                let after = after.as_mut().ok_or_else(missing)?;
                after.extend(record.fields);
                after.retain(|_, value| !value.is_null());
            }
            Change::Remove { kind, id } => {
                let gone = self.touch(&kind, &id)?.after.take();
                gone.ok_or_else(|| Error::not_found(format!("{kind} {id}")))?;
            }
            Change::Contents(_) => {
                let why = "contents and records cannot be changed in one go";
                return Err(Error::refused(why));
            }
        }
        Ok(())
    }

    /// The record as this save has it so far.
    fn touch(&mut self, kind: &str, id: &str) -> Result<&mut Touched> {
        let key = (kind.to_owned(), id.to_owned());
        if !self.touched.contains_key(&key) {
            if id.is_empty() {
                return Err(Error::refused(format!("a {kind} needs an ID")));
            }
            if let Base::Touched(base) = self.base {
                // Removed records have history too, so this finds those.
                let sql = "SELECT max(rev) FROM changes WHERE kind = ?1 AND id = ?2";
                let mut find = self.conn.prepare_cached(sql)?;
                let last: Option<Rev> = find.query_row([kind, id], |r| r.get(0))?;
                if last.is_some_and(|last| last > base) {
                    return Err(self.stale(format!("{kind} {id}")));
                }
            }
            let found = read::fields(self.conn, kind, id)?;
            let (before, bytes) = found.map_or((None, 0), |(f, bytes)| (Some(f), bytes));
            let after = before.clone();
            let touched = Touched {
                before,
                bytes,
                after,
            };
            self.touched.insert(key.clone(), touched);
        }
        let touched = self.touched.get_mut(&key);
        touched.ok_or(Error::Interrupted) // It was put there just above.
    }

    /// Writes every record that is different now. Returns whether there was one.
    fn write(&mut self, by: &By) -> Result<bool> {
        let rev = self.current + 1;
        let mut touched = std::mem::take(&mut self.touched);
        touched.retain(|_, t| t.before != t.after);
        if touched.is_empty() {
            return Ok(false);
        }
        self.index(touched.keys().map(|(kind, _)| kind.as_str()).collect())?;
        for ((kind, id), record) in touched {
            self.write_record(&kind, &id, rev, record)?;
        }
        let sql = "INSERT INTO saves VALUES (?1, ?2, ?3, ?4, ?5)";
        self.conn
            .prepare_cached(sql)?
            .execute(params![rev, by.at, by.user, by.through, by.really])?;

        self.usage.retain(|_, usage| *usage != Usage::default());
        self.conn.execute("DELETE FROM usage", [])?;
        let mut add = self
            .conn
            .prepare_cached("INSERT INTO usage VALUES (?1, ?2, ?3)")?;
        for (label, usage) in &self.usage {
            add.execute(params![label, usage.now as i64, usage.old as i64])?;
        }
        Ok(true)
    }

    /// Makes sure indexed fields have their index. SQLite keeps it in step from
    /// then on. Without one, a query gives the same answer and takes longer.
    fn index(&self, kinds: BTreeSet<&str>) -> Result<()> {
        for def in self
            .kind
            .records
            .iter()
            .filter(|r| kinds.contains(r.id.as_str()))
        {
            for field in def.fields.iter().filter(|f| f.indexed) {
                self.conn.execute_batch(&read::index(&field.id))?;
            }
        }
        Ok(())
    }

    fn write_record(&mut self, kind: &str, id: &str, rev: Rev, record: Touched) -> Result<()> {
        let mut new_bytes = 0;
        if let Some(after) = &record.after {
            let text = write_json(after)?;
            new_bytes = text.len() as u64;
            let sql = "INSERT INTO records VALUES (?1, ?2, ?3)
                       ON CONFLICT DO UPDATE SET fields = excluded.fields";
            self.conn.prepare_cached(sql)?.execute([kind, id, &text])?;
        } else {
            let sql = "DELETE FROM records WHERE kind = ?1 AND id = ?2";
            self.conn.prepare_cached(sql)?.execute([kind, id])?;
        }

        self.use_blobs(kind, id, record.after.as_ref())?;
        self.point(kind, id, record.before.as_ref(), record.after.as_ref());
        let (did, replaced) = difference(record.before, record.after.as_ref());
        let replaced = write_json(&replaced)?;
        let usage = self.usage.entry(RECORDS.to_owned()).or_default();
        usage.now = usage.now + new_bytes - record.bytes;
        if did != Did::Added {
            usage.old += replaced.len() as u64;
        }
        let sql = "INSERT INTO changes VALUES (?1, ?2, ?3, ?4, ?5)";
        self.conn.prepare_cached(sql)?.execute(params![
            kind,
            id,
            rev,
            history::did_name(did),
            replaced
        ])?;
        Ok(())
    }

    /// Notes where a record points, if that is not where it did, or if it is gone.
    fn point(&mut self, kind: &str, id: &str, before: Option<&Fields>, after: Option<&Fields>) {
        let def = self.kind.record(kind);
        let to = |fields| def.map_or_else(Vec::new, |def| pointers(def, fields));
        let (was, to) = (before.map_or_else(Vec::new, to), after.map(to));
        if to.as_ref() == Some(&was) {
            return;
        }
        if let Ok(node) = self.node.parse() {
            let source = Ref::record(node, kind, id).to_string();
            self.points.push(Points { source, to });
        }
    }

    /// Counts the blobs a record mentions now, and stops counting the ones it
    /// does not mention any more. What it mentioned before is looked up and not
    /// worked out again, because the driver may since have changed which of its
    /// fields hold blobs.
    fn use_blobs(&mut self, kind: &str, id: &str, after: Option<&Fields>) -> Result<()> {
        let def = self.kind.record(kind);
        let mut new = BTreeSet::new();
        if let Some(fields) = after {
            let def = def.ok_or_else(|| {
                let why = format!("{} has no records called {kind}", self.kind.id);
                Error::refused(why)
            })?;
            for blob in def.blobs(fields) {
                new.insert(named(blob)?);
            }
        }
        let sql = "SELECT blob FROM uses WHERE kind = ?1 AND id = ?2";
        let mut find = self.conn.prepare_cached(sql)?;
        let old = find.query_map([kind, id], |r| r.get(0))?;
        let old = old.collect::<rusqlite::Result<BTreeSet<Hash>>>()?;

        for hash in old.difference(&new) {
            let sql = "DELETE FROM uses WHERE kind = ?1 AND id = ?2 AND blob = ?3";
            self.conn
                .prepare_cached(sql)?
                .execute(params![kind, id, hash])?;
            let (label, bytes) = self.known(*hash)?.ok_or(Error::Interrupted)?;
            let used = self.used(*hash)?;
            let usage = self.usage.entry(label).or_default();
            usage.now -= bytes;
            if !used {
                usage.old += bytes;
            }
        }
        for hash in new.difference(&old) {
            let known = self.known(*hash)?;
            // It was in history and nowhere else, and now it is back.
            let returned = known.is_some() && !self.used(*hash)?;
            let (label, bytes) = match known {
                Some(known) => known,
                None => self.first_mention(*hash)?,
            };
            let sql = "INSERT INTO uses VALUES (?1, ?2, ?3)";
            self.conn
                .prepare_cached(sql)?
                .execute(params![kind, id, hash])?;
            let usage = self.usage.entry(label).or_default();
            usage.now += bytes;
            if returned {
                usage.old -= bytes;
            }
        }
        Ok(())
    }

    /// The label and size of a blob this node has mentioned before.
    fn known(&self, hash: Hash) -> Result<Option<(String, u64)>> {
        let sql = "SELECT label, bytes FROM blobs WHERE blob = ?1";
        let mut find = self.conn.prepare_cached(sql)?;
        let found = find.query_row([hash], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)));
        Ok(found.optional()?)
    }

    /// Whether any record mentions this blob now.
    fn used(&self, hash: Hash) -> Result<bool> {
        let mut find = self
            .conn
            .prepare_cached("SELECT 1 FROM uses WHERE blob = ?1")?;
        Ok(find.exists([hash])?)
    }

    /// Adds a blob to the ones this node knows. It has to be one that was
    /// stored for this change, and not just a name somebody made up.
    fn first_mention(&mut self, hash: Hash) -> Result<(String, u64)> {
        let held = held(self.held, hash)?;
        let (label, bytes) = (held.label().to_owned(), held.blob().bytes);
        let sql = "INSERT INTO blobs VALUES (?1, ?2, ?3)";
        self.conn
            .prepare_cached(sql)?
            .execute(params![hash, label, bytes as i64])?;
        self.new_blobs.push(hash);
        Ok((label, bytes))
    }
}

/// What the fields of a record that hold a node point at.
fn pointers(def: &RecordDef, fields: &Fields) -> Vec<String> {
    fn walk(holds: &Holds, value: &Value, out: &mut Vec<String>) {
        match holds {
            Holds::Node => out.extend(value.as_str().map(str::to_owned)),
            Holds::Many(one) => value
                .as_array()
                .into_iter()
                .flatten()
                .for_each(|value| walk(one, value, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for field in &def.fields {
        if let Some(value) = fields.get(&field.id) {
            walk(&field.holds, value, &mut out);
        }
    }
    out
}

/// What happened to a record, and the values that were replaced.
fn difference(before: Option<Fields>, after: Option<&Fields>) -> (Did, Fields) {
    match (before, after) {
        (None, _) => (Did::Added, Fields::new()),
        (Some(before), None) => (Did::Removed, before),
        (Some(mut before), Some(after)) => {
            let mut replaced = Fields::new();
            for (field, value) in after {
                let old = before.remove(field);
                if old.as_ref() != Some(value) {
                    replaced.insert(field.clone(), old.unwrap_or(Value::Null));
                }
            }
            // What is left was there before and is not any more.
            replaced.extend(before);
            (Did::Changed, replaced)
        }
    }
}
