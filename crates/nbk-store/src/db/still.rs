use super::{IfMissing, connect};
use crate::disk::Flush;
use crate::{Error, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

/// A database as it is at one moment, while others go on writing to it.
///
/// Its pages are read through SQLite and not from the file. Some of them are only
/// in the log, and on Unix closing a file drops every lock that this program has
/// on it, also the ones of SQLite.
/// <https://www.sqlite.org/howtocorrupt.html#_posix_advisory_locks_canceled_by_a_separate_thread_doing_close_>
pub(crate) struct Still {
    path: PathBuf,
    conn: Connection,
}

impl Still {
    /// Everything read through this is from now on as it was when this returned.
    /// Its log cannot be moved into the file until this is gone, so do not keep it
    /// for long.
    pub fn open(path: &Path) -> Result<Self> {
        let named = |e: Error| e.about(path);
        let conn = connect::open(path, IfMissing::Fail)?;
        let version: u32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(|e| named(e.into()))?;
        if version == 0 {
            let file = path.display().to_string();
            return Err(Error::Missing { file });
        }
        connect::prepare(&conn, Flush::Always).map_err(named)?;
        let begin = || {
            conn.pragma_update(None, "query_only", true)?;
            conn.execute_batch("BEGIN")?;
            // The moment is that of the first thing that is read.
            conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        };
        begin().map_err(|e| named(e.into()))?;
        let path = path.to_owned();
        Ok(Self { path, conn })
    }

    pub fn read<T>(&self, look: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        look(&self.conn).map_err(|e| e.about(&self.path))
    }

    /// Lets SQLite look whether its pages make sense.
    pub fn check(&self) -> Result<()> {
        self.read(|conn| {
            let said: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
            match said == "ok" {
                true => Ok(()),
                false => Err(Error::Damaged {
                    file: String::new(),
                    why: said,
                }),
            }
        })
    }

    /// Hands over every page in order. Together they are the whole file.
    pub fn pages(&self, each: &mut dyn FnMut(&[u8]) -> Result<()>) -> Result<()> {
        self.read(|conn| {
            let mut find = conn.prepare("SELECT data FROM sqlite_dbpage ORDER BY pgno")?;
            let mut pages = find.query([])?;
            while let Some(page) = pages.next()? {
                let bytes = page.get_ref(0)?.as_blob();
                each(bytes.map_err(|e| Error::from(rusqlite::Error::from(e)))?)?;
            }
            Ok(())
        })
    }
}
