//! Contents this device holds, each stored once under the hash of its bytes.
//!
//! A file with a hash as its name always has the right bytes. What is still on
//! its way is in another folder and is checked before it gets its name.

use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// How much is in memory at once.
pub(crate) const PART: usize = 128 * 1024;

pub(crate) struct Cache {
    folder: PathBuf,
    next: AtomicU64,
    /// The folders whose names are safe from losing power.
    flushed: Mutex<HashSet<String>>,
}

/// Whether a copy of a file shares its bytes with the original until one of them
/// changes, so that it takes no time and no room.
pub(crate) fn copies_are_free() -> bool {
    #[cfg(test)]
    if crate::tests::faults::is_plain() || std::env::var("NBK_PLAIN").is_ok() {
        // To try on a Mac what happens elsewhere.
        return false;
    }
    cfg!(target_vendor = "apple")
}

/// The hash of some bytes, as text.
pub(crate) fn hash_of(bytes: &[u8]) -> String {
    text(Sha256::digest(bytes).as_slice())
}

/// A hash as text: 64 lowercase letters and digits.
pub(crate) fn text(hash: &[u8]) -> String {
    use std::fmt::Write as _;
    hash.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Whether this can be the name of a blob, and so the name of a file. The hash
/// comes from the server, and must not lead anywhere else on this disk.
pub(crate) fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// Copies everything, and works out the hash and the length on the way.
pub(crate) fn copy(from: &mut dyn Read, to: &mut dyn Write, about: &Path) -> Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut part = vec![0; PART];
    let mut bytes = 0;
    loop {
        let read = match from.read(&mut part) {
            Ok(0) => return Ok((text(&hasher.finalize()), bytes)),
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::io(about, &e)),
        };
        let part = &part[..read];
        to.write_all(part).map_err(|e| Error::io(about, &e))?;
        hasher.update(part);
        bytes += read as u64;
    }
}

impl Cache {
    pub fn open(folder: &Path) -> Result<Self> {
        for one in [folder.to_owned(), folder.join("new"), folder.join("coming")] {
            fs::create_dir_all(&one).map_err(|e| Error::io(&one, &e))?;
        }
        let new = folder.join("new");
        for entry in fs::read_dir(&new).map_err(|e| Error::io(&new, &e))? {
            let path = entry.map_err(|e| Error::io(&new, &e))?.path();
            fs::remove_file(&path).map_err(|e| Error::io(&path, &e))?;
        }
        Ok(Self {
            folder: folder.to_owned(),
            next: AtomicU64::new(0),
            flushed: Mutex::default(),
        })
    }

    /// Where some contents are, or would be.
    pub fn place(&self, hash: &str) -> PathBuf {
        debug_assert!(is_hash(hash), "{hash}");
        self.folder.join(&hash[..2]).join(&hash[2..])
    }

    /// Where contents are kept until all of them have arrived.
    pub fn coming(&self, hash: &str) -> PathBuf {
        self.folder.join("coming").join(hash)
    }

    /// The hashes of what has begun to arrive.
    pub fn on_the_way(&self) -> Result<Vec<String>> {
        let mut out = names(&self.folder.join("coming"))?;
        out.retain(|name| is_hash(name));
        Ok(out)
    }

    /// Stores contents. When this returns they are in place, and safe from
    /// losing power.
    pub fn put(&self, from: &mut dyn Read) -> Result<(String, u64)> {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let file = self.folder.join("new").join(number.to_string());
        let put = (|| {
            let mut to = File::create_new(&file).map_err(|e| Error::io(&file, &e))?;
            let (hash, bytes) = copy(from, &mut to, &file)?;
            write_out(&to, &file)?;
            drop(to);
            self.keep(&file, &hash)?;
            Ok((hash, bytes))
        })();
        if put.is_err() {
            // Whatever is left goes when the folder is next opened.
            let _ = fs::remove_file(&file);
        }
        put
    }

    /// Stores what is in a file, and leaves the file alone. On a Mac or an iPhone the
    /// two share their bytes until one changes, so that takes no time and no room.
    pub fn put_file(&self, path: &Path, from: &mut File) -> Result<(String, u64)> {
        if !copies_are_free() {
            return self.put(from);
        }
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let file = self.folder.join("new").join(number.to_string());
        let put = (|| {
            let about = |e: std::io::Error| Error::io(&file, &e);
            fs::copy(path, &file).map_err(about)?;
            let mut copy_of = File::open(&file).map_err(about)?;
            let (hash, bytes) = copy(&mut copy_of, &mut std::io::sink(), &file)?;
            write_out(&copy_of, &file)?;
            self.keep(&file, &hash)?;
            Ok((hash, bytes))
        })();
        if put.is_err() {
            let _ = fs::remove_file(&file);
        }
        put
    }

