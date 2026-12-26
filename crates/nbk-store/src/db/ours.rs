//! Nothing is opened on a disk that was gone.
//!
//! SQLite knows a file by the numbers of its disk and of the file, and everything
//! that has the same numbers in one program shares what it remembers of the file:
//! its locks, and the index of its log. A disk that was pulled out and is put back
//! has the same numbers on macOS, and its files too. By then another computer may
//! have changed them. Whoever opens one of them again, while anything from before is
//! still open, reads it with an index that is wrong, and may write what comes out
//! of that to the disk when it closes it. And the lock that keeps other programs
//! out went away with the disk.
//!
//! So a store that lost its disk opens nothing more. That is certain and not a
//! guess: the file with the lock is open from the start, and once its disk was gone
//! the system never answers about it again.

use crate::{Error, Result, hold};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

/// Folders that this program has for itself, each with the file that is its lock.
static OURS: Mutex<Vec<(PathBuf, Weak<File>)>> = Mutex::new(Vec::new());

/// Remembers a folder for as long as its lock is held.
pub(crate) fn remember(folder: &Path, lock: &Arc<File>) {
    let mut all = hold(&OURS);
    all.retain(|(_, lock)| lock.strong_count() > 0);
    all.push((folder.to_owned(), Arc::downgrade(lock)));
}

/// Whether a lock is still the file that is at this path.
#[cfg(unix)]
pub(crate) fn is_at(lock: &File, path: &Path) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let (mine, there) = (lock.metadata()?, path.metadata()?);
    Ok((mine.dev(), mine.ino()) == (there.dev(), there.ino()))
}

#[cfg(not(unix))]
pub(crate) fn is_at(_: &File, path: &Path) -> std::io::Result<bool> {
    path.metadata().map(|_| true)
}

/// An error if this file is in one of those folders, and its disk was gone.
pub(super) fn check(file: &Path) -> Result<()> {
    let found = {
        let all = hold(&OURS);
        let mut in_it = all.iter().filter(|(folder, _)| file.starts_with(folder));
        in_it.find_map(|(folder, lock)| Some((folder.join("lock"), lock.upgrade()?)))
    };
    let why = match found.map(|(path, lock)| is_at(&lock, &path)) {
        None | Some(Ok(true)) => return Ok(()),
        Some(Ok(false)) => "another disk or folder is in the place of the one it was on".into(),
        Some(Err(e)) => format!("the disk it was on is or was gone ({e})"),
    };
    let file = file.display().to_string();
    Err(Error::Disk { file, why })
}
