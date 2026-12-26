//! File contents and attachments, each stored once under the hash of its bytes.
//!
//! Streamed in and out, never whole in memory. Sealed with the key of the
//! organization, unless it is an older one that was not switched over yet: see
//! [`sealed`]. Nothing outside this folder knows that blobs are files, so a bucket
//! can take their place.

mod hash;
mod held;
mod reader;
mod sealed;
mod writer;

pub(crate) use hash::Hash;
pub use held::Held;
pub(crate) use sealed::Seals;
pub use writer::{NewBlob, NewBlobs};

use crate::disk::{Disk, OnDisk};
use crate::hold;
use crate::types::{Cleaned, Lies, Sealed};
use crate::{Error, Result};
use held::Holds;
use nbk_driver::Blob;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use writer::copy;

/// How much of a blob is in memory at once.
const PART: usize = 128 * 1024;

/// All blobs, in up to 256 folders named after the first two letters of their name.
/// Each is made with the first blob in it.
///
/// A file that is not sealed is named after its hash. Both can be there next to
/// each other while an organization is switched over.
pub(crate) struct Blobs {
    disk: Arc<dyn Disk>,
    folder: PathBuf,
    /// Once this is there, every new file is sealed.
    seals: OnceLock<Seals>,
    /// Files being written that are not going to be sealed, because they were begun
    /// before that.
    open_ones: Mutex<usize>,
    holds: Arc<Holds>,
    next: AtomicU64,
    /// Folders that are there, and whose names survive losing power.
    folders: Mutex<HashSet<String>>,
    /// Only for a store that is broken on purpose: blobs that were promised and
    /// are not in place yet.
    #[cfg(test)]
    late: std::sync::Mutex<Vec<(PathBuf, PathBuf)>>,
}

/// A file that is being written and will not be sealed.
struct OpenOne<'a>(&'a Mutex<usize>);

impl Drop for OpenOne<'_> {
    fn drop(&mut self) {
        *hold(self.0) -= 1;
    }
}

