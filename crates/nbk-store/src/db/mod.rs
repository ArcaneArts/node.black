//! One SQLite file: how it is opened, upgraded, read and written.

mod connect;
mod ours;
mod readers;
mod still;
mod upgrade;
mod writer;

use crate::disk::Flush;
use crate::{Error, Result};
pub(crate) use ours::{is_at, remember};
use readers::Readers;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
pub(crate) use still::Still;
use writer::Writer;

/// What is in a file, as the list of steps that made it. A file's version is
/// how many it has been through. Steps are only ever added at the end.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Layout {
    pub steps: &'static [Step],
}

/// From one version to the next.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Step {
    Sql(&'static str),
    /// For what SQL cannot say.
    Code(fn(&Connection) -> Result<()>),
}

/// An open file, with one writer and a few readers.
pub(crate) struct Db {
    path: PathBuf,
    writer: Writer,
    readers: Readers,
}

/// What to do if the file is not there, or has nothing in it. That second case
/// matters as much: SQLite takes an empty file for a new database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IfMissing {
    Make,
    Fail,
}

/// Moves everything out of a file's log into the file itself, and flushes that.
/// Nobody else may have it open.
pub(crate) fn empty_log(path: &Path) -> Result<()> {
    let named = |e: Error| e.about(path);
    let conn = connect::open(path, IfMissing::Fail)?;
    connect::prepare(&conn, Flush::Always).map_err(named)?;
    let sql = "PRAGMA wal_checkpoint(TRUNCATE)";
    let busy: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .map_err(|e| named(e.into()))?;
    if busy != 0 {
        let folder = path.display().to_string();
        return Err(Error::InUse { folder });
    }
    Ok(())
}

impl Db {
    /// Opens a file and brings it up to date. A file from a newer version is
    /// refused before anything in it is touched.
    pub fn open(
        path: &Path,
        layout: Layout,
        missing: IfMissing,
        max_readers: usize,
        flush: Flush,
    ) -> Result<Self> {
        let named = |e: Error| e.about(path);
        let conn = connect::open(path, missing)?;
        let version = upgrade::check(path, &conn, layout)?;
        if version == 0 && missing == IfMissing::Fail {
            let file = path.display().to_string();
            return Err(Error::Missing { file });
        }
        connect::prepare(&conn, flush).map_err(named)?;
        connect::prepare_to_write(&conn).map_err(named)?;
        passed!("a file is open");
        let db = Self {
            path: path.to_owned(),
            writer: Writer::new(conn, path, flush),
            readers: Readers::new(path, max_readers, flush),
        };
        if (version as usize) < layout.steps.len() {
            db.write(move |conn| upgrade::run(conn, layout))?;
            passed!("a file is up to date");
        }
        Ok(db)
    }

    /// Changes the file. Returns when the change is safely on disk, together
    /// with whatever else was waiting. If `work` fails, none of it is saved.
    ///
    /// `work` must not write to the same file again through this function. It
    /// would wait for itself.
    pub fn write<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.writer.write(work).map_err(|e| e.about(&self.path))
    }

    /// How many changes are in the queue.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.writer.waiting()
    }

    /// Looks at the file as it is at one moment. Never waits for a write.
    pub fn read<T>(&self, look: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        #[cfg(test)]
        self.writer.save_late();
        self.readers.read(look).map_err(|e| e.about(&self.path))
    }
}
