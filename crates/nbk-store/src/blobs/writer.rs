use super::sealed::Sealing;
use super::{Blobs, Hash, PART, Seals};
use crate::disk::{Flush, NewFile};
use crate::{Error, Key, Result, Unfinished};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// The file of a blob while it is written.
enum Writing {
    Plain(Box<dyn NewFile>),
    Sealed(Box<Sealing>),
}

/// Everything that is known about a blob while it is written.
struct Written {
    to: Writing,
    hash: Sha256,
    bytes: u64,
}

impl Written {
    fn begin(to: Box<dyn NewFile>, seals: Option<&Seals>) -> io::Result<Self> {
        let to = match seals {
            Some(seals) => Writing::Sealed(Box::new(Sealing::begin(seals.clone(), to)?)),
            None => Writing::Plain(to),
        };
        Ok(Self {
            to,
            hash: Sha256::new(),
            bytes: 0,
        })
    }

    fn write(&mut self, part: &[u8]) -> io::Result<()> {
        match &mut self.to {
            Writing::Plain(to) => to.write_all(part)?,
            Writing::Sealed(to) => to.write(part)?,
        }
        self.hash.update(part);
        self.bytes += part.len() as u64;
        Ok(())
    }

    /// The file, which is not flushed yet, the hash and the length.
    fn finish(self) -> io::Result<(Box<dyn NewFile>, Hash, u64)> {
        let hash = Hash::from(self.hash);
        let to = match self.to {
            Writing::Plain(to) => to,
            Writing::Sealed(to) => to.finish(hash)?,
        };
        Ok((to, hash, self.bytes))
    }
}

/// Copies a stream to a file, and works out its hash and length on the way.
pub(super) fn copy(
    from: &mut dyn Read,
    to: Box<dyn NewFile>,
    seals: Option<&Seals>,
) -> Result<(Box<dyn NewFile>, Hash, u64)> {
    let about = |e| Error::io(Path::new(""), &e);
    let mut to = Written::begin(to, seals).map_err(about)?;
    let mut part = vec![0; PART];
    loop {
        let read = match from.read(&mut part) {
            Ok(0) => return to.finish().map_err(about),
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::Source { why: e.to_string() }),
        };
        step!("write part of a blob");
        to.write(&part[..read]).map_err(about)?;
    }
}

/// Puts blobs in a store that is not finished, sealed like in any other. Nothing is
/// flushed on the way: see [`Unfinished`].
pub struct NewBlobs {
    blobs: Blobs,
    seals: Seals,
}

/// One blob on its way there.
pub struct NewBlob<'a> {
    to: &'a NewBlobs,
    file: PathBuf,
    written: Written,
}

impl Unfinished {
    /// Puts blobs in it, sealed with this key.
    pub fn blobs(&self, key: &Key) -> Result<NewBlobs> {
        let folder = self.folder().join("blobs");
        let blobs = Blobs::open(Flush::AtTheEnd.disk(), &folder)?;
        let seals = Seals::new(key);
        Ok(NewBlobs { blobs, seals })
    }
}

impl NewBlobs {
    /// Begins with the next one.
    pub fn begin(&self) -> Result<NewBlob<'_>> {
        let file = self.blobs.unfinished().join("restored");
        let about = |e| Error::io(&file, &e);
        // The last one may have stopped halfway.
        match self.blobs.disk.remove(&file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(about(e)),
            _ => {}
        }
        let to = self.blobs.disk.create(&file).map_err(about)?;
        let written = Written::begin(to, Some(&self.seals)).map_err(about)?;
        Ok(NewBlob {
            to: self,
            file,
            written,
        })
    }
}

impl NewBlob<'_> {
    /// Adds bytes to it.
    pub fn write(&mut self, part: &[u8]) -> Result<()> {
        let written = self.written.write(part);
        written.map_err(|e| Error::io(&self.file, &e))
    }

    /// Puts it in place, if it has the SHA-256 it should have. Otherwise the answer
    /// is no, and it is not there.
    pub fn finish(self, expected: [u8; 32]) -> Result<bool> {
        let about = |e| Error::io(&self.file, &e);
        let (to, hash, _) = self.written.finish().map_err(about)?;
        drop(to);
        if hash.bytes() != expected {
            return Ok(false);
        }
        let blobs = &self.to.blobs;
        let place = blobs.place(Some(&self.to.seals), hash);
        blobs.make_folder_for(&place)?;
        let placed = blobs.disk.rename(&self.file, &place);
        placed.map_err(|e| Error::io(&place, &e))?;
        Ok(true)
    }
}
