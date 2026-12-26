//! Hearing from node files.

use super::common::{Counted, Happened, changed_by, list, read_json, say, set_usage};
use super::keep::ask_for_jobs;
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

/// What the central database has heard from a node's file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Heard {
    /// The number of the last note.
    pub told: i64,
    /// The revision it said the inside was at.
    pub inside: Rev,
}

pub(crate) fn heard(conn: &Connection, node: &str) -> Result<Heard> {
    let mut find = conn.prepare_cached("SELECT told, inside FROM nodes WHERE id = ?1")?;
    let found = find.query_row([node], |r| {
        let (told, inside) = (r.get(0)?, r.get(1)?);
        Ok(Heard { told, inside })
    });
    let missing = || Error::not_found(format!("node {node}"));
    found.optional()?.ok_or_else(missing)
}

/// Marks the file of a node in the tree before it is first changed, so its notes
/// are looked for if the program dies.
pub(crate) fn mark(conn: &Connection, node: &str) -> Result<()> {
    heard(conn, node)?;
    let sql = "INSERT INTO marks (node, gone) VALUES (?1, 0) ON CONFLICT DO NOTHING";
    conn.prepare_cached(sql)?.execute([node])?;
    Ok(())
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
                needs: note.needs,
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
        attach(conn, node, &note.blobs)?;
        say(conn, node, &note.by, note.lines)?;
        tell(conn, node, &note.by, &note.tell)?;
        wake(conn, node, &note.by, &note.wakes)?;
        ask_for_jobs(conn, node, &note.by, &note.jobs)?;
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

/// Remembers that a node's file mentions these blobs.
pub(crate) fn attach(conn: &Connection, node: &str, blobs: &[Hash]) -> Result<()> {
    let sql = "INSERT INTO attached VALUES (?1, ?2) ON CONFLICT DO NOTHING";
    let mut attach = conn.prepare_cached(sql)?;
    for blob in blobs {
        attach.execute(params![node, blob])?;
    }
    Ok(())
}

/// Which of these blobs nobody has said yet that this node's file mentions.
pub(crate) fn not_attached(conn: &Connection, node: &str, blobs: &[Hash]) -> Result<Vec<Hash>> {
    let sql = "SELECT 1 FROM attached WHERE node = ?1 AND blob = ?2";
    let mut find = conn.prepare_cached(sql)?;
    let mut missing = Vec::new();
    for blob in blobs {
        if !find.exists(params![node, blob])? {
            missing.push(*blob);
        }
    }
    Ok(missing)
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

/// Lines waiting to go to the logs after this number, oldest first.
pub(crate) fn waiting(conn: &Connection, after: i64, limit: usize) -> Result<Vec<Numbered>> {
    let sql = "SELECT number, entry FROM outbox WHERE number > ?1 ORDER BY number LIMIT ?2";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query([after, limit as i64])?;
    let mut lines = Vec::new();
    while let Some(r) = found.next()? {
        lines.push((r.get(0)?, read_json(&r.get::<_, String>(1)?)?));
    }
    Ok(lines)
}

/// These lines are in the logs.
pub(crate) fn logged(conn: &Connection, lines: &[i64]) -> Result<()> {
    let mut remove = conn.prepare_cached("DELETE FROM outbox WHERE number = ?1")?;
    for number in lines {
        remove.execute([number])?;
    }
    Ok(())
}

/// Whether any version of any node needs this blob here, or any notice.
pub(crate) fn mentions(conn: &Connection, blob: Hash) -> Result<bool> {
    let sql = "SELECT 1 FROM contents WHERE blob = ?1 AND away = 0
               UNION ALL SELECT 1 FROM attached WHERE blob = ?1
               UNION ALL SELECT 1 FROM pictured WHERE blob = ?1
               UNION ALL SELECT 1 FROM notices WHERE blob = ?1";
    Ok(conn.prepare_cached(sql)?.exists([blob])?)
}

/// What a mark says about the file and the folder of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mark {
    /// The node is in the tree. Its file may have notes nobody has heard.
    Used,
    /// The node was being made and is not in the tree. Whoever asked was never
    /// told that it is.
    Making,
    /// The node was deleted, and its file and folder have to go.
    Gone,
}

fn meaning(in_the_tree: bool, gone: bool) -> Mark {
    match (in_the_tree, gone) {
        (true, _) => Mark::Used,
        (false, false) => Mark::Making,
        (false, true) => Mark::Gone,
    }
}

/// Every mark there is.
pub(crate) fn marks(conn: &Connection) -> Result<Vec<(String, Mark)>> {
    let sql = "SELECT marks.node, nodes.id IS NOT NULL, gone
               FROM marks LEFT JOIN nodes ON nodes.id = marks.node";
    let mut find = conn.prepare(sql)?;
    let found = find.query_map([], |r| Ok((r.get(0)?, meaning(r.get(1)?, r.get(2)?))))?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// What is known about a node that has something on disk. Nothing, if it is not
/// in the tree and not marked either.
pub(crate) fn mark_of(conn: &Connection, node: &str) -> Result<Option<Mark>> {
    let sql = "SELECT EXISTS (SELECT 1 FROM nodes WHERE id = ?1),
                      (SELECT gone FROM marks WHERE node = ?1)";
    let (in_the_tree, gone): (bool, Option<bool>) =
        conn.query_row(sql, [node], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let known = in_the_tree || gone.is_some();
    Ok(known.then(|| meaning(in_the_tree, gone.unwrap_or_default())))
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
