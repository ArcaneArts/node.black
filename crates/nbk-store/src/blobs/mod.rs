//! File contents and attachments, each stored once under the hash of its bytes.
//!
//! Streamed in and out, never whole in memory. Not encrypted yet, which is
//! settled for later. Nothing outside this folder knows that blobs are files,
//! so a bucket can take their place.

mod hash;
mod held;
mod reader;

pub(crate) use hash::Hash;
pub use held::Held;

use crate::disk::{Disk, NewFile};
use crate::hold;
use crate::types::{Cleaned, Lies};
use crate::{Error, Result};
use held::Holds;
use nbk_driver::Blob;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// How much of a blob is in memory at once.
const PART: usize = 128 * 1024;

/// All blobs, in up to 256 folders named after the first two letters of the hash.
/// Each is made with the first blob in it.
pub(crate) struct Blobs {
    disk: Arc<dyn Disk>,
    folder: PathBuf,
    holds: Arc<Holds>,
    next: AtomicU64,
    /// Folders that are there, and whose names survive losing power.
    folders: Mutex<HashSet<String>>,
    /// Only for a store that is broken on purpose: blobs that were promised and
    /// are not in place yet.
    #[cfg(test)]
    late: std::sync::Mutex<Vec<(PathBuf, PathBuf)>>,
}

impl Blobs {
    /// Opens the folder of blobs, and makes it if this is the first time. Only
    /// one program may have it open, because half-written files are thrown
    /// away here.
    pub fn open(disk: Arc<dyn Disk>, folder: &Path) -> Result<Self> {
        let blobs = Self {
            disk,
            folder: folder.to_owned(),
            holds: Arc::default(),
            next: AtomicU64::new(0),
            folders: Mutex::default(),
            #[cfg(test)]
            late: std::sync::Mutex::default(),
        };
        let unfinished = blobs.unfinished();
        for one in [folder, &unfinished] {
            step!("make a folder for blobs");
            let made = blobs.disk.make_folder(one);
            made.map_err(|e| Error::io(one, &e))?;
        }
        // Every time, not only when something was made. The program may have
        // died last time between making a folder and flushing it.
        blobs.flush(folder)?;
        blobs.flush(folder.parent().unwrap_or(Path::new(".")))?;
        hold(&blobs.folders).extend(blobs.list(folder)?);

        for name in blobs.list(&unfinished)? {
            step!("throw away a half-written blob");
            blobs.remove_file(&unfinished.join(name))?;
        }
        Ok(blobs)
    }

    /// Stores what comes out of `from`. When this returns, the blob is in place
    /// and safe from losing power, so a database may mention it.
    pub fn put(&self, label: &str, from: &mut dyn Read) -> Result<Held> {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let file = self.unfinished().join(number.to_string());
        let put = self.put_through(&file, label, from);
        if put.is_err() {
            // Whatever is left goes when the folder is next opened.
            let _ = self.disk.remove(&file);
        }
        put
    }

    /// A mark for bytes that are somewhere else and that nobody has read. The
    /// same `what` always gets the same one, and no real blob ever has it.
    pub fn mark(&self, label: &str, what: &str, bytes: u64) -> Held {
        let mut hasher = Sha256::new();
        // Whoever has a file with these very words in it does not have this mark,
        // because the length goes in as well.
        hasher.update(b"node.black: contents that are somewhere else\0");
        hasher.update(bytes.to_le_bytes());
        hasher.update(what.as_bytes());
        let hash = Hash::from(hasher);
        let id = hash.to_string();
        Held::new(Blob { id, bytes }, label, self.holds.take(hash)).lying(Lies::Unread)
    }

    fn put_through(&self, file: &Path, label: &str, from: &mut dyn Read) -> Result<Held> {
        let about = |e: std::io::Error| Error::io(file, &e);
        step!("make a file for a blob");
        let mut to = self.disk.create(file).map_err(about)?;
        let (hash, bytes) = copy(from, &mut *to).map_err(|e| e.about(file))?;
        step!("flush a blob");
        to.flush_to_disk().map_err(about)?;
        drop(to);

        // Held from before it has its name, so cleaning up cannot take it.
        let hold_on = self.holds.take(hash);
        let place = self.place(hash);
        self.make_folder(&hash.to_string()[..2])?;
        #[cfg(test)]
        if broken!("mentions a blob before it is in place") {
            for (file, place) in hold(&self.late).drain(..) {
                self.disk.rename(&file, &place).map_err(about)?;
            }
            hold(&self.late).push((file.to_owned(), place));
            let id = hash.to_string();
            return Ok(Held::new(Blob { id, bytes }, label, hold_on));
        }
        // Even if there is a file already. It has the same bytes, unless it was
        // damaged, and its name may not have been flushed yet.
        step!("put a blob in place");
        let placed = self.disk.rename(file, &place);
        placed.map_err(|e| Error::io(&place, &e))?;
        passed!("a blob is in place");
        self.flush(&self.folder.join(&hash.to_string()[..2]))?;
        passed!("a blob is safe");
        let id = hash.to_string();
        Ok(Held::new(Blob { id, bytes }, label, hold_on))
    }

