//! The disk underneath. Blobs go through [`Disk`], so tests can swap in one
//! that loses whatever was not flushed.

use crate::{Error, Result};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;

/// When something that was written is flushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flush {
    /// Before anybody hears that it is saved. The rule for every store that is
    /// in use.
    Always,
    /// Never, until all of it is flushed at once. Only for a new store that is
    /// being filled, which nobody can open before that has happened. See
    /// [`Store::open_to_fill`](crate::Store::open_to_fill).
    AtTheEnd,
}

impl Flush {
    /// Flushes the names in a folder. See [`Disk::flush_folder`].
    pub fn folder(self, folder: &Path) -> Result<()> {
        match self {
            Self::Always => flush_folder(folder),
            Self::AtTheEnd => Ok(()),
        }
    }

    /// Flushes a file.
    pub fn file(self, file: &File) -> io::Result<()> {
        match self {
            Self::Always => file.sync_all(),
            Self::AtTheEnd => Ok(()),
        }
    }

    /// The disk for blobs.
    pub fn disk(self) -> Arc<dyn Disk> {
        match self {
            Self::Always => Arc::new(ThisDisk),
            Self::AtTheEnd => Arc::new(LaterDisk),
        }
    }
}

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

/// The same disk, for a store that is flushed at the end.
struct LaterDisk;

/// A file on it.
struct Later(Box<dyn NewFile>);

impl Disk for LaterDisk {
    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        ThisDisk.make_folder(folder)
    }
    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>> {
        Ok(Box::new(Later(ThisDisk.create(file)?)))
    }
    fn open(&self, file: &Path, from: u64) -> io::Result<Box<dyn Read + Send>> {
        ThisDisk.open(file, from)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        ThisDisk.rename(from, to)
    }
    fn remove(&self, file: &Path) -> io::Result<()> {
        ThisDisk.remove(file)
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<String>> {
        ThisDisk.list(folder)
    }
    fn size(&self, file: &Path) -> io::Result<u64> {
        ThisDisk.size(file)
    }
    fn flush_folder(&self, _: &Path) -> io::Result<()> {
        Ok(())
    }
}

impl Write for Later {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl NewFile for Later {
    fn flush_to_disk(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Flushes everything below a folder, and the folder itself. For a lot of files
/// at once: a full flush for each would take hours with millions of them.
///
/// - Linux has one call for a whole file system. It reports errors since 5.8.
/// - On Apple's systems an ordinary flush leaves things in the cache of the
///   drive. One full flush of anything empties that, whoever wrote it:
///   `F_FULLFSYNC` "asks the drive to flush all buffered data"
///   (`man 2 fcntl`). So everything is handed over first, and one follows.
/// - Everywhere else each file is flushed by itself.
pub(crate) fn flush_all(folder: &Path) -> Result<()> {
    step!("hand over everything below a folder");
    #[cfg(target_os = "linux")]
    {
        let about = |e| Error::io(folder, &e);
        let open = File::open(folder).map_err(about)?;
        rustix::fs::syncfs(&open).map_err(|e| about(e.into()))?;
    }
    #[cfg(not(target_os = "linux"))]
    hand_over_all(folder)?;
    passed!("everything below a folder is handed over");
    step!("flush everything below a folder");
    flush_folder(folder)
}

/// Hands over every file, and each folder after what is in it.
#[cfg(not(target_os = "linux"))]
fn hand_over_all(folder: &Path) -> Result<()> {
    let about = |e| Error::io(folder, &e);
    for one in std::fs::read_dir(folder).map_err(about)? {
        let one = one.map_err(about)?;
        let kind = one.file_type().map_err(about)?;
        // A link is a name in its folder, and what it leads to is not ours.
        if kind.is_dir() {
            hand_over_all(&one.path())?;
        } else if kind.is_file() {
            hand_over(&one.path())?;
        }
    }
    hand_over(folder)
}

#[cfg(not(target_os = "linux"))]
fn hand_over(path: &Path) -> Result<()> {
    let about = |e| Error::io(path, &e);
    // Windows only flushes what was opened to write, and no folders.
    if cfg!(windows) && path.is_dir() {
        return Ok(());
    }
    let mut how = File::options();
    let file = how.read(true).write(cfg!(windows)).open(path);
    let file = file.map_err(about)?;
    #[cfg(target_vendor = "apple")]
    let handed = rustix::fs::fsync(&file).map_err(io::Error::from);
    #[cfg(not(target_vendor = "apple"))]
    let handed = file.sync_all();
    handed.map_err(about)
}

/// Makes a folder, and each above it that is not there. The name of every one
/// that was made is flushed, or all that is ever put in it could be gone after
/// losing power.
pub(crate) fn make_folders(folder: &Path) -> Result<()> {
    match (std::fs::create_dir(folder), folder.parent()) {
        (Ok(()), Some(above)) => flush_new(above).inspect_err(|_| {
            // Or the next try would find it, and take it for safe.
            let _ = std::fs::remove_dir(folder);
        }),
        (Err(e), Some(above)) if e.kind() == io::ErrorKind::NotFound => {
            make_folders(above)?;
            make_folders(folder)
        }
        (Err(_), _) if folder.is_dir() => Ok(()),
        (made, _) => made.map_err(|e| Error::io(folder, &e)),
    }
}

fn flush_new(above: &Path) -> Result<()> {
    step!("flush the name of a new folder");
    flush_folder(above)
}

/// See [`Disk::flush_folder`].
pub(crate) fn flush_folder(folder: &Path) -> Result<()> {
    let flushed = ThisDisk.flush_folder(folder);
    flushed.map_err(|e| Error::io(folder, &e))
}
