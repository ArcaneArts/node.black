//! Many pieces in one file. A disk or a share takes long for a million small
//! files, and a bucket costs money for each.
//!
//! A pack is its pieces, a sealed list of them, the length of that list, and
//! [`END`]. It is named by the SHA-256 of all of it, so anybody can tell whether it
//! is damaged, also without the key.

use crate::cache::Entry;
use crate::sealed::{Kind, Name, Seals, hex};
use crate::target::Target;
use crate::{Error, Result};
use sha2::{Digest, Sha256};

/// The last bytes of every pack.
const END: &[u8; 8] = b"nbkpack1";
const FOOT: usize = 4 + END.len();
/// A pack is written once it is this long.
pub(crate) const FULL: usize = 8 << 20;
/// What a list in a pack belongs to.
const LIST: &[u8] = b"what is in this pack";
const LINE: usize = 32 + 1 + 4 + 4;

/// A pack that is being filled.
#[derive(Default)]
pub(crate) struct Filling {
    pub bytes: Vec<u8>,
    pub entries: Vec<Entry>,
}

impl Filling {
    /// Adds a piece that is sealed already.
    pub fn add(&mut self, name: Name, kind: Kind, sealed: &[u8]) {
        self.entries.push(Entry {
            name,
            kind,
            start: self.bytes.len() as u32,
            bytes: sealed.len() as u32,
        });
        self.bytes.extend_from_slice(sealed);
    }

    /// Writes it. Returns its name.
    pub fn write(&mut self, seals: &Seals, target: &dyn Target) -> Result<String> {
        let mut list = Vec::with_capacity(self.entries.len() * LINE);
        for entry in &self.entries {
            list.extend_from_slice(&entry.name.0);
            list.push(entry.kind as u8);
            list.extend_from_slice(&entry.start.to_le_bytes());
            list.extend_from_slice(&entry.bytes.to_le_bytes());
        }
        let list = seals.seal(LIST, &list)?;
        let pieces = self.bytes.len();
        self.bytes.extend_from_slice(&list);
        self.bytes
            .extend_from_slice(&(list.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(END);
        let name = name_of(&self.bytes);
        let written = target.put(&name, &self.bytes);
        // Whoever tries again puts another list at the end.
        self.bytes.truncate(pieces);
        written.map(|()| name)
    }
}

/// What a pack with these bytes is called.
pub(crate) fn name_of(pack: &[u8]) -> String {
    let hash = hex(&Sha256::digest(pack));
    format!("packs/{}/{}", &hash[..2], &hash[2..])
}

/// Reads which pieces are in a pack, from its end.
pub(crate) fn list(
    seals: &Seals,
    target: &dyn Target,
    name: &str,
    bytes: u64,
) -> Result<Vec<Entry>> {
    let wrong = |why: &str| Error::damaged(name, why);
    let end = |want: u64| target.get(name, bytes.saturating_sub(want), want.min(bytes) as usize);
    let mut tail = end(64 << 10)?;
    let foot = tail.len().checked_sub(FOOT);
    let foot = foot.ok_or_else(|| wrong("it is cut off"))?;
    if &tail[foot + 4..] != END {
        return Err(wrong("its end is missing"));
    }
    let long = u32::from_le_bytes(tail[foot..foot + 4].try_into().unwrap_or_default()) as usize;
    if long + FOOT > tail.len() {
        if (long + FOOT) as u64 > bytes {
            return Err(wrong("its end is damaged"));
        }
        tail = end((long + FOOT) as u64)?;
    }
    let sealed = tail.len().checked_sub(FOOT + long);
    let sealed = sealed.and_then(|start| tail.get(start..start + long));
    let list = sealed.and_then(|sealed| seals.open(LIST, sealed));
    let list = list.ok_or_else(|| wrong("the list at its end cannot be opened"))?;
    let entry = |line: &[u8]| {
        let number = |at: usize| Some(u32::from_le_bytes(line.get(at..at + 4)?.try_into().ok()?));
        Some(Entry {
            name: Name(line.get(..32)?.try_into().ok()?),
            kind: Kind::from_number(*line.get(32)?)?,
            start: number(33)?,
            bytes: number(37)?,
        })
    };
    let entries: Option<Vec<_>> = list.chunks(LINE).map(entry).collect();
    entries.ok_or_else(|| wrong("the list at its end makes no sense"))
}