    /// Makes one of the folders, unless it is there. Its name is flushed before
    /// anyone else may rely on it, so whoever comes second waits for that.
    fn make_folder(&self, name: &str) -> Result<()> {
        let mut folders = hold(&self.folders);
        if !folders.contains(name) {
            let folder = self.folder.join(name);
            step!("make a folder for blobs");
            let made = self.disk.make_folder(&folder);
            made.map_err(|e| Error::io(&folder, &e))?;
            passed!("a folder for blobs is made");
            self.flush(&self.folder)?;
            folders.insert(name.to_owned());
        }
        Ok(())
    }

    /// Reads a blob from the start. If the bytes turn out not to match the
    /// hash, the last read fails, so damage is never taken for the real thing.
    pub fn read(&self, hash: Hash) -> Result<Box<dyn Read + Send>> {
        Ok(Box::new(reader::Checked::new(self.open_at(hash, 0)?, hash)))
    }

    /// Reads a blob from somewhere in the middle, for video and downloads that
    /// go on. The hash is about the whole blob, so this cannot check it.
    pub fn read_from(&self, hash: Hash, from: u64) -> Result<Box<dyn Read + Send>> {
        match from {
            0 => self.read(hash),
            _ => self.open_at(hash, from),
        }
    }

    /// How many bytes it has.
    pub fn size(&self, hash: Hash) -> Result<u64> {
        let place = self.place(hash);
        let found = std::fs::metadata(&place).map_err(|e| Error::io(&place, &e))?;
        Ok(found.len())
    }

    fn open_at(&self, hash: Hash, from: u64) -> Result<Box<dyn Read + Send>> {
        let place = self.place(hash);
        let opened = self.disk.open(&place, from);
        opened.map_err(|e| Error::io(&place, &e))
    }

    /// Removes every blob that is not held and that `mentioned` says no to.
    ///
    /// The question is asked while nobody can start to hold the blob. A change
    /// that mentions one holds it until it is saved and everybody knows. So
    /// either the hold is seen here, or the answer is yes.
    pub fn clean_up(&self, mentioned: impl Fn(Hash) -> Result<bool>) -> Result<Cleaned> {
        let mut cleaned = Cleaned::default();
        let mut starts: Vec<String> = hold(&self.folders).iter().cloned().collect();
        starts.sort_unstable();
        // The one for half-written files has a longer name.
        for start in starts.into_iter().filter(|start| start.len() == 2) {
            let folder = self.folder.join(&start);
            for name in self.list(&folder)? {
                // Anything else in here is not ours to remove.
                let Ok(hash) = format!("{start}{name}").parse::<Hash>() else {
                    continue;
                };
                if mentioned(hash)? {
                    continue;
                }
                passed!("a blob is mentioned nowhere");
                let removed = self.holds.unless_held(hash, || -> Result<Option<u64>> {
                    if mentioned(hash)? {
                        return Ok(None);
                    }
                    let file = folder.join(&name);
                    let bytes = self.disk.size(&file).map_err(|e| Error::io(&file, &e))?;
                    step!("remove a blob");
                    self.remove_file(&file)?;
                    passed!("a blob is removed");
                    Ok(Some(bytes))
                });
                if let Some(bytes) = removed.transpose()?.flatten() {
                    cleaned.blobs += 1;
                    cleaned.bytes += bytes;
                }
            }
        }
        Ok(cleaned)
    }

    /// Where a blob is, or would be.
    fn place(&self, hash: Hash) -> PathBuf {
        let name = hash.to_string();
        self.folder.join(&name[..2]).join(&name[2..])
    }

    fn unfinished(&self) -> PathBuf {
        self.folder.join("new")
    }

    /// Every blob whose name begins with this byte, in any order.
    pub fn starting_with(&self, start: u8) -> Result<Vec<Hash>> {
        let start = format!("{start:02x}");
        if !hold(&self.folders).contains(&start) {
            return Ok(Vec::new());
        }
        let names = self.list(&self.folder.join(&start))?;
        let blobs = names.iter().map(|rest| format!("{start}{rest}").parse());
        // Anything else in there is not ours.
        Ok(blobs.flatten().collect())
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>> {
        let names = self.disk.list(folder);
        names.map_err(|e| Error::io(folder, &e))
    }

    fn remove_file(&self, file: &Path) -> Result<()> {
        self.disk.remove(file).map_err(|e| Error::io(file, &e))
    }

    fn flush(&self, folder: &Path) -> Result<()> {
        step!("flush a folder of blobs");
        let flushed = self.disk.flush_folder(folder);
        flushed.map_err(|e| Error::io(folder, &e))
    }
}

/// Copies a stream to a file, and works out its hash and length on the way.
fn copy(from: &mut dyn Read, to: &mut dyn NewFile) -> Result<(Hash, u64)> {
    let mut hasher = Sha256::new();
    let mut part = vec![0; PART];
    let mut bytes = 0;
    loop {
        let read = match from.read(&mut part) {
            Ok(0) => return Ok((Hash::from(hasher), bytes)),
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::Source { why: e.to_string() }),
        };
        step!("write part of a blob");
        to.write_all(&part[..read])
            .map_err(|e| Error::io(Path::new(""), &e))?;
        hasher.update(&part[..read]);
        bytes += read as u64;
    }
}
