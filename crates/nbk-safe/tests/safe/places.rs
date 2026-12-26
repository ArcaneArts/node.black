//! Places that fail when a test wants them to.

use nbk_safe::{Backup, Error, Folder, Listed, Result, Target};
use nbk_store::Key;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

pub const NOW: i64 = 1_798_000_000_000;
pub const HOUR: i64 = 3_600_000;

/// A folder for a backup, and what its owner remembers.
pub struct Place {
    pub home: tempfile::TempDir,
}

impl Place {
    pub fn new() -> Self {
        let home = tempfile::tempdir().unwrap();
        Folder::new(&home.path().join("backup")).make().unwrap();
        Self { home }
    }

    pub fn path(&self) -> PathBuf {
        self.home.path().join("backup")
    }

    pub fn target(&self) -> Box<dyn Target> {
        Box::new(Folder::new(&self.path()))
    }

    pub fn open(&self, key: &Key) -> Backup {
        Backup::begin(self.target(), key, &self.home.path().join("remembered")).unwrap()
    }

    /// The same as if this was another computer.
    pub fn open_elsewhere(&self, key: &Key) -> Backup {
        Backup::open(self.target(), key, None).unwrap()
    }

    /// All files in the backup, by name.
    pub fn files(&self, folder: &str) -> Vec<PathBuf> {
        let listed = self.target().list(folder).unwrap();
        let mut all: Vec<_> = listed
            .into_iter()
            .map(|it| self.path().join(it.name))
            .collect();
        all.sort();
        all
    }
}

/// Counts what is asked of a place, and fails from one point on, as if the
/// program had died there or the disk was pulled out.
#[derive(Clone)]
pub struct Failing {
    of: Arc<Folder>,
    /// What can still be done before it fails. Below zero, it never does.
    left: Arc<AtomicI64>,
    pub done: Arc<AtomicU64>,
    /// Whether the last thing still happens, and only nobody hears of it.
    happens: bool,
}

impl Failing {
    pub fn new(folder: &Path, after: i64, happens: bool) -> Self {
        Self {
            of: Arc::new(Folder::new(folder)),
            left: Arc::new(AtomicI64::new(after)),
            done: Arc::default(),
            happens,
        }
    }

    fn act<T>(&self, act: impl FnOnce() -> Result<T>) -> Result<T> {
        self.done.fetch_add(1, Ordering::Relaxed);
        let pulled = || Error::Disk {
            file: "the backup".into(),
            why: "the disk was pulled out".into(),
        };
        match self.left.load(Ordering::Relaxed) {
            0 => Err(pulled()),
            1 => {
                self.left.store(0, Ordering::Relaxed);
                if self.happens {
                    act()?;
                }
                Err(pulled())
            }
            left => {
                self.left.store(left - 1, Ordering::Relaxed);
                act()
            }
        }
    }
}

impl Target for Failing {
    fn put(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.act(|| self.of.put(name, bytes))
    }
    fn get(&self, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        self.act(|| self.of.get(name, from, bytes))
    }
    fn list(&self, folder: &str) -> Result<Vec<Listed>> {
        self.act(|| self.of.list(folder))
    }
    fn remove(&self, name: &str) -> Result<()> {
        self.act(|| self.of.remove(name))
    }
    fn place(&self) -> String {
        self.of.place()
    }
}

/// A place that is not there for one single write, and is before and after it.
#[derive(Clone)]
pub struct Blinking {
    of: Arc<Folder>,
    left: Arc<AtomicI64>,
}

impl Blinking {
    /// The write with this number fails.
    pub fn new(folder: &Path, nth: i64) -> Self {
        Self {
            of: Arc::new(Folder::new(folder)),
            left: Arc::new(AtomicI64::new(nth)),
        }
    }

    pub fn blinked(&self) -> bool {
        self.left.load(Ordering::Relaxed) < 0
    }
}

impl Target for Blinking {
    fn put(&self, name: &str, bytes: &[u8]) -> Result<()> {
        // Not `backup.json`, or it would not begin at all.
        if name.starts_with("packs/") && self.left.fetch_sub(1, Ordering::Relaxed) == 0 {
            return Err(Error::Missing { what: name.into() });
        }
        self.of.put(name, bytes)
    }
    fn get(&self, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        self.of.get(name, from, bytes)
    }
    fn list(&self, folder: &str) -> Result<Vec<Listed>> {
        self.of.list(folder)
    }
    fn remove(&self, name: &str) -> Result<()> {
        self.of.remove(name)
    }
    fn place(&self) -> String {
        self.of.place()
    }
}
