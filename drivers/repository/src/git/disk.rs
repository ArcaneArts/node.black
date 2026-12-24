//! Making sure that what we confirm survives losing power.
//!
//! Git flushes the files it writes, because we tell it to. It does not flush
//! the folders those files are in, and a file without its name is gone. So we
//! do that part.

use super::{Error, Result};
use std::collections::BTreeSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// Flushes a file or a folder. On macOS this empties the disk's own cache too.
pub(super) fn flush(path: &Path) -> Result<()> {
    if path.is_dir() && !cfg!(unix) {
        return Ok(());
    }
    let flushed = File::open(path).and_then(|file| file.sync_all());
    flushed.map_err(|e| Error::disk(path, &e))
}

/// Flushes the folders that hold these files, and the folders above those, up
/// to `top`. A folder that is not there any more has nothing to flush.
pub(super) fn flush_names(top: &Path, files: impl Iterator<Item = PathBuf>) -> Result<()> {
    let mut folders = BTreeSet::new();
    for file in files {
        let above = file.ancestors().skip(1);
        folders.extend(above.take_while(|f| f.starts_with(top)).map(Path::to_owned));
    }
    // The deepest first, so that no name leads to something unfinished.
    for folder in folders.iter().rev() {
        match flush(folder) {
            Err(_) if !folder.exists() => {}
            flushed => flushed?,
        }
    }
    Ok(())
}

/// Moves a file, unless something with that name is there already. Only for
/// objects, where the same name means the same contents.
pub(super) fn place(from: &Path, to: &Path) -> Result<()> {
    if to.exists() {
        // Someone may have written it just now, and not flushed it yet.
        return flush(to);
    }
    std::fs::rename(from, to).map_err(|e| Error::disk(to, &e))
}

/// Makes a folder, unless it is there.
pub(super) fn make_folder(folder: &Path) -> Result<()> {
    match std::fs::create_dir(folder) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(Error::disk(folder, &e)),
        _ => Ok(()),
    }
}
