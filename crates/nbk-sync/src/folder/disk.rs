//! The disk of this device, as far as folders need it.
//!
//! Nothing here replaces or removes anything that was not looked at first. A new
//! file never takes the place of one that somebody just made, and two files
//! change places in one step.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// What a device needs from its disk. A test brings one that fails.
pub trait Disk: Send + Sync {
    /// What is at a path, without following links. `None` if there is nothing.
    fn look(&self, path: &Path) -> io::Result<Option<Seen>>;
    /// Everything in a folder, in any order.
    fn list(&self, folder: &Path) -> io::Result<Vec<(OsString, Seen)>>;
    /// Opens a file, and says what it was at that moment.
    fn open(&self, file: &Path) -> io::Result<(Box<dyn Source>, Seen)>;
    /// Makes a folder that must not be there yet.
    fn make_folder(&self, folder: &Path) -> io::Result<()>;
    /// Makes a file that must not be there yet.
    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>>;
    /// Copies a file to one that is not there yet, without using more room if the
    /// disk can do that.
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// The same, and only if the two share their bytes until one of them changes, so
    /// that it takes no time and no room. [`Unsupported`](io::ErrorKind::Unsupported) if
    /// this disk cannot do that, or the two are on different ones.
    fn share(&self, _from: &Path, _to: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    /// Gives something another name. An error if there is something with that name
    /// already.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Lets two files change places in one step.
    /// [`Unsupported`](io::ErrorKind::Unsupported) if this disk cannot do that.
    fn swap(&self, one: &Path, other: &Path) -> io::Result<()>;
    /// Removes a file.
    fn remove_file(&self, file: &Path) -> io::Result<()>;
    /// Removes a folder that is empty.
    fn remove_folder(&self, folder: &Path) -> io::Result<()>;
    /// Sets when a file was last changed, and who may use it, like another one.
    fn dress(&self, file: &Path, changed: Option<i64>, like: Option<&Path>) -> io::Result<()>;
    /// Makes sure that the contents of a file survive losing power.
    fn flush(&self, file: &Path) -> io::Result<()>;
}

/// A file to read from.
pub trait Source: Read + Seek + Send {
    /// What the open file is now.
    fn look(&self) -> io::Result<Seen>;
}

/// A file being written.
pub trait NewFile: Write + Send {}
impl NewFile for File {}

/// What there is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Seen {
    /// What it is.
    pub is: Shape,
    /// How big it is.
    pub bytes: u64,
    /// When its contents last changed, in nanoseconds since 1970. Programs can
    /// set this to anything.
    pub changed: i64,
    /// When anything about it last changed. Programs cannot set this. Changes when
    /// it is renamed. 0 where the system does not tell.
    pub touched: i64,
    /// The number of the file on its disk, which stays when it is renamed. 0
    /// where the system does not tell.
    pub file: u64,
    /// The disk it is on.
    #[serde(skip)]
    pub disk: u64,
    /// The name is there and the contents are in a cloud. Reading it would bring
    /// them down.
    #[serde(default)]
    pub away: bool,
}

/// What kind of thing is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    /// An ordinary file.
    File,
    /// A folder.
    Folder,
    /// A link to somewhere else. Never followed.
    Link,
    /// A socket, a device or something else that has no contents.
    Other,
}

impl Seen {
    /// Whether this is the same file, and nobody wrote to it. Not whether it was
    /// renamed.
    pub fn same_contents(&self, other: &Self) -> bool {
        self.is == other.is
            && self.bytes == other.bytes
            && self.changed == other.changed
            && self.file == other.file
    }

    /// Whether nothing at all happened to it.
    pub fn untouched(&self, other: &Self) -> bool {
        self.same_contents(other) && self.touched == other.touched
    }
}

/// The disk of this computer.
pub struct ThisDisk;

#[cfg(unix)]
fn seen(meta: &fs::Metadata) -> Seen {
    use std::os::unix::fs::MetadataExt;
    let nanos = |seconds: i64, nanos: i64| seconds.saturating_mul(1_000_000_000) + nanos;
    Seen {
        is: shape(meta),
        bytes: if meta.is_file() { meta.len() } else { 0 },
        changed: nanos(meta.mtime(), meta.mtime_nsec()),
        touched: nanos(meta.ctime(), meta.ctime_nsec()),
        file: meta.ino(),
        disk: meta.dev(),
        away: is_away(meta),
    }
}

/// iCloud and other clouds leave files that are only a name.
#[cfg(target_os = "macos")]
fn is_away(meta: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const SF_DATALESS: u32 = 0x4000_0000;
    meta.st_flags() & SF_DATALESS != 0
}

