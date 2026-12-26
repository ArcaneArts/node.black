use super::IfMissing;
use crate::disk::Flush;
use crate::{Error, Result};
use rusqlite::config::DbConfig::{SQLITE_DBCONFIG_ENABLE_QPSG, SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE};
use rusqlite::{Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

/// Opens a file for this program and no other one, which is the rule for a store
/// anyway.
///
/// SQLite then keeps the index of the log in ordinary memory. Otherwise that is a
/// file that is mapped, and if the disk goes away, the system ends the whole
/// program the next time anybody looks at it, without a word. This way it is an
/// error like any other. <https://www.sqlite.org/vfs.html#standard_unix_vfses>
fn open_alone(path: &Path, flags: OpenFlags) -> rusqlite::Result<Connection> {
    match cfg!(unix) {
        true => Connection::open_with_flags_and_vfs(path, flags, "unix-excl"),
        false => Connection::open_with_flags(path, flags),
    }
}

/// The only place that opens a SQLite file. Changes nothing in it yet, not
/// even by closing it again.
pub(super) fn open(path: &Path, missing: IfMissing) -> Result<Connection> {
    super::ours::check(path)?;
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if missing == IfMissing::Make {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = open_alone(path, flags).map_err(|e| {
        let cannot = e.sqlite_error_code() == Some(rusqlite::ErrorCode::CannotOpen);
        if cannot && !path.exists() {
            let file = path.display().to_string();
            return Error::Missing { file };
        }
        Error::from(e).about(path)
    })?;
    conn.set_db_config(SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    Ok(conn)
}

/// Settings every connection needs, readers included: whichever is closed last
/// moves the log into the file, and that has to be flushed too.
///
/// An ordinary flush on macOS stops at the disk's own cache, so SQLite is told
/// to ask for a full one. The two settings do nothing on other systems.
/// <https://www.sqlite.org/pragma.html#pragma_fullfsync>
pub(super) fn prepare(conn: &Connection, flush: Flush) -> Result<()> {
    conn.busy_timeout(Duration::from_secs(10))?;
    // Before the mode, because changing the mode writes to a new file.
    let how = if flush == Flush::AtTheEnd || broken!("does not flush at all") {
        "off"
    } else {
        "full"
    };
    conn.pragma_update(None, "synchronous", how)?;
    let full = !broken!("flushes only the ordinary way");
    conn.pragma_update(None, "fullfsync", full)?;
    conn.pragma_update(None, "checkpoint_fullfsync", full)?;
    let mode: String =
        conn.pragma_update_and_check(None, "journal_mode", "wal", |row| row.get(0))?;
    if mode != "wal" {
        let why = format!("SQLite chose {mode} mode, which is not safe here");
        let file = String::new();
        return Err(Error::Disk { file, why });
    }
    conn.pragma_update(None, "foreign_keys", true)?;
    conn.pragma_update(None, "trusted_schema", false)?;
    // Or it may plan a statement again each time it gets other values, which can
    // take longer than the statement itself.
    conn.set_db_config(SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    conn.set_prepared_statement_cache_capacity(64);
    conn.set_db_config(SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
    #[cfg(test)]
    crate::tests::settings::remember(conn);
    Ok(())
}

/// One more setting, for the connection that writes.
///
/// Every change in a group can be refused by itself, so SQLite keeps the pages
/// it touches as they were before. It does that in a file unless told
/// otherwise. That took most of the time when many changes came together, and a
/// file that only matters until the group is saved is no use to anybody.
pub(super) fn prepare_to_write(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "temp_store", "memory")?;
    Ok(())
}
