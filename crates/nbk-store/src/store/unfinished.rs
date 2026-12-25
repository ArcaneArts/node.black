//! A store that is not complete yet, and must not be opened by anybody.
//!
//! Some things are done to a whole store at once: filling a new one, or putting a
//! backup back. Nobody relies on the first half of that. So it is not flushed on
//! the way but as a whole at the end, and until then there is a mark in the
//! folder. The mark is on disk before anything else is, and goes away after
//! everything else is.

use super::{Lock, is_used, lock};
use crate::disk::{flush_all, flush_folder};
use crate::{Error, Result};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The file that says so.
const MARK: &str = "unfinished";

/// For whoever finds it.
const WHY: &str = "Something was being put into this store as a whole, and that never ended. \
                   Nothing in this folder is complete. Remove it and start again.\n";

/// A folder that is becoming a store. As long as the mark is in it,
/// [`Store::open`](crate::Store::open) refuses it.
///
/// There is no way to get this for a folder that has the mark already. So what a
/// program left behind when it died can never be called finished.
#[must_use = "without `finish` the store can never be opened"]
pub struct Unfinished {
    folder: PathBuf,
    /// Keeps others out while files are written. Not there while a `Store` has
    /// the folder, because that has the lock.
    lock: Option<Lock>,
}

impl std::fmt::Debug for Unfinished {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unfinished")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

impl Unfinished {
    /// Makes the folder, if it is not there, and marks it. Both are safely on
    /// disk when this returns. Nobody can open a store there for as long as you
    /// have the answer, and nobody at all before [`finish`](Self::finish).
    ///
    /// Refuses a folder that has a store in it, or had one, and does not touch it.
    pub fn begin(folder: &Path) -> Result<Self> {
        let folder = std::path::absolute(folder).map_err(|e| Error::io(folder, &e))?;
        std::fs::create_dir_all(&folder).map_err(|e| Error::io(&folder, &e))?;
        let lock = lock(&folder)?;
        Ok(Self {
            lock: Some(lock),
            ..Self::mark(&folder)?
        })
    }

    /// The same for a folder that is locked already.
    pub(super) fn mark(folder: &Path) -> Result<Self> {
        refuse(folder)?;
        if is_used(folder)? || folder.join("org.db").exists() {
            let why = format!("there is a store in {} already", folder.display());
            return Err(Error::refused(why));
        }
        let mark = folder.join(MARK);
        let about = |e| Error::io(&mark, &e);
        step!("mark an unfinished store");
        let mut file = File::create_new(&mark).map_err(about)?;
        file.write_all(WHY.as_bytes()).map_err(about)?;
        file.sync_all().map_err(about)?;
        drop(file);
        step!("flush the mark of an unfinished store");
        flush_folder(folder)?;
        if let Some(above) = folder.parent() {
            flush_folder(above)?;
        }
        passed!("an unfinished store is marked");
        Ok(Self {
            folder: folder.to_owned(),
            lock: None,
        })
    }

    /// Where it is.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Takes the lock, if somebody else had it until now.
    pub(super) fn alone(&mut self) -> Result<()> {
        if self.lock.is_none() {
            self.lock = Some(lock(&self.folder)?);
        }
        Ok(())
    }

    /// Flushes everything below the folder, whatever it is, and takes the mark
    /// away. From then on it can be opened. Every file has to be complete and
    /// closed by now.
    ///
    /// If this fails, the store stays unfinished for good.
    pub fn finish(mut self) -> Result<()> {
        self.alone()?;
        let folder = &self.folder;
        flush_all(folder)?;
        passed!("an unfinished store is on disk");
        step!("remove the mark of an unfinished store");
        let mark = folder.join(MARK);
        std::fs::remove_file(&mark).map_err(|e| Error::io(&mark, &e))?;
        passed!("the mark of an unfinished store is gone");
        // If this fails, the mark may come back with the power, and then a good
        // store is refused. Never the other way around.
        step!("flush the folder of a finished store");
        flush_folder(folder)
    }
}

/// Refuses a store that is not finished. Before anything in it is looked at.
pub(super) fn refuse(folder: &Path) -> Result<()> {
    let mark = folder.join(MARK);
    match mark.try_exists() {
        Ok(false) => Ok(()),
        Ok(true) => Err(Error::Unfinished {
            folder: folder.display().to_string(),
        }),
        Err(e) => Err(Error::io(&mark, &e)),
    }
}
