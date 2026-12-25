//! Noticing that an older copy of this database was put back.

use crate::Result;
use rusqlite::{Connection, OptionalExtension};

/// Numbers that are left out after an older copy was put back. The ones it
/// does not know of may have been given out already, and whoever syncs would
/// take new changes for those.
const LEFT_OUT: i64 = 1_000_000;

/// The last number that was given to a change, or 0. Not always the number of the
/// last change there is: see [`LEFT_OUT`].
pub(crate) fn last_number(conn: &Connection) -> Result<i64> {
    let sql = "SELECT seq FROM sqlite_sequence WHERE name = 'changes'";
    let mut find = conn.prepare_cached(sql)?;
    let last: Option<i64> = find.query_row([], |r| r.get(0)).optional()?;
    Ok(last.unwrap_or(0))
}

/// Remembers that this is an older copy. `reached` is a number that a change is
/// known to have had.
pub(crate) fn found_older(conn: &Connection, reached: i64) -> Result<()> {
    conn.execute("UPDATE about SET older = 1", [])?;
    conn.execute("DELETE FROM sqlite_sequence WHERE name = 'changes'", [])?;
    let sql = "INSERT INTO sqlite_sequence (name, seq) VALUES ('changes', ?1)";
    conn.execute(sql, [reached.saturating_add(LEFT_OUT)])?;
    Ok(())
}

/// Whether this is an older copy, and nobody has said yet that this is fine.
pub(crate) fn is_older(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row("SELECT older FROM about", [], |r| r.get(0))?)
}

pub(crate) fn accept_older(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE about SET older = 0", [])?;
    Ok(())
}
