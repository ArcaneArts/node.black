//! Saving what a driver returned for a node without a file of its own: its
//! contents, a memo and what it said, in one write.

use super::common::{
    Counted, Happened, answer, changed_by, first_answer, list, row, say, set_usage, usage_here,
    write_json,
};
use super::read::node_mentions;
use super::tell::{blobs_are_known, nobody_is_forgotten, tell, wake};
use super::total::keep_up;
use crate::note::Wakes;
use crate::types::{Base, By, Line, Rev, Save, Saved, Usage};
use crate::{Error, Hash, Held, Result};
use nbk_driver::{Blob, Change, Kind, Level, Outcome, Undo, Value, json};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

pub(crate) fn save(conn: &Connection, save: Save) -> Result<Saved> {
    if let Some(before) = first_answer(conn, &save.by)? {
        return Ok(before);
    }
    let found = row(conn, &save.node)?;
    if found.kind != save.kind.id {
        let (node, is, not) = (&save.node, &found.kind, &save.kind.id);
        return Err(Error::refused(format!(
            "node {node} is a {is}, not a {not}"
        )));
    }
    let stale = match save.base {
        Base::Whole(base) => base != found.rev,
        // The only thing this can touch is the contents.
        Base::Touched(base) => found.contents.is_some_and(|set| set > base),
    };
    if stale {
        let (what, current) = (format!("node {}", save.node), found.rev);
        return Err(Error::Stale { what, current });
    }
    blobs_are_known(&save.tell, &save.blobs, |hash| {
        node_mentions(conn, &save.node, hash)
    })?;
    if let Some(ran) = ran(&save) {
        // First, so the runner can ask for itself again.
        let ran = Wakes {
            ran: Some(ran),
            ..Wakes::default()
        };
        wake(conn, &save.node, &save.by, &ran)?;
    }
    let reply = save.outcome.reply.clone();
    let change = outcome(
        conn,
        Doing {
            node: &save.node,
            kind: &save.kind,
            by: &save.by,
            revs: (found.rev, found.rev + 1),
            runner: save.runner.as_deref(),
            blobs: &save.blobs,
            undo: save.undo.clone(),
            needs: save.needs,
        },
        save.outcome,
    )?;
    tell(conn, &save.node, &save.by, &save.tell)?;
    let rev = found.rev + Rev::from(change.is_some());
    answer(conn, &save.by, &save.node, (rev, change), reply)
}

/// The runner that did this, and the wake it did it for.
pub(crate) fn ran(save: &Save) -> Option<(String, i64)> {
    save.woken.clone()
}

/// What an outcome is for, and who it is from.
pub(super) struct Doing<'a> {
    pub node: &'a str,
    pub kind: &'a Kind,
    pub by: &'a By,
    /// The revision before and after.
    pub revs: (Rev, Rev),
    pub runner: Option<&'a str>,
    pub blobs: &'a [Held],
    pub undo: Undo,
    pub needs: Option<Level>,
}

/// Saves an outcome in the given revision. Returns the number of the change if
/// the contents are different now. If not, there is no new revision. If the two
/// revisions are the same one, the node was just made, and that is listed.
pub(super) fn outcome(conn: &Connection, it: Doing<'_>, outcome: Outcome) -> Result<Option<i64>> {
    let Doing { node, kind, by, .. } = it;
    nobody_is_forgotten(&outcome)?;
    let mut new = None;
    for change in outcome.changes {
        match change {
            Change::Contents(blob) => new = Some(blob),
            _ => {
                let why = format!("{} is made with contents, and records come later", kind.id);
                return Err(Error::refused(why));
            }
        }
    }
    let changed = match new {
        Some(blob) => set_contents(conn, &it, &blob)?,
        None => None,
    };
    if let Some(runner) = it.runner {
        set_memo(conn, node, runner, &outcome.memo)?;
    }
    if !outcome.wakes.is_empty() {
        let asked = Wakes {
            ran: None,
            asked: outcome.wakes,
            way: by.way.clone(),
        };
        wake(conn, node, by, &asked)?;
    }
    let lines = outcome.activity.into_iter();
    let lines = lines.map(|said| Line::from_driver(kind, said));
    say(conn, node, by, lines.collect::<Result<_>>()?)?;
    Ok(changed)
}

