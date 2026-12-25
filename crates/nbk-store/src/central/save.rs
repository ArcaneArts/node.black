//! Saving what a driver returned for a node without a file of its own: its
//! contents, a memo and what it said, in one write.

use super::common::{
    Counted, Happened, answer, changed_by, first_answer, list, row, say, set_usage, usage_here,
    write_json,
};
use super::keep::ask_for_jobs;
use super::read::node_mentions;
use super::tell::{blobs_are_known, nobody_is_forgotten, tell, wake};
use super::total::keep_up;
use crate::note::Wakes;
use crate::types::{Base, By, Lies, Line, Rev, Save, Saved, Settled, Usage};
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
    ask_for_jobs(conn, node, by, &outcome.jobs)?;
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
    away: i64,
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
    // If its bytes are here for one version, they are for all.
    let sql = "SELECT rev, blob, label, bytes, away FROM contents WHERE blob = ?1 AND node = ?2
               ORDER BY away, rev LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    let known = find.query_row(params![hash, node], version).optional()?;
    let had = known.is_some();
    let from_held = |held: &Held| Version {
        rev: after,
        hash,
        label: held.label().to_owned(),
        bytes: held.blob().bytes,
        away: written(held.lies()),
    };
    let new = match known {
        // What was only elsewhere may come with its bytes this time.
        Some(known) => match held(blobs, hash) {
            Ok(held) if known.away != HERE && held.lies() == Lies::Here => from_held(held),
            _ => Version {
                rev: after,
                ..known
            },
        },
        None => from_held(held(blobs, hash)?),
    };
    let sql = "INSERT INTO contents (node, rev, blob, label, bytes, away)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    conn.prepare_cached(sql)?.execute(params![
        node,
        new.rev,
        new.hash,
        new.label,
        new.bytes as i64,
        new.away
    ])?;
    let sql = "UPDATE nodes SET rev = ?2, contents = ?2 WHERE id = ?1";
    conn.prepare_cached(sql)?.execute(params![node, after])?;
    changed_by(conn, node, by)?;

    let was = match &old {
        Some(old) => json!({ "contents": old.rev }),
        None => Value::Null,
    };
    // Some of it may be somewhere else, and takes up nothing here.
    if new.away != HERE && old.is_none() {
        // The first there is, so there is nothing to count.
    } else if new.away != HERE || some_is_away(conn, node)? {
        count_again(conn, node)?;
    } else {
        let mut usage: BTreeMap<String, Usage> = usage_here(conn, node)?;
        if let Some(old) = old {
            let count = usage.entry(old.label).or_default();
            count.now -= old.bytes;
            count.old += old.bytes;
        }
        let count = usage.entry(new.label).or_default();
        count.now += new.bytes;
        if had {
            count.old -= new.bytes;
        }
        keep_up(conn, node, || set_usage(conn, node, Counted::Here, &usage))?;
    }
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

/// In the column `away`: the bytes are in this store.
const HERE: i64 = 0;

/// How the column `away` says where the bytes of a version are.
fn written(lies: Lies) -> i64 {
    match lies {
        Lies::Here => HERE,
        Lies::There => 1,
        Lies::Unread => 2,
    }
}

/// The other way round.
pub(super) fn read_lies(away: i64) -> Lies {
    match away {
        HERE => Lies::Here,
        1 => Lies::There,
        _ => Lies::Unread,
    }
}

fn some_is_away(conn: &Connection, node: &str) -> Result<bool> {
    let sql = "SELECT 1 FROM contents WHERE node = ?1 AND away <> 0";
    Ok(conn.prepare_cached(sql)?.exists([node])?)
}

/// Counts what the contents of a node use here from the start: what is there now,
/// and what only older versions still have. Each blob counts once.
fn count_again(conn: &Connection, node: &str) -> Result<()> {
    let sql = "SELECT label, bytes, max(rev) = (SELECT max(rev) FROM contents WHERE node = ?1)
               FROM contents WHERE node = ?1 AND away = 0 GROUP BY blob";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map([node], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get(2)?))
    })?;
    let mut usage: BTreeMap<String, Usage> = BTreeMap::new();
    for one in found {
        let (label, bytes, is_now) = one?;
        let count = usage.entry(label).or_default();
        match is_now {
            true => count.now += bytes as u64,
            false => count.old += bytes as u64,
        }
    }
    keep_up(conn, node, || set_usage(conn, node, Counted::Here, &usage))
}

/// Notes where the bytes of one version are by now. Nothing about the node is
/// different for anybody, so this is no change and makes no new revision.
pub(crate) fn settle(conn: &Connection, node: &str, rev: Rev, to: &Settled) -> Result<()> {
    row(conn, node)?;
    let sql = "SELECT rev, blob, label, bytes, away FROM contents WHERE node = ?1 AND rev = ?2";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row(params![node, rev], version).optional()?;
    let missing = || Error::not_found(format!("version {rev} of node {node}"));
    let is = found.ok_or_else(missing)?;
    // Every version with the same bytes, because they are in one place.
    match to {
        Settled::There => {
            let sql = "UPDATE contents SET away = 1 WHERE node = ?1 AND blob = ?2 AND away = 0";
            conn.prepare_cached(sql)?.execute(params![node, is.hash])?;
        }
        Settled::Here(held) => {
            let (new, bytes) = (held.hash(), held.blob().bytes);
            if held.lies() != Lies::Here || is.away != written(Lies::Unread) && new != is.hash {
                let why = format!("version {rev} of node {node} has other contents");
                return Err(Error::refused(why));
            }
            let sql = "UPDATE contents SET away = 0, blob = ?3, bytes = ?4, label = ?5
                       WHERE node = ?1 AND blob = ?2";
            conn.prepare_cached(sql)?.execute(params![
                node,
                is.hash,
                new,
                bytes as i64,
                held.label()
            ])?;
        }
    }
    count_again(conn, node)
}

fn current(conn: &Connection, node: &str) -> Result<Option<Version>> {
    let sql = "SELECT rev, blob, label, bytes, away FROM contents WHERE node = ?1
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
        away: r.get(4)?,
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
