//! Hearing from node files.

use super::common::{Counted, Happened, changed_by, list, read_json, say, set_usage};
use super::point::note_points;
use super::save::set_memo;
use super::tell::{tell, wake};
use super::total::keep_up;
use crate::logs::Numbered;
use crate::note::Note;
use crate::types::{By, Rev};
use crate::{Error, Hash, Result};
use nbk_driver::{Undo, Value};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashSet;

/// What the central database had heard from a node file when it was first
/// written to. The file counts on from here if it is behind, which happens when
/// an older copy of it was put back. Otherwise its next notes would look like
/// repeats and be dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Floor {
    pub told: i64,
    pub inside: Rev,
}

/// Marks a node file before it is made or first changed, so its notes are looked
/// for if the program dies.
pub(crate) fn mark(conn: &Connection, node: &str) -> Result<Floor> {
    let sql = "SELECT told, inside FROM nodes WHERE id = ?1";
    let found = conn.query_row(sql, [node], |r| {
        let (told, inside) = (r.get(0)?, r.get(1)?);
        Ok(Floor { told, inside })
    });
    let missing = || Error::not_found(format!("node {node}"));
    let floor = found.optional()?.ok_or_else(missing)?;
    let sql = "INSERT INTO marks VALUES (?1) ON CONFLICT DO NOTHING";
    conn.prepare_cached(sql)?.execute([node])?;
    Ok(floor)
}

/// Takes in notes from a node's file, oldest first. The ones that were heard
/// before are skipped.
pub(crate) fn take(conn: &Connection, node: &str, notes: Vec<Note>) -> Result<()> {
    let sql = "SELECT told FROM nodes WHERE id = ?1";
    let told: Option<i64> = conn
        .prepare_cached(sql)?
        .query_row([node], |r| r.get(0))
        .optional()?;
    let Some(told) = told else {
        // The node is gone for good, and what happened in it does not matter.
        return Ok(());
    };
    for note in notes {
        if note.number <= told && !broken!("counts a repeated note twice") {
            continue;
        }
        if note.after != note.before {
            let by = By {
                request: note.request,
                ..note.by.clone()
            };
            let happened = Happened {
                node,
                by: &by,
                what: "inside",
                revs: (note.before, note.after),
                was: &Value::Null,
                only_for: note.only_for.as_deref(),
                undo: note.undo.clone().unwrap_or(Undo::Automatic),
            };
            list(conn, &happened)?;
            let sql = "UPDATE nodes SET inside = ?2 WHERE id = ?1";
            conn.prepare_cached(sql)?
                .execute(params![node, note.after])?;
            if note.only_for.is_none() {
                changed_by(conn, node, &by)?;
            }
            keep_up(conn, node, || {
                set_usage(conn, node, Counted::Inside, &note.usage)
            })?;
        }
        let sql = "INSERT INTO attached VALUES (?1, ?2) ON CONFLICT DO NOTHING";
        let mut attach = conn.prepare_cached(sql)?;
        for blob in &note.blobs {
            attach.execute(params![node, blob])?;
        }
        say(conn, node, &note.by, note.lines)?;
        tell(conn, node, &note.by, &note.tell)?;
        wake(conn, node, &note.by, &note.wakes)?;
        note_points(conn, node, &note.points)?;
        if let Some((runner, memo)) = &note.memo {
            set_memo(conn, node, runner, memo)?;
        }
        // The first note is also how the tree learns that there is a file.
        let sql = "UPDATE nodes SET told = ?2, own_file = 1 WHERE id = ?1";
        conn.prepare_cached(sql)?
            .execute(params![node, note.number])?;
    }
    Ok(())
}

/// The number of the change that made this revision of what is inside a node.
pub(crate) fn change_of(conn: &Connection, node: &str, rev: Rev) -> Result<Option<i64>> {
    let sql = "SELECT number FROM changes WHERE node = ?1 AND what = 'inside' AND rev_after = ?2
               ORDER BY number DESC LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    Ok(find
        .query_row(params![node, rev], |r| r.get(0))
        .optional()?)
}

/// Lines waiting to go to the logs, oldest first.
pub(crate) fn waiting(conn: &Connection, limit: usize) -> Result<Vec<Numbered>> {
    let sql = "SELECT number, entry FROM outbox ORDER BY number LIMIT ?1";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query([limit as i64])?;
    let mut lines = Vec::new();
    while let Some(r) = found.next()? {
        lines.push((r.get(0)?, read_json(&r.get::<_, String>(1)?)?));
    }
    Ok(lines)
}

/// Lines up to this number are in the logs.
pub(crate) fn logged(conn: &Connection, last: i64) -> Result<()> {
    conn.execute("DELETE FROM outbox WHERE number <= ?1", [last])?;
    Ok(())
}

/// Whether any version of any node mentions this blob, or any notice.
pub(crate) fn mentions(conn: &Connection, blob: Hash) -> Result<bool> {
    let sql = "SELECT 1 FROM contents WHERE blob = ?1
               UNION ALL SELECT 1 FROM attached WHERE blob = ?1
               UNION ALL SELECT 1 FROM notices WHERE blob = ?1";
    Ok(conn.prepare_cached(sql)?.exists([blob])?)
}

/// Every marked node, and whether it is in the tree.
pub(crate) fn marks(conn: &Connection) -> Result<Vec<(String, bool)>> {
    let sql = "SELECT marks.node, nodes.id IS NOT NULL
               FROM marks LEFT JOIN nodes ON nodes.id = marks.node";
    let mut find = conn.prepare(sql)?;
    let found = find.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// Whether a node is marked, and whether it is in the tree.
pub(crate) fn is_marked(conn: &Connection, node: &str) -> Result<(bool, bool)> {
    let sql = "SELECT EXISTS (SELECT 1 FROM marks WHERE node = ?1),
                      EXISTS (SELECT 1 FROM nodes WHERE id = ?1)";
    Ok(conn.query_row(sql, [node], |r| Ok((r.get(0)?, r.get(1)?)))?)
}

/// Every node that may have a file: the ones in the tree, and marked ones.
pub(crate) fn with_file(conn: &Connection) -> Result<HashSet<String>> {
    let sql = "SELECT id FROM nodes WHERE own_file = 1 UNION SELECT node FROM marks";
    let mut find = conn.prepare(sql)?;
    let found = find.query_map([], |r| r.get(0))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn clear_marks(conn: &Connection, nodes: &[String]) -> Result<()> {
    let mut clear = conn.prepare("DELETE FROM marks WHERE node = ?1")?;
    for node in nodes {
        clear.execute([node])?;
    }
    Ok(())
}
