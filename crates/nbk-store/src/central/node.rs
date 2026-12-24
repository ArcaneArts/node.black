//! Making and removing nodes.

use super::common::{answer, first_answer, list, row, say};
use super::tell::{forget, tell};
use super::{save, take};
use crate::note::Note;
use crate::types::{Create, Delete, Rev, Saved};
use crate::{Error, Result};
use nbk_driver::{Value, json};
use rusqlite::{Connection, OptionalExtension, params};

/// The first half of making a node that has its own file.
#[derive(Debug)]
pub(crate) enum Begun {
    /// This was made before. Here is what the first request was told.
    Before(Saved),
    /// The file may be made now. If `again`, an earlier try may have left
    /// something behind, which goes first.
    Marked { again: bool },
}

/// Marks the node before its file is made. If the program dies, a mark without
/// a node means that the file has to go.
///
/// So a file that is there already, with no mark to say why, is never marked.
/// It could be the only copy of something, if an older central database was put
/// back.
pub(crate) fn begin(conn: &Connection, new: &Create, file_is_there: bool) -> Result<Begun> {
    if let Some(before) = first_answer(conn, &new.by)? {
        return Ok(Begun::Before(before));
    }
    check_place(conn, new)?;
    let sql = "INSERT INTO marks VALUES (?1) ON CONFLICT DO NOTHING";
    let marked = conn.prepare_cached(sql)?.execute([&new.id])?;
    let again = marked == 0;
    if file_is_there && !again {
        let why = format!("node {} has a file already, and nothing says why", new.id);
        return Err(Error::refused(why));
    }
    Ok(Begun::Marked { again })
}

/// Makes the node. `notes` are what its own file has to say, if it has one.
pub(crate) fn create(conn: &Connection, new: Create, notes: Option<Vec<Note>>) -> Result<Saved> {
    if let Some(before) = first_answer(conn, &new.by)? {
        return Ok(before);
    }
    check_place(conn, &new)?;
    let sql = "INSERT INTO nodes VALUES (?1, ?2, ?3, ?4, ?5, 1, NULL, 0, 0, ?6, ?6)";
    let own_file = notes.is_some();
    let at = new.by.at;
    conn.prepare_cached(sql)?.execute(params![
        new.id,
        new.parent,
        new.name,
        new.kind.id,
        own_file,
        at
    ])?;
    list(conn, &new.id, &new.by, "made", (0, 1), &Value::Null)?;
    say(conn, &new.id, &new.by, new.said)?;
    tell(conn, &new.id, &new.by, &new.tell)?;
    let reply = new.outcome.reply.clone();
    match notes {
        Some(notes) => take(conn, &new.id, notes)?,
        None => {
            // In the same revision that makes the node.
            save::outcome(
                conn,
                &new.id,
                &new.kind,
                &new.by,
                (1, 1),
                None,
                new.outcome,
                &new.blobs,
            )?;
        }
    }
    answer(conn, &new.by, &new.id, 1, reply)
}

fn check_place(conn: &Connection, new: &Create) -> Result<()> {
    if exists(conn, &new.id)? {
        let why = format!("there is a node {} already", new.id);
        return Err(Error::refused(why));
    }
    match &new.parent {
        Some(parent) => free(conn, parent, &new.name),
        None => {
            let sql = "SELECT id FROM nodes WHERE parent IS NULL";
            let top: Option<String> = conn.query_row(sql, [], |r| r.get(0)).optional()?;
            match top {
                Some(top) => Err(Error::refused(format!(
                    "{top} is the top of the tree already"
                ))),
                None => Ok(()),
            }
        }
    }
}

/// Whether something with this name can go here.
pub(super) fn free(conn: &Connection, parent: &str, name: &str) -> Result<()> {
    if !exists(conn, parent)? {
        return Err(Error::not_found(format!("node {parent}")));
    }
    let sql = "SELECT 1 FROM nodes WHERE parent = ?1 AND name = ?2";
    if conn.prepare_cached(sql)?.exists([parent, name])? {
        let why = format!("there is something called {name} here already");
        return Err(Error::refused(why));
    }
    Ok(())
}

pub(super) fn exists(conn: &Connection, node: &str) -> Result<bool> {
    let mut find = conn.prepare_cached("SELECT 1 FROM nodes WHERE id = ?1")?;
    Ok(find.exists([node])?)
}

/// Removes a node and everything the central database has about it, except that
/// it was there. If it has a file or a folder on disk, a mark says that has to go
/// too.
pub(crate) fn delete(conn: &Connection, gone: Delete, on_disk: bool) -> Result<Saved> {
    if let Some(before) = first_answer(conn, &gone.by)? {
        return Ok(before);
    }
    let node = &gone.node;
    let found = row(conn, node)?;
    if found.rev != gone.base {
        let (what, current) = (format!("node {node}"), found.rev);
        return Err(Error::Stale { what, current });
    }
    let sql = "SELECT 1 FROM nodes WHERE parent = ?1";
    if conn.prepare_cached(sql)?.exists([node])? {
        return Err(Error::refused(format!("node {node} is not empty")));
    }
    let sql = "SELECT parent, name FROM nodes WHERE id = ?1";
    let (parent, name) = conn.query_row(sql, [node], |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
    })?;
    if on_disk {
        let sql = "INSERT INTO marks VALUES (?1) ON CONFLICT DO NOTHING";
        conn.execute(sql, [node])?;
    }
    for sql in [
        "DELETE FROM contents WHERE node = ?1",
        "DELETE FROM attached WHERE node = ?1",
        "DELETE FROM usage WHERE node = ?1",
        "DELETE FROM settings WHERE node = ?1",
        "DELETE FROM memos WHERE node = ?1",
        "DELETE FROM users WHERE node = ?1",
        "DELETE FROM folders WHERE node = ?1",
        "DELETE FROM secrets WHERE node = ?1",
        "DELETE FROM access WHERE node = ?1",
        "DELETE FROM access WHERE user = ?1",
        "DELETE FROM nodes WHERE id = ?1",
    ] {
        conn.prepare_cached(sql)?.execute([node])?;
    }
    forget(conn, node)?;
    let was = json!({ "parent": parent, "name": name, "kind": found.kind });
    let after: Rev = found.rev + 1;
    list(conn, node, &gone.by, "deleted", (found.rev, after), &was)?;
    say(conn, node, &gone.by, gone.said)?;
    answer(conn, &gone.by, node, after, Value::Null)
}