impl Blobs {
    /// Opens the folder of blobs, and makes it if this is the first time. Only
    /// one program may have it open, because half-written files are thrown
    /// away here.
    pub fn open(disk: Arc<dyn Disk>, folder: &Path) -> Result<Self> {
        let blobs = Self {
            disk,
            folder: folder.to_owned(),
            seals: OnceLock::new(),
            open_ones: Mutex::default(),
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

    /// Seals every new file from now on. Those that are there already stay as they
    /// are.
    pub fn seal_with(&self, seals: Seals) {
        // Whoever begins a file looks for the seals while they hold this.
        let _begun = hold(&self.open_ones);
        // It is always the same key, so whoever comes first is right.
        let _ = self.seals.set(seals);
    }

    /// Whether every file that is written now is going to be sealed. Once it is so,
    /// it stays so.
    pub fn seals_all(&self) -> bool {
        let open_ones = hold(&self.open_ones);
        self.seals.get().is_some() && *open_ones == 0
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

    /// The seals for a file that is begun now. If there are none, it counts as an
    /// open one until the other half is dropped.
    fn begin(&self) -> (Option<&Seals>, Option<OpenOne<'_>>) {
        let mut open_ones = hold(&self.open_ones);
        match self.seals.get() {
            None => {
                *open_ones += 1;
                (None, Some(OpenOne(&self.open_ones)))
            }
            seals => (seals, None),
        }
    }

    fn put_through(&self, file: &Path, label: &str, from: &mut dyn Read) -> Result<Held> {
        let about = |e: std::io::Error| Error::io(file, &e);
        step!("make a file for a blob");
        let to = self.disk.create(file).map_err(about)?;
        let (seals, _open) = self.begin();
        let (mut to, hash, bytes) = copy(from, to, seals).map_err(|e| e.about(file))?;
        step!("flush a blob");
        to.flush_to_disk().map_err(about)?;
        drop(to);

        // Held from before it has its name, so cleaning up cannot take it.
        let hold_on = self.holds.take(hash);
        let place = self.place(seals, hash);
        let folder = self.make_folder_for(&place)?;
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
        self.flush(&folder)?;
        passed!("a blob is safe");
        let id = hash.to_string();
        Ok(Held::new(Blob { id, bytes }, label, hold_on))
    }

    /// Makes the folder that a file belongs in, unless it is there. Its name is
    /// flushed before anyone else may rely on it, so whoever comes second waits for
    /// that.
    fn make_folder_for(&self, place: &Path) -> Result<PathBuf> {
        let folder = place.parent().unwrap_or(&self.folder).to_owned();
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let mut folders = hold(&self.folders);
        if !folders.contains(&*name) {
            step!("make a folder for blobs");
            let made = self.disk.make_folder(&folder);
            made.map_err(|e| Error::io(&folder, &e))?;
            passed!("a folder for blobs is made");
            self.flush(&self.folder)?;
            folders.insert(name.into_owned());
        }
        Ok(folder)
    }

    /// Reads a blob from the start. If the bytes turn out not to match the
    /// hash, reading fails, so damage is never taken for the real thing.
    pub fn read(&self, hash: Hash) -> Result<Box<dyn Read + Send>> {
        self.read_from(hash, 0)
    }

    /// Reads a blob from somewhere in the middle, for video and downloads that
    /// go on. The hash is about the whole blob, so for a file that is not sealed
    /// this cannot check it. A sealed one is checked piece by piece.
    pub fn read_from(&self, hash: Hash, from: u64) -> Result<Box<dyn Read + Send>> {
        let (place, mut file, seals) = self.open_file(hash)?;
        let about = |e| Error::io(&place, &e);
        Ok(match (seals, from) {
            (Some(seals), _) => Box::new(sealed::Opened::new(seals, file, hash, from, about)?),
            (None, 0) => Box::new(reader::Checked::new(file, hash)),
            (None, _) => {
                file.seek(SeekFrom::Start(from)).map_err(about)?;
                Box::new(file)
            }
        })
    }

    /// How many bytes it has.
    pub fn size(&self, hash: Hash) -> Result<u64> {
        let (place, mut file, seals) = self.open_file(hash)?;
        let long = file.seek(SeekFrom::End(0));
        let long = long.map_err(|e| Error::io(&place, &e))?;
        match seals {
            None => Ok(long),
            Some(_) => sealed::size(long).ok_or_else(|| Error::Damaged {
                file: place.display().to_string(),
                why: "it was cut off".into(),
            }),
        }
    }

    /// Opens the file of a blob, sealed or not. Whoever has it open can go on
    /// reading when it is sealed or stored again meanwhile.
    fn open_file(&self, hash: Hash) -> Result<(PathBuf, Box<dyn OnDisk>, Option<&Seals>)> {
        // It may be sealed between looking for the one and for the other.
        for sealed in [true, false, true] {
            let seals = match sealed {
                true => match self.seals.get() {
                    None => continue,
                    seals => seals,
                },
                false => None,
            };
            let place = self.place(seals, hash);
            match self.disk.open(&place) {
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                opened => {
                    let file = opened.map_err(|e| Error::io(&place, &e))?;
                    return Ok((place, file, seals));
                }
            }
        }
        let file = self.place(self.seals.get(), hash).display().to_string();
        Err(Error::Missing { file })
    }

    /// Seals the files that are not sealed yet, while everybody goes on reading and
    /// writing. Only after [`seal_with`](Self::seal_with).
    ///
    /// Each is there twice for a moment, and the open one goes when the sealed one
    /// is safe and was opened once more. So the program may end anywhere, and the
    /// next call goes on. Damaged files stay as they are.
    ///
    /// `go_on` is asked before each file. `stop` also ends it in the middle of one,
    /// which then begins again the next time.
    pub fn seal_old(
        &self,
        go_on: &mut dyn FnMut(&Sealed) -> bool,
        stop: &AtomicBool,
    ) -> Result<Sealed> {
        let mut done = Sealed::default();
        for start in self.starts() {
            let folder = self.folder.join(&start);
            let mut removed = false;
            for name in self.list(&folder)? {
                let Ok(hash) = format!("{start}{name}").parse::<Hash>() else {
                    continue; // Sealed already, or not ours.
                };
                if !go_on(&done) {
                    done.stopped = true;
                    break;
                }
                let place = folder.join(&name);
                let file = match self.disk.open(&place) {
                    // It was cleaned up meanwhile.
                    Err(e) if e.kind() == ErrorKind::NotFound => continue,
                    file => file.map_err(|e| Error::io(&place, &e))?,
                };
                // This fails at the end if it has other bytes than its name says.
                let mut from = reader::Until::new(reader::Checked::new(file, hash), stop);
                let held = match self.put("", &mut from) {
                    Err(_) if from.stopped() => {
                        done.stopped = true;
                        break;
                    }
                    Err(Error::Source { .. }) => {
                        done.damaged.push(hash.to_string());
                        continue;
                    }
                    held => held?,
                };
                passed!("a blob is there twice");
                match self.look_at_sealed(hash, stop) {
                    Err(_) if stop.load(Ordering::Relaxed) => {
                        done.stopped = true;
                        break;
                    }
                    looked => looked?,
                }
                step!("remove a blob that is sealed now");
                match self.disk.remove(&place) {
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    gone => gone.map_err(|e| Error::io(&place, &e))?,
                }
                removed = true;
                done.blobs += 1;
                done.bytes += held.blob().bytes;
            }
            if removed {
                // Or the open ones may come back with the power.
                self.flush(&folder)?;
            }
            if done.stopped {
                break;
            }
        }
        Ok(done)
    }

    /// Reads a sealed file to its end and compares it with its hash, before it is all
    /// there is of it.
    fn look_at_sealed(&self, hash: Hash, stop: &AtomicBool) -> Result<()> {
        let seals = self.seals.get();
        let place = self.place(seals, hash);
        let about = |e| Error::io(&place, &e);
        let file = self.disk.open(&place).map_err(about)?;
        let Some(seals) = seals else { return Ok(()) };
        let opened = sealed::Opened::new(seals, file, hash, 0, about)?;
        let mut all = reader::Until::new(reader::Checked::new(opened, hash), stop);
        std::io::copy(&mut all, &mut std::io::sink()).map_err(about)?;
        Ok(())
    }

    /// The first two letters of every name there is.
    fn starts(&self) -> Vec<String> {
        let mut starts: Vec<String> = hold(&self.folders).iter().cloned().collect();
        // The folder for half-written files has a longer name.
        starts.retain(|start| start.len() == 2);
        starts.sort_unstable();
        starts
    }

    /// Which blob is in a file. Nothing if the file is not ours.
    fn named(&self, start: &str, rest: &str) -> Option<Hash> {
        let name = format!("{start}{rest}");
        let sealed = || self.seals.get().and_then(|seals| seals.hash(&name));
        name.parse().ok().or_else(sealed)
    }

    /// Removes every blob that is not held and that `mentioned` says no to.
    ///
    /// The question is asked while nobody can start to hold the blob. A change
    /// that mentions one holds it until it is saved and everybody knows. So
    /// either the hold is seen here, or the answer is yes.
    pub fn clean_up(&self, mentioned: impl Fn(Hash) -> Result<bool>) -> Result<Cleaned> {
        let mut cleaned = Cleaned::default();
        for start in self.starts() {
            let folder = self.folder.join(&start);
            for name in self.list(&folder)? {
                // Anything else in here is not ours to remove.
                let Some(hash) = self.named(&start, &name) else {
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
                    let bytes = match self.disk.size(&file) {
                        // It was sealed meanwhile, and has another name now.
                        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                        bytes => bytes.map_err(|e| Error::io(&file, &e))?,
                    };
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

    /// Where a blob is or would be, sealed or not.
    fn place(&self, seals: Option<&Seals>, hash: Hash) -> PathBuf {
        let name = match seals {
            Some(seals) => seals.name(hash),
            None => hash.to_string(),
        };
        self.folder.join(&name[..2]).join(&name[2..])
    }

    /// Where a blob is.
    pub fn file(&self, hash: Hash) -> Result<PathBuf> {
        Ok(self.open_file(hash)?.0)
    }

    fn unfinished(&self) -> PathBuf {
        self.folder.join("new")
    }

    /// Every blob there is, sorted, and each once.
    pub fn all(&self) -> Result<Vec<Hash>> {
        let mut all = Vec::new();
        for start in self.starts() {
            let names = self.list(&self.folder.join(&start))?;
            // Anything else in there is not ours.
            all.extend(names.iter().filter_map(|rest| self.named(&start, rest)));
        }
        all.sort_unstable();
        all.dedup();
        Ok(all)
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
