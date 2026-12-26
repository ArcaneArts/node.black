//! Whether the disk is still there.
//!
//! A cable is pulled, a share goes away, somebody ejects the wrong disk. Whatever
//! was open is then of no use any more, for good, also once the disk is back. So
//! nothing that is tried again can work, and somebody has to hear why.

use super::{Lock, Store};
use crate::types::DiskIs;
use std::io::{ErrorKind, Seek, SeekFrom, Write};

impl Lock {
    /// Really writes something, to the one file that is open from the start to the
    /// end and that nothing is kept in.
    fn write(&self) -> std::io::Result<()> {
        let mut file = &self.0;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(b"\n")?;
        file.sync_all()
    }

    /// Whether this is the file that is at this path.
    #[cfg(unix)]
    fn is_at(&self, path: &std::path::Path) -> std::io::Result<bool> {
        use std::os::unix::fs::MetadataExt;
        let (mine, there) = (self.0.metadata()?, path.metadata()?);
        Ok((mine.dev(), mine.ino()) == (there.dev(), there.ino()))
    }

    #[cfg(not(unix))]
    fn is_at(&self, path: &std::path::Path) -> std::io::Result<bool> {
        path.metadata().map(|_| true)
    }
}

impl Store {
    /// See [`Storage::disk`](crate::Storage::disk).
    pub(super) fn look_at_disk(&self) -> DiskIs {
        let wrote = self.lock.write();
        let same = self.lock.is_at(&self.folder.join("lock"));
        let why = match (&wrote, &same) {
            // A full disk is there, and says so itself.
            (Err(e), Ok(true)) if e.kind() == ErrorKind::StorageFull => return DiskIs::There,
            (Ok(()), Ok(true)) => return DiskIs::There,
            (Err(e), _) | (Ok(()), Err(e)) => e.to_string(),
            (Ok(()), Ok(false)) => "another folder is in its place".to_owned(),
        };
        // If it is still the very same file, opening it once more changes nothing.
        let other = !matches!(same, Ok(true));
        if other && self.folder.join("org.db").exists() {
            return DiskIs::Back;
        }
        let folder = self.folder.display();
        let why = format!("{folder}: {why}");
        DiskIs::Gone { why }
    }
}
