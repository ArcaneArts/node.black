//! The disk underneath.

use crate::{Error, Result};
use std::path::Path;

/// Makes sure the names in a folder survive losing power: files that were just
/// made, renamed or removed.
///
/// On macOS and iOS `sync_all` asks the disk to empty its own cache
/// (`F_FULLFSYNC`), for a folder as for a file. Windows cannot flush a folder,
/// and NTFS keeps a journal of names, so there is nothing to do there.
pub(crate) fn flush_folder(folder: &Path) -> Result<()> {
    if cfg!(unix) {
        let flushed = std::fs::File::open(folder).and_then(|f| f.sync_all());
        flushed.map_err(|e| Error::io(folder, &e))?;
    }
    Ok(())
}
