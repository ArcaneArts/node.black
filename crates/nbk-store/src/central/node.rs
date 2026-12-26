//! Making and removing nodes.

use super::common::{Happened, answer, changed_by, first_answer, list, row, say};
use super::edit::apply;
use super::tell::{blobs_are_known, forget, tell};
use super::total::leave;
use super::{mark_of, save, take};
use crate::note::Note;
use crate::seal::Seal;
use crate::types::{Create, Delete, Rev, Saved};
use crate::{Error, Result};
use nbk_core::name_key;
use nbk_driver::{Undo, Value, json};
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
/// Only while there is nothing in it but what it was made with, see
/// `Store::pick_up`. So a file that is there already, with no mark to say why, is
/// never marked.
/// It could be the only copy of something, if an older central database was put
/// back.
pub(crate) fn begin(conn: &Connection, new: &Create, file_is_there: bool) -> Result<Begun> {
    if let Some(before) = first_answer(conn, &new.by)? {
        return Ok(Begun::Before(before));
    }
    check_place(conn, new)?;
    let again = mark_of(conn, &new.id)?.is_some();
    if file_is_there && !again {
        let why = format!("node {} has a file already, and nothing says why", new.id);
        return Err(Error::refused(why));
    }
    let sql = "INSERT INTO marks (node, gone) VALUES (?1, 0) ON CONFLICT DO UPDATE SET gone = 0";
    conn.prepare_cached(sql)?.execute([&new.id])?;
    Ok(Begun::Marked { again })
}

/// Makes the node. `notes` are what its own file has to say, if it has one.
pub(crate) fn create(
    conn: &Connection,
    new: Create,
    notes: Option<Vec<Note>>,
    seal: &Seal,
) -> Result<Saved> {
    if let Some(before) = first_answer(conn, &new.by)? {
        return Ok(before);
    }
    check_place(conn, &new)?;
    let sql = "INSERT INTO nodes (id, parent, name, name_key, kind, own_file, rev, inside, told,
                 made_at, changed_at)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, ?7, ?7)";
    let own_file = notes.is_some();
    let at = new.by.at;
    conn.prepare_cached(sql)?.execute(params![
        new.id,
        new.parent,
        new.name,
        name_key(&new.name),
        new.kind.id,
        own_file,
        at
    ])?;
    let happened = Happened {
        node: &new.id,
        by: &new.by,
        what: "made",
        revs: (0, 1),
        was: &Value::Null,
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    };
    let change = list(conn, &happened)?;
    for to in new.also {
        apply(conn, &new.id, &new.by, to, seal)?;
    }
    say(conn, &new.id, &new.by, new.said)?;
    blobs_are_known(&new.tell, &new.blobs, |_| Ok(false))?;
    tell(conn, &new.id, &new.by, &new.tell)?;
    let reply = new.outcome.reply.clone();
    match notes {
        Some(notes) => take(conn, &new.id, notes)?,
        None => {
            // In the same revision that makes the node.
            let doing = save::Doing {
                node: &new.id,
                kind: &new.kind,
                by: &new.by,
                revs: (1, 1),
                runner: None,
                blobs: &new.blobs,
                undo: Undo::Automatic,
                needs: None,
            };
            save::outcome(conn, doing, new.outcome)?;
        }
    }
    changed_by(conn, &new.id, &new.by)?;
    if let Some(dated) = new.dated {
        let sql = "UPDATE nodes SET made_at = ?2, changed_at = ?2 WHERE id = ?1";
        conn.prepare_cached(sql)?.execute(params![new.id, dated])?;
    }
    answer(conn, &new.by, &new.id, (1, Some(change)), reply)
}

/// Makes several nodes without a file of their own, in the order they come. An
/// error about one of them means that none is made.
pub(crate) fn create_all(conn: &Connection, all: Vec<Create>, seal: &Seal) -> Result<Vec<Saved>> {
    let one = |new| create(conn, new, None, seal);
    all.into_iter().map(one).collect()
}

fn check_place(conn: &Connection, new: &Create) -> Result<()> {
    if exists(conn, &new.id)? {
        let why = format!("there is a node {} already", new.id);
        return Err(Error::refused(why));
    }
    match &new.parent {
        Some(parent) => {
            if !exists(conn, parent)? {
                return Err(Error::not_found(format!("node {parent}")));
            }
            free(conn, parent, &new.name, None)
        }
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

/// Whether something with this name can go here. `me` is what gets the name, if
/// that is there already, because it does not stand in its own way.
pub(super) fn free(conn: &Connection, parent: &str, name: &str, me: Option<&str>) -> Result<()> {
    let sql = "SELECT name FROM nodes
               WHERE parent = ?1 AND name_key = ?2 AND trashed IS NULL AND id IS NOT ?3 LIMIT 1";
    let mut find = conn.prepare_cached(sql)?;
    let there = find.query_row(params![parent, name_key(name), me], |r| r.get(0));
    match there.optional()? {
        Some(name) => Err(Error::Taken { name }),
        None => Ok(()),
    }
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
    // While it is still known where it was.
    say(conn, node, &gone.by, gone.said)?;
    if let Some(parent) = &parent {
        leave(conn, node, parent)?;
    }
    if on_disk {
        let sql = "INSERT INTO marks (node, gone) VALUES (?1, 1)
                   ON CONFLICT DO UPDATE SET gone = 1";
        conn.execute(sql, [node])?;
    }
    for sql in [
        "DELETE FROM contents WHERE node = ?1",
        "DELETE FROM attached WHERE node = ?1",
        "DELETE FROM pictured WHERE node = ?1",
        "DELETE FROM usage WHERE node = ?1",
        "DELETE FROM settings WHERE node = ?1",
        "DELETE FROM memos WHERE node = ?1",
        "DELETE FROM users WHERE node = ?1",
        "DELETE FROM folders WHERE node = ?1",
        "DELETE FROM secrets WHERE node = ?1",
        "DELETE FROM access WHERE node = ?1",
        "DELETE FROM access WHERE user = ?1",
        "DELETE FROM kept WHERE owner = ?1",
        "DELETE FROM points WHERE node = ?1",
        "DELETE FROM nodes WHERE id = ?1",
    ] {
        conn.prepare_cached(sql)?.execute([node])?;
    }
    forget(conn, node)?;
    let was = json!({ "parent": parent, "name": name, "kind": found.kind });
    let after: Rev = found.rev + 1;
    let happened = Happened {
        node,
        by: &gone.by,
        what: "deleted",
        revs: (found.rev, after),
        was: &was,
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    };
    let change = list(conn, &happened)?;
    answer(conn, &gone.by, node, (after, Some(change)), Value::Null)
}
