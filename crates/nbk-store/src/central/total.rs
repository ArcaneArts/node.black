//! What a node uses together with everything below it.
//!
//! Each node has its own total, and a change adds the difference to every node
//! above, in the same write. A tree is a few steps deep, so that costs little,
//! and reading a total costs nothing.

use crate::types::Usage;
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};

/// A difference, in bytes now and bytes of older versions.
type Difference = (i64, i64);

/// Everything a node uses by itself.
fn own(conn: &Connection, node: &str) -> Result<Difference> {
    let sql = "SELECT coalesce(sum(now), 0), coalesce(sum(old), 0) FROM (
                 SELECT now, old FROM usage WHERE node = ?1
                 UNION ALL SELECT bytes, 0 FROM folders WHERE node = ?1)";
    let mut find = conn.prepare_cached(sql)?;
    Ok(find.query_row([node], |r| Ok((r.get(0)?, r.get(1)?)))?)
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
    add(conn, node, (after.0 - before.0, after.1 - before.1))?;
    Ok(done)
}

/// Adds a difference to a node and everything above it.
pub(super) fn add(conn: &Connection, node: &str, (now, old): Difference) -> Result<()> {
    if (now, old) == (0, 0) {
        return Ok(());
    }
    let sql = "WITH RECURSIVE above (id) AS (
                 SELECT ?1 UNION SELECT parent FROM nodes JOIN above USING (id)
               )
               UPDATE nodes SET total_now = total_now + ?2, total_old = total_old + ?3
               WHERE id IN (SELECT id FROM above)";
    conn.prepare_cached(sql)?.execute(params![node, now, old])?;
    Ok(())
}

/// Moves what a node and everything below it uses from one place to another.
pub(super) fn carry(conn: &Connection, node: &str, from: &str, to: &str) -> Result<()> {
    let total = total(conn, node)?;
    let (now, old) = (total.now as i64, total.old as i64);
    add(conn, from, (-now, -old))?;
    add(conn, to, (now, old))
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
    for node in nodes.collect::<rusqlite::Result<Vec<_>>>()? {
        add(conn, &node, own(conn, &node)?)?;
    }
    Ok(())
}
