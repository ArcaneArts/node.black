//! Filling a new store without waiting for the disk at every change.
//!
//! A change is confirmed only when it is safely on disk. That is the rule for
//! every store that is in use, and it costs a flush or two for each change. When
//! somebody imports a whole organization, nobody relies on the first half of it.
//! If the program ends in between, it is thrown away and done again.
//!
//! So a new store can be filled with nothing flushed, and flushed as a whole at
//! the end. Until that has happened there is a mark in its folder, and no store
//! with that mark can be opened. The mark is on disk before anything else is,
//! and goes away after everything else is.

use super::{Limits, Store, is_used, lock};
use crate::db::empty_log;
use crate::disk::{Flush, flush_folder, hand_over};
use crate::{Error, Result};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// The file that says that a store was never filled to the end.
const MARK: &str = "unfinished";

/// For whoever finds it.
const WHY: &str = "This store was being filled for the first time, and that never ended. \
                   Nothing in this folder is complete. Remove it and start again.\n";

/// Finishes a store that was filled. It is only given to whoever began, and
/// there is no other way to get one. So what a program left behind when it died
/// can never be called finished.
#[must_use = "without `finish` the store can never be opened"]
#[derive(Debug)]
pub struct Filling {
    folder: PathBuf,
}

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
        let folder = std::path::absolute(folder).map_err(|e| Error::io(folder, &e))?;
        let store = Self::open_in(
            &folder,
            Limits::default(),
            &folder.join("key"),
            Flush::AtTheEnd,
        )?;
        Ok((store, Filling { folder }))
    }
}

impl Filling {
    /// Flushes everything, and lets the store be opened from now on. Close it
    /// first: every copy of the store has to be dropped.
    ///
    /// If this fails, the folder stays unfinished for good.
    pub fn finish(self) -> Result<()> {
        let folder = &self.folder;
        let _lock = lock(folder)?;
        passed!("a filled store is closed");
        for file in databases(folder)? {
            step!("empty the log of a filled file");
            empty_log(&file)?;
        }
        passed!("every log is empty");
        hand_over_all(folder)?;
        // Now the drive has all of it, and this makes it keep it.
        step!("flush a filled store");
        flush_folder(folder)?;
        if let Some(above) = folder.parent() {
            flush_folder(above)?;
        }
        passed!("a filled store is on disk");
        step!("remove the mark of a filled store");
        let mark = folder.join(MARK);
        std::fs::remove_file(&mark).map_err(|e| Error::io(&mark, &e))?;
        passed!("the mark of a filled store is gone");
        // If this fails, the mark may come back with the power, and then a good
        // store is refused. Never the other way around.
        step!("flush the folder of a filled store");
        flush_folder(folder)
    }
}

/// Refuses a store that was never filled to the end. Before anything in it is
/// looked at.
pub(super) fn refuse_unfinished(folder: &Path) -> Result<()> {
    let mark = folder.join(MARK);
    match mark.try_exists() {
        Ok(false) => Ok(()),
        Ok(true) => Err(Error::Unfinished {
            folder: folder.display().to_string(),
        }),
        Err(e) => Err(Error::io(&mark, &e)),
    }
}

/// Marks a folder, if there never was a store in it. The mark is safely on disk
/// when this returns, so what comes after it can never be without it.
pub(super) fn begin(folder: &Path) -> Result<()> {
    refuse_unfinished(folder)?;
    if is_used(folder)? || folder.join("org.db").exists() {
        let why = format!("there is a store in {} already", folder.display());
        return Err(Error::refused(why));
    }
    let mark = folder.join(MARK);
    let about = |e| Error::io(&mark, &e);
    step!("mark a store that is being filled");
    let mut file = File::create_new(&mark).map_err(about)?;
    file.write_all(WHY.as_bytes()).map_err(about)?;
    file.sync_all().map_err(about)?;
    drop(file);
    step!("flush the mark of a store that is being filled");
    flush_folder(folder)?;
    passed!("a store is marked");
    Ok(())
}

/// What is in a folder. Nothing if there is none.
fn list(folder: &Path) -> Result<Vec<PathBuf>> {
    let about = |e| Error::io(folder, &e);
    let found = match std::fs::read_dir(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        found => found.map_err(about)?,
    };
    found.map(|one| Ok(one.map_err(about)?.path())).collect()
}

/// Every database in a store.
fn databases(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut all = vec![folder.join("org.db")];
    for inside in ["nodes", "logs"] {
        let files = list(&folder.join(inside))?;
        all.extend(
            files
                .into_iter()
                .filter(|f| f.extension().is_some_and(|e| e == "db")),
        );
    }
    Ok(all)
}

/// Hands over every file, and each folder after what is in it.
fn hand_over_all(folder: &Path) -> Result<()> {
    for one in list(folder)? {
        let about = std::fs::symlink_metadata(&one).map_err(|e| Error::io(&one, &e))?;
        // A link is a name in its folder, and what it leads to is not ours.
        if about.is_dir() {
            hand_over_all(&one)?;
        } else if about.is_file() {
            step!("hand over a filled file");
            hand_over(&one)?;
        }
    }
    step!("hand over a filled folder");
    hand_over(folder)
}
