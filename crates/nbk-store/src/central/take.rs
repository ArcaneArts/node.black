//! Hearing from node files.

use super::common::{list, say, set_usage};
use crate::note::Note;
use crate::types::Rev;
use crate::{Error, Result};
use nbk_driver::Value;
use rusqlite::{Connection, OptionalExtension, params};

/// What the central database had heard from a node file when it was first
/// written to. The file counts on from here if it is behind, which happens when
/// an older copy of it was put back. Otherwise its next notes would look like
/// repeats and be dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Floor {
    pub told: i64,
    pub inside: Rev,
}

/// Marks a node file before the first change to it, so its notes are looked for
/// if the program dies.
pub(crate) fn mark(conn: &Connection, node: &str) -> Result<Floor> {
    let sql = "SELECT told, inside, own_file FROM nodes WHERE id = ?1";
    let found = conn.query_row(sql, [node], |r| {
        let (told, inside) = (r.get(0)?, r.get(1)?);
        Ok((Floor { told, inside }, r.get::<_, bool>(2)?))
    });
    match found.optional()? {
        None => Err(Error::not_found(format!("node {node}"))),
        Some((_, false)) => Err(Error::refused(format!("node {node} keeps no records"))),
        Some((floor, true)) => {
            let sql = "INSERT INTO marks VALUES (?1) ON CONFLICT DO NOTHING";
            conn.prepare_cached(sql)?.execute([node])?;
            Ok(floor)
        }
    }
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
            let revs = (note.before, note.after);
            list(conn, node, &note.by, "inside", revs, &Value::Null)?;
            let sql = "UPDATE nodes SET inside = ?2, changed_at = ?3 WHERE id = ?1";
            conn.prepare_cached(sql)?
                .execute(params![node, note.after, note.by.at])?;
            set_usage(conn, node, &note.usage)?;
        }
        let sql = "INSERT INTO attached VALUES (?1, ?2) ON CONFLICT DO NOTHING";
        let mut attach = conn.prepare_cached(sql)?;
        for blob in &note.blobs {
            attach.execute(params![node, blob])?;
        }
        say(conn, node, &note.by, note.lines)?;
        let sql = "UPDATE nodes SET told = ?2 WHERE id = ?1";
        conn.prepare_cached(sql)?
            .execute(params![node, note.number])?;
    }
    Ok(())
}

/// Every marked node, and whether it is in the tree.
pub(crate) fn marks(conn: &Connection) -> Result<Vec<(String, bool)>> {
    let sql = "SELECT marks.node, nodes.id IS NOT NULL
               FROM marks LEFT JOIN nodes ON nodes.id = marks.node";
    let mut find = conn.prepare(sql)?;
    let found = find.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn clear_marks(conn: &Connection, nodes: &[String]) -> Result<()> {
    let mut clear = conn.prepare("DELETE FROM marks WHERE node = ?1")?;
    for node in nodes {
        clear.execute([node])?;
    }
    Ok(())
}
