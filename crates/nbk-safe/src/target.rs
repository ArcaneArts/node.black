//! Where a backup is kept. This asks for little, so that a bucket can be a place
//! as well.

use crate::{Error, Result};
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

/// A place for files with names such as `states/one`. None is ever changed.
pub trait Target: Send + Sync {
    /// Keeps a file, all of it or nothing. It is safely there when this returns.
    fn put(&self, name: &str, bytes: &[u8]) -> Result<()>;
    /// The same, and one that has this name already stays as it is. Where nobody can
    /// tell, whoever writes last wins.
    fn put_new(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.put(name, bytes)
    }
    /// A part of a file. Shorter if the file ends before that, and never because a line
    /// broke.
    fn get(&self, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>>;
    /// Everything in a folder, also further down, in any order.
    fn list(&self, folder: &str) -> Result<Vec<Listed>>;
    /// Removes a file. It is no mistake if it is gone already.
    fn remove(&self, name: &str) -> Result<()>;
    /// Where this is, for people.
    fn place(&self) -> String;
    /// Whether this is somewhere else. Then every question takes a while, so more is
    /// read at once and several things are sent at the same time.
    ///
    /// A list may be an old one there: without what was just written, or with what was
    /// just removed. Only asking for a file by its name says for certain whether it is
    /// there.
    fn is_far(&self) -> bool {
        false
    }
}

/// A file in a [`Target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// Its name, with the folder.
    pub name: String,
    /// How long it is.
    pub bytes: u64,
    /// When it was put there, in milliseconds since 1970.
    pub at: i64,
}

/// A folder on this computer, on another disk or on a mounted share.
pub struct Folder {
    root: PathBuf,
    next: AtomicU64,
}

impl Folder {
    /// A backup in this folder. It may not be there yet.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            next: AtomicU64::new(0),
        }
    }

    /// Makes the folder, for whoever wants to begin a backup there.
    pub fn make(&self) -> Result<()> {
        std::fs::create_dir_all(&self.root).map_err(|e| Error::io(&self.root, &e))?;
        for folder in ["packs", "states", "damaged", "new"] {
            make_folder(&self.root.join(folder))?;
        }
        flush(&self.root)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}

fn make_folder(folder: &Path) -> Result<bool> {
    match std::fs::create_dir(folder) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(Error::io(folder, &e)),
    }
}

/// Makes sure the names in a folder survive losing power. Some shares cannot do
/// this for a folder, and Windows has no such thing. The files themselves are
/// flushed either way, and a name that got lost is a piece that is copied again.
fn flush(folder: &Path) -> Result<()> {
    if cfg!(unix) {
        match File::open(folder).and_then(|folder| folder.sync_all()) {
            Err(e) if !matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => {
                return Err(Error::io(folder, &e));
            }
            _ => {}
        }
    }
    Ok(())
}

impl Target for Folder {
    fn put(&self, name: &str, bytes: &[u8]) -> Result<()> {
        // Only [`Self::make`] makes the first folders. If they are gone, so is the
        // disk they were on.
        let path = self.path(name);
        let folder = path.parent().unwrap_or(&self.root);
        if name.matches('/').count() > 1 && make_folder(folder)? {
            flush(folder.parent().unwrap_or(&self.root))?;
        }
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let new = format!("new/{}-{number}", std::process::id());
        let new = self.path(&new);
        let write = || {
            let mut file = File::create(&new)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&new, &path)
        };
        if let Err(e) = write() {
            let _ = std::fs::remove_file(&new);
            return Err(Error::io(&path, &e));
        }
        flush(folder)
    }

    fn get(&self, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        let path = self.path(name);
        let read = || {
            let mut file = File::open(&path)?;
            file.seek(SeekFrom::Start(from))?;
            let mut out = Vec::with_capacity(bytes.min(16 << 20));
            file.take(bytes as u64).read_to_end(&mut out)?;
            Ok(out)
        };
        read().map_err(|e| Error::io(&path, &e))
    }

    fn list(&self, folder: &str) -> Result<Vec<Listed>> {
        let mut out = Vec::new();
        let mut folders = vec![folder.to_owned()];
        while let Some(folder) = folders.pop() {
            let path = self.path(&folder);
            let about = |e| Error::io(&path, &e);
            for one in std::fs::read_dir(&path).map_err(about)? {
                let one = one.map_err(about)?;
                // Names that are not ours, such as `.DS_Store`, are left alone.
                let Some(name) = one.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let name = format!("{folder}/{name}");
                let about = |e| Error::io(&self.path(&name), &e);
                let it = one.metadata().map_err(about)?;
                if it.is_dir() {
                    folders.push(name);
                    continue;
                }
                let at = it.modified().map_err(about)?.duration_since(UNIX_EPOCH);
                out.push(Listed {
                    name,
                    bytes: it.len(),
                    at: at.map_or(0, |at| at.as_millis() as i64),
                });
            }
        }
        Ok(out)
    }

    fn remove(&self, name: &str) -> Result<()> {
        let path = self.path(name);
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(&path, &e)),
            Err(_) => Ok(()),
            Ok(()) => flush(path.parent().unwrap_or(&self.root)),
        }
    }

    fn place(&self) -> String {
        self.root.display().to_string()
    }
}
