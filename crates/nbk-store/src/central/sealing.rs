//! Whether the files in the store are sealed, and with which key.

use crate::Result;
use rusqlite::{Connection, params};

/// What the database knows about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sealing {
    /// 0 if no file is sealed, 1 if every new one is, 2 if all are. Nothing in a
    /// store that was only just made.
    pub so_far: Option<i64>,
    /// Which key. Nothing right after a backup was restored.
    pub key: Option<Vec<u8>>,
    /// Whether there are secrets, which were sealed with the key too.
    pub secrets: bool,
}

pub(crate) fn sealing(conn: &Connection) -> Result<Sealing> {
    let sql = "SELECT sealed, key_mark, EXISTS (SELECT 1 FROM secrets) FROM about";
    let known = conn.query_row(sql, [], |r| {
        Ok(Sealing {
            so_far: r.get(0)?,
            key: r.get(1)?,
            secrets: r.get(2)?,
        })
    })?;
    Ok(known)
}

pub(crate) fn sealed_with(conn: &Connection, so_far: i64, key: [u8; 16]) -> Result<()> {
    let sql = "UPDATE about SET sealed = ?1, key_mark = ?2";
    conn.execute(sql, params![so_far, key])?;
    Ok(())
}
