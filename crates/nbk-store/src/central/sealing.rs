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
    /// Whether there are secrets, or anything in a record that was sealed with the
    /// key too.
    pub secrets: bool,
}

pub(crate) fn sealing(conn: &Connection) -> Result<Sealing> {
    let secrets = super::has_sealed(conn)?;
    let known = conn.query_row("SELECT sealed, key_mark FROM about", [], |r| {
        Ok(Sealing {
            so_far: r.get(0)?,
            key: r.get(1)?,
            secrets,
        })
    })?;
    Ok(known)
}

pub(crate) fn sealed_with(conn: &Connection, so_far: i64, key: [u8; 16]) -> Result<()> {
    let sql = "UPDATE about SET sealed = ?1, key_mark = ?2";
    conn.execute(sql, params![so_far, key])?;
    Ok(())
}