#[cfg(all(unix, not(target_os = "macos")))]
fn is_away(_: &fs::Metadata) -> bool {
    false
}

#[cfg(not(unix))]
fn seen(meta: &fs::Metadata) -> Seen {
    let changed = meta.modified().ok();
    let changed = changed.and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok());
    Seen {
        is: shape(meta),
        bytes: if meta.is_file() { meta.len() } else { 0 },
        changed: changed.map_or(0, |since| since.as_nanos() as i64),
        touched: 0,
        file: 0,
        disk: 0,
        away: false,
    }
}

fn shape(meta: &fs::Metadata) -> Shape {
    let kind = meta.file_type();
    if kind.is_symlink() {
        Shape::Link
    } else if kind.is_dir() {
        Shape::Folder
    } else if kind.is_file() {
        Shape::File
    } else {
        Shape::Other
    }
}

impl Source for File {
    fn look(&self) -> io::Result<Seen> {
        self.metadata().map(|meta| seen(&meta))
    }
}

/// Turns "there is nothing" into an answer.
fn there<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(e) => match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => Ok(None),
            _ => Err(e),
        },
    }
}

impl Disk for ThisDisk {
    fn look(&self, path: &Path) -> io::Result<Option<Seen>> {
        Ok(there(fs::symlink_metadata(path))?.map(|meta| seen(&meta)))
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<(OsString, Seen)>> {
        let mut out = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            // Something can go while we look.
            if let Some(meta) = there(entry.metadata())? {
                out.push((entry.file_name(), seen(&meta)));
            }
        }
        Ok(out)
    }

    fn open(&self, file: &Path) -> io::Result<(Box<dyn Source>, Seen)> {
        let open = File::open(file)?;
        let seen = Source::look(&open)?;
        Ok((Box::new(open), seen))
    }

    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir(folder)
    }

    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>> {
        Ok(Box::new(File::create_new(file)?))
    }

    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        // On a Mac this only notes that the two are the same until one changes.
        fs::copy(from, to).map(|_| ())
    }

    #[cfg(target_vendor = "apple")]
    fn share(&self, from: &Path, to: &Path) -> io::Result<()> {
        use rustix::fs::{CWD, CloneFlags, fclonefileat};
        match fclonefileat(File::open(from)?, CWD, to, CloneFlags::empty()) {
            Err(e) if cannot(e) || e == rustix::io::Errno::XDEV => {
                Err(io::ErrorKind::Unsupported.into())
            }
            done => Ok(done?),
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        rename_new(from, to)
    }

    fn swap(&self, one: &Path, other: &Path) -> io::Result<()> {
        swap(one, other)
    }

    fn remove_file(&self, file: &Path) -> io::Result<()> {
        fs::remove_file(file)
    }

    fn remove_folder(&self, folder: &Path) -> io::Result<()> {
        fs::remove_dir(folder)
    }

    fn dress(&self, file: &Path, changed: Option<i64>, like: Option<&Path>) -> io::Result<()> {
        if let Some(like) = like {
            fs::set_permissions(file, fs::symlink_metadata(like)?.permissions())?;
        }
        if let Some(changed) = changed.and_then(|at| u64::try_from(at).ok()) {
            let at = SystemTime::UNIX_EPOCH + Duration::from_millis(changed);
            File::options().write(true).open(file)?.set_modified(at)?;
        }
        Ok(())
    }

    fn flush(&self, file: &Path) -> io::Result<()> {
        if cfg!(test) {
            // The system keeps running when a test ends the program.
            return Ok(());
        }
        File::open(file)?.sync_all()
    }
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // This disk does not know how, such as one shared over the network.
        Err(e) if cannot(e) => rename_after_looking(from, to),
        done => Ok(done?),
    }
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn swap(one: &Path, other: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    match renameat_with(CWD, one, CWD, other, RenameFlags::EXCHANGE) {
        Err(e) if cannot(e) => Err(io::ErrorKind::Unsupported.into()),
        done => Ok(done?),
    }
}

#[cfg(any(target_vendor = "apple", target_os = "linux", target_os = "android"))]
fn cannot(e: rustix::io::Errno) -> bool {
    use rustix::io::Errno;
    [Errno::INVAL, Errno::NOSYS, Errno::NOTSUP, Errno::OPNOTSUPP].contains(&e)
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    rename_after_looking(from, to)
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux", target_os = "android")))]
fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The next best thing. Somebody could make a file in between, but only within a
/// few microseconds.
fn rename_after_looking(from: &Path, to: &Path) -> io::Result<()> {
    if there(fs::symlink_metadata(to))?.is_some() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    fs::rename(from, to)
}
