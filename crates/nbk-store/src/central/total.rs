//! What a node uses together with everything below it.
//!
//! Each node has its own total, and a change adds the difference to every node
//! above, in the same write. A tree is a few steps deep, so that costs little,
//! and reading a total costs nothing.

use crate::types::Usage;
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};

/// A difference, in bytes.
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) struct Difference {
    /// What is there now.
    now: i64,
    /// What only older versions still have.
    old: i64,
    /// How many of those that are there now are in the trash.
    trash: i64,
}

impl Difference {
    fn since(self, before: Self) -> Self {
        Self {
            now: self.now - before.now,
            old: self.old - before.old,
            trash: self.trash - before.trash,
        }
    }

    fn away(self) -> Self {
        Self::default().since(self)
    }
}

/// Everything a node uses by itself.
fn own(conn: &Connection, node: &str) -> Result<Difference> {
    let sql = "SELECT coalesce(sum(now), 0), coalesce(sum(old), 0) FROM (
                 SELECT now, old FROM usage WHERE node = ?1
                 UNION ALL SELECT bytes, 0 FROM folders WHERE node = ?1)";
    let mut find = conn.prepare_cached(sql)?;
    let read = |r: &Row<'_>| {
        Ok(Difference {
            now: r.get(0)?,
            old: r.get(1)?,
            trash: 0,
        })
    };
    Ok(find.query_row([node], read)?)
}

/// What a node and everything below it adds to the folder it is in. If it is in
/// the trash itself, all of it is.
fn whole(conn: &Connection, node: &str) -> Result<Difference> {
    let sql = "SELECT total_now, total_old, iif(trashed IS NULL, total_trash, total_now)
               FROM nodes WHERE id = ?1";
    let read = |r: &Row<'_>| {
        Ok(Difference {
            now: r.get(0)?,
            old: r.get(1)?,
            trash: r.get(2)?,
        })
    };
    Ok(conn.prepare_cached(sql)?.query_row([node], read)?)
}

/// Does something that may change what a node uses, and adds the difference to
/// it and everything above.
pub(super) fn keep_up<T>(
    conn: &Connection,
    node: &str,
    act: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let before = own(conn, node)?;
    let done = act()?;
    let after = own(conn, node)?;
    add(conn, node, after.since(before))?;
    Ok(done)
}

/// Adds a difference to a node and everything above it. Seen from above
/// something in the trash, all of it is in the trash.
fn add(conn: &Connection, node: &str, more: Difference) -> Result<()> {
    if more == Difference::default() {
        return Ok(());
    }
    let sql = "WITH RECURSIVE above (id, gone) AS (
                 SELECT ?1, 0
                 UNION SELECT parent, gone OR trashed IS NOT NULL FROM nodes JOIN above USING (id)
               )
               UPDATE nodes SET total_now = total_now + ?2, total_old = total_old + ?3,
                 total_trash = total_trash
                   + iif(id IN (SELECT id FROM above WHERE gone), ?2, ?4)
               WHERE id IN (SELECT id FROM above)";
    conn.prepare_cached(sql)?
        .execute(params![node, more.now, more.old, more.trash])?;
    Ok(())
}

/// Moves what a node and everything below it uses from one place to another.
pub(super) fn carry(conn: &Connection, node: &str, from: &str, to: &str) -> Result<()> {
    let whole = whole(conn, node)?;
    add(conn, from, whole.away())?;
    add(conn, to, whole)
}

/// Before a node is removed from a folder.
pub(super) fn leave(conn: &Connection, node: &str, folder: &str) -> Result<()> {
    add(conn, folder, whole(conn, node)?.away())
}

/// Does something that puts a node of this folder in the trash, or takes it out.
pub(super) fn throw(
    conn: &Connection,
    node: &str,
    folder: &str,
    act: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let before = whole(conn, node)?;
    act()?;
    add(conn, folder, whole(conn, node)?.since(before))
}

pub(crate) fn total(conn: &Connection, node: &str) -> Result<Usage> {
    let sql = "SELECT total_now, total_old FROM nodes WHERE id = ?1";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([node], |r| {
        let (now, old): (i64, i64) = (r.get(0)?, r.get(1)?);
        Ok(Usage {
            now: now as u64,
            old: old as u64,
        })
    });
    let missing = || Error::not_found(format!("node {node}"));
    found.optional()?.ok_or_else(missing)
}

/// Counts everything from the start, for a store from before there were totals.
pub(super) fn count_all(conn: &Connection) -> Result<()> {
    let mut find = conn.prepare("SELECT node FROM usage UNION SELECT node FROM folders")?;
    let nodes = find.query_map([], |r| r.get::<_, String>(0))?;
    // Nothing knows about the trash at this step.
    let sql = "WITH RECURSIVE above (id) AS (
                 SELECT ?1 UNION SELECT parent FROM nodes JOIN above USING (id)
               )
               UPDATE nodes SET total_now = total_now + ?2, total_old = total_old + ?3
               WHERE id IN (SELECT id FROM above)";
    let mut add = conn.prepare(sql)?;
    for node in nodes.collect::<rusqlite::Result<Vec<_>>>()? {
        let own = own(conn, &node)?;
        add.execute(params![node, own.now, own.old])?;
    }
    Ok(())
}

/// Counts the trash from the start, for a store from before that was known.
/// Everything in there counts for each folder above it, up to the first one that
/// is in the trash as well. From there on it is a part of that.
pub(super) fn count_trash(conn: &Connection) -> Result<()> {
    let mut find = conn.prepare("SELECT id, total_now FROM nodes WHERE trashed IS NOT NULL")?;
    let found = find.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let sql = "WITH RECURSIVE above (id) AS (
                 SELECT parent FROM nodes WHERE id = ?1
                 UNION SELECT parent FROM nodes JOIN above USING (id) WHERE trashed IS NULL
               )
               UPDATE nodes SET total_trash = total_trash + ?2 WHERE id IN (SELECT id FROM above)";
    let mut add = conn.prepare(sql)?;
    for (node, bytes) in found.collect::<rusqlite::Result<Vec<_>>>()? {
        add.execute(params![node, bytes])?;
    }
    Ok(())
}
