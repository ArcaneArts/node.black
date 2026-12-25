//! The disk underneath. Blobs go through [`Disk`], so tests can swap in one
//! that loses whatever was not flushed.

use crate::{Error, Result};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// What blobs need from a disk.
pub(crate) trait Disk: Send + Sync {
    /// Makes a folder, unless it is there.
    fn make_folder(&self, folder: &Path) -> io::Result<()>;
    /// Makes a file that must not exist yet.
    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>>;
    /// Opens a file to read it, starting after so many bytes.
    fn open(&self, file: &Path, from: u64) -> io::Result<Box<dyn Read + Send>>;
    /// Gives a file a new name, in place of any file that had it.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Removes a file.
    fn remove(&self, file: &Path) -> io::Result<()>;
    /// The names of the files in a folder, in any order.
    fn list(&self, folder: &Path) -> io::Result<Vec<String>>;
    /// How many bytes are in a file.
    fn size(&self, file: &Path) -> io::Result<u64>;
    /// Makes sure the names in a folder survive losing power: files that were
    /// just made, renamed or removed.
    fn flush_folder(&self, folder: &Path) -> io::Result<()>;
}

/// A file being written.
pub(crate) trait NewFile: Write + Send {
    /// Makes sure what was written survives losing power.
    fn flush_to_disk(&mut self) -> io::Result<()>;
}

/// The computer's own disk.
///
/// On macOS and iOS `sync_all` asks the disk to empty its own cache
/// (`F_FULLFSYNC`), for a folder as for a file. Windows cannot flush a folder,
/// and NTFS keeps a journal of names, so there is nothing to do there.
pub(crate) struct ThisDisk;

impl Disk for ThisDisk {
    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        match std::fs::create_dir(folder) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            made => made,
        }
    }

    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>> {
        Ok(Box::new(File::create_new(file)?))
    }

    fn open(&self, file: &Path, from: u64) -> io::Result<Box<dyn Read + Send>> {
        let mut file = File::open(file)?;
        file.seek(SeekFrom::Start(from))?;
        Ok(Box::new(file))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    fn remove(&self, file: &Path) -> io::Result<()> {
        std::fs::remove_file(file)
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<String>> {
        let names = std::fs::read_dir(folder)?;
        // A name that is not Unicode cannot be one of ours.
        names
            .filter_map(|entry| entry.map(|e| e.file_name().into_string().ok()).transpose())
            .collect()
    }

    fn size(&self, file: &Path) -> io::Result<u64> {
        Ok(std::fs::metadata(file)?.len())
    }

    fn flush_folder(&self, folder: &Path) -> io::Result<()> {
        if broken!("does not flush at all") {
            return Ok(());
        }
        if cfg!(unix) && !broken!("flushes only the ordinary way") {
            File::open(folder)?.sync_all()?;
        }
        Ok(())
    }
}

impl NewFile for File {
    fn flush_to_disk(&mut self) -> io::Result<()> {
        if broken!("does not flush at all") {
            return Ok(());
        }
        if broken!("flushes only the ordinary way") {
            return self.flush();
        }
        self.sync_all()
    }
}

/// See [`Disk::flush_folder`].
pub(crate) fn flush_folder(folder: &Path) -> Result<()> {
    let flushed = ThisDisk.flush_folder(folder);
    flushed.map_err(|e| Error::io(folder, &e))
}