    /// Stores a copy that somebody makes at the place it is given, if it can be made.
    /// `None` if it cannot, and then nothing is left of it.
    pub fn put_made(
        &self,
        make: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<Option<(String, u64)>> {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let file = self.folder.join("new").join(number.to_string());
        if make(&file).is_err() {
            let _ = fs::remove_file(&file);
            return Ok(None);
        }
        let put = (|| {
            let mut copy_of = File::open(&file).map_err(|e| Error::io(&file, &e))?;
            let (hash, bytes) = copy(&mut copy_of, &mut std::io::sink(), &file)?;
            write_out(&copy_of, &file)?;
            self.keep(&file, &hash)?;
            Ok(Some((hash, bytes)))
        })();
        if put.is_err() {
            let _ = fs::remove_file(&file);
        }
        put
    }

    /// Gives a finished file its name, after [`write_out`]. When this returns, both are
    /// safe from losing power. A file that is found under its name after that, and not in
    /// the database, was not finished, and goes when the device is opened.
    pub fn keep(&self, file: &Path, hash: &str) -> Result<()> {
        let place = self.place(hash);
        let within = place.parent().unwrap_or(&self.folder);
        match fs::create_dir(within) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(Error::io(within, &e)),
            _ => {}
        }
        // Also if it was there. Whoever made it may have ended before this.
        let start = hash[..2].to_owned();
        if !crate::hold(&self.flushed).contains(&start) {
            flush_folder(&self.folder)?;
            crate::hold(&self.flushed).insert(start);
        }
        fs::rename(file, &place).map_err(|e| Error::io(&place, &e))?;
        flush_folder(within)
    }

    /// Opens contents.
    pub fn read(&self, hash: &str) -> Result<File> {
        let place = self.place(hash);
        File::open(&place).map_err(|e| Error::io(&place, &e))
    }

    /// The hashes of everything that is here.
    pub fn list(&self) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for start in names(&self.folder)?.iter().filter(|name| name.len() == 2) {
            let ends = names(&self.folder.join(start))?;
            let whole = ends.iter().map(|end| format!("{start}{end}"));
            out.extend(whole.filter(|hash| is_hash(hash)));
        }
        Ok(out)
    }

    pub fn has(&self, hash: &str) -> bool {
        self.place(hash).is_file()
    }

    pub fn remove(&self, hash: &str) -> Result<()> {
        remove(&self.place(hash))
    }
}

/// The names of everything in a folder.
fn names(folder: &Path) -> Result<Vec<String>> {
    let about = |e: std::io::Error| Error::io(folder, &e);
    let entries = fs::read_dir(folder).map_err(about)?;
    let names = entries.map(|entry| Ok(entry.map_err(about)?.file_name()));
    let names = names.collect::<Result<Vec<_>>>()?;
    let names = names.into_iter().filter_map(|n| n.into_string().ok());
    Ok(names.collect())
}

/// Removes a file that may be gone already.
pub(crate) fn remove(file: &Path) -> Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(file, &e)),
        _ => Ok(()),
    }
}

/// Hands the contents of a file to the disk. They are safe once something is flushed
/// after that, such as the name of this very file. On a Mac each flush takes some
/// milliseconds, which counts with ten thousand small files.
pub(crate) fn write_out(file: &File, path: &Path) -> Result<()> {
    #[cfg(target_vendor = "apple")]
    if !cfg!(test) {
        return rustix::fs::fsync(file).map_err(|e| Error::io(path, &e.into()));
    }
    flush(file, path)
}

/// Makes sure what was written survives losing power.
pub(crate) fn flush(file: &File, path: &Path) -> Result<()> {
    if cfg!(test) {
        // The system keeps running when a test ends the program.
        return Ok(());
    }
    file.sync_all().map_err(|e| Error::io(path, &e))
}

/// The same for the names in a folder. Windows keeps a journal of those.
pub(crate) fn flush_folder(folder: &Path) -> Result<()> {
    if cfg!(test) || !cfg!(unix) {
        return Ok(());
    }
    let open = File::open(folder).map_err(|e| Error::io(folder, &e))?;
    open.sync_all().map_err(|e| Error::io(folder, &e))
}
