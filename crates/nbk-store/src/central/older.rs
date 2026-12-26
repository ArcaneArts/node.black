//! Noticing that an older copy of this database was put back.

use crate::Result;
use rusqlite::{Connection, OptionalExtension, params};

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
    // Whoever ran for a wake may have saved that under its number, and somebody
    // may have a list of notices on screen. There are never more of those than
    // changes and what is left out together, so the same number does for all.
    for name in ["changes", "notices", "wakes"] {
        conn.execute("DELETE FROM sqlite_sequence WHERE name = ?1", [name])?;
        let sql = "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)";
        conn.execute(sql, params![name, reached.saturating_add(LEFT_OUT)])?;
    }
    Ok(())
}

/// Goes on after a whole backup was restored. Changes that were made after it are
/// gone, and devices may have seen their numbers. So the next ones are higher than
/// `at`, the time in milliseconds, which goes up faster than anybody makes changes.
/// Then also a backup that is restored twice gives no number out again.
///
/// `whole` is false if this file itself had to be taken from an older backup than
/// the others.
pub(crate) fn go_on(conn: &Connection, at: i64, whole: bool) -> Result<()> {
    // Restoring seals every file, also if they were open in the backup.
    let sql = "UPDATE about SET older = ?1, sealed = 2, key_mark = NULL";
    conn.execute(sql, [!whole])?;
    for name in ["changes", "notices", "wakes"] {
        let sql = "SELECT coalesce(max(seq), 0) FROM sqlite_sequence WHERE name = ?1";
        let last: i64 = conn.query_row(sql, [name], |r| r.get(0))?;
        conn.execute("DELETE FROM sqlite_sequence WHERE name = ?1", [name])?;
        let sql = "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)";
        conn.execute(sql, params![name, last.saturating_add(LEFT_OUT).max(at)])?;
    }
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