/// Keeps what a runner left for its next run.
pub(super) fn set_memo(conn: &Connection, node: &str, runner: &str, memo: &Value) -> Result<()> {
    let sql = "INSERT INTO memos VALUES (?1, ?2, ?3)
               ON CONFLICT DO UPDATE SET memo = excluded.memo";
    let memo = write_json(memo)?;
    conn.prepare_cached(sql)?.execute([node, runner, &memo])?;
    Ok(())
}

struct Version {
    rev: Rev,
    hash: Hash,
    label: String,
    bytes: u64,
}

fn set_contents(conn: &Connection, it: &Doing<'_>, blob: &Blob) -> Result<Option<i64>> {
    let Doing {
        node,
        by,
        revs: (before, after),
        blobs,
        ..
    } = *it;
    let hash = named(blob.id.as_str())?;
    let old = current(conn, node)?;
    if old.as_ref().is_some_and(|old| old.hash == hash) {
        return Ok(None);
    }
    // Known to this node, or stored just now. Never just a name that somebody
    // made up, or cleaning up could take it, or it could be another node's.
    let sql = "SELECT rev, blob, label, bytes FROM contents WHERE blob = ?1 AND node = ?2
               ORDER BY rev LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    let known = find.query_row(params![hash, node], version).optional()?;
    let had = known.is_some();
    let new = match known {
        Some(known) => Version {
            rev: after,
            ..known
        },
        None => {
            let held = held(blobs, hash)?;
            Version {
                rev: after,
                hash,
                label: held.label().to_owned(),
                bytes: held.blob().bytes,
            }
        }
    };
    let sql = "INSERT INTO contents VALUES (?1, ?2, ?3, ?4, ?5)";
    conn.prepare_cached(sql)?.execute(params![
        node,
        new.rev,
        new.hash,
        new.label,
        new.bytes as i64
    ])?;
    let sql = "UPDATE nodes SET rev = ?2, contents = ?2 WHERE id = ?1";
    conn.prepare_cached(sql)?.execute(params![node, after])?;
    changed_by(conn, node, by)?;

    let mut usage: BTreeMap<String, Usage> = usage_here(conn, node)?;
    let mut was = Value::Null;
    if let Some(old) = old {
        let count = usage.entry(old.label).or_default();
        count.now -= old.bytes;
        count.old += old.bytes;
        was = json!({ "contents": old.rev });
    }
    let count = usage.entry(new.label).or_default();
    count.now += new.bytes;
    if had {
        count.old -= new.bytes;
    }
    keep_up(conn, node, || set_usage(conn, node, Counted::Here, &usage))?;
    if before == after {
        return Ok(None);
    }
    let happened = Happened {
        node,
        by,
        what: "contents",
        revs: (before, after),
        was: &was,
        only_for: None,
        undo: it.undo.clone(),
        needs: it.needs,
    };
    list(conn, &happened).map(Some)
}

fn current(conn: &Connection, node: &str) -> Result<Option<Version>> {
    let sql = "SELECT rev, blob, label, bytes FROM contents WHERE node = ?1
               ORDER BY rev DESC LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    Ok(find.query_row([node], version).optional()?)
}

fn version(r: &rusqlite::Row<'_>) -> rusqlite::Result<Version> {
    Ok(Version {
        rev: r.get(0)?,
        hash: r.get(1)?,
        label: r.get(2)?,
        bytes: r.get::<_, i64>(3)? as u64,
    })
}

/// A blob's name, from text that a driver gave.
pub(crate) fn named(id: &str) -> Result<Hash> {
    let wrong = || Error::refused(format!("{id} is not the name of a blob"));
    id.parse().map_err(|_| wrong())
}

/// The blob that was stored for this change.
pub(crate) fn held(blobs: &[Held], hash: Hash) -> Result<&Held> {
    let found = blobs.iter().find(|held| held.hash() == hash);
    found.ok_or_else(|| Error::NoBlob {
        hash: hash.to_string(),
    })
}
