//! Filling a new store without waiting for the disk at every change.
//!
//! A change is confirmed only when it is safely on disk. That is the rule for
//! every store that is in use, and it costs a flush or two for each change. When
//! somebody imports a whole organization, nobody relies on the first half of it.
//! If the program ends in between, it is thrown away and done again. So nothing
//! is flushed until all of it is there. [`Unfinished`] keeps everybody away
//! until then.

use super::{Limits, Store, Unfinished};
use crate::db::empty_log;
use crate::disk::Flush;
use crate::key::key_file;
use crate::{Error, Result};
use std::path::{Path, PathBuf};

/// Finishes a store that was filled. It is only given to whoever began.
#[must_use = "without `finish` the store can never be opened"]
#[derive(Debug)]
pub struct Filling(Unfinished);

impl Store {
    /// Makes a new store that does not wait for the disk, to put a lot in it at
    /// once. Everything works as usual, and nothing in it counts before
    /// [`Filling::finish`] has returned. If the program ends or the computer loses
    /// power before that, the folder has to be thrown away, and
    /// [`Store::open`] refuses it.
    ///
    /// Only for a folder in which there never was a store. One that is in use, or
    /// was, is refused and not touched.
    pub fn open_to_fill(folder: &Path) -> Result<(Self, Filling)> {
        let key = key_file(folder)?;
        let (store, unfinished) = Self::open_in(folder, Limits::default(), &key, Flush::AtTheEnd)?;
        let never = || Error::refused("a store that is filled has a mark");
        Ok((store, Filling(unfinished.ok_or_else(never)?)))
    }
}

impl Filling {
    /// Flushes everything, and lets the store be opened from now on. Close it
    /// first: every copy of the store has to be dropped.
    ///
    /// If this fails, the folder stays unfinished for good.
    pub fn finish(mut self) -> Result<()> {
        self.0.alone()?;
        passed!("a filled store is closed");
        for file in databases(self.0.folder())? {
            step!("empty the log of a filled file");
            empty_log(&file)?;
        }
        passed!("every log is empty");
        self.0.finish()
    }
}

/// Every database in a store.
fn databases(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut all = vec![folder.join("org.db")];
    for inside in ["nodes", "logs"] {
        let inside = folder.join(inside);
        let about = |e| Error::io(&inside, &e);
        for file in std::fs::read_dir(&inside).map_err(about)? {
            let file = file.map_err(about)?.path();
            if file.extension().is_some_and(|ending| ending == "db") {
                all.push(file);
            }
        }
    }
    Ok(all)
}
