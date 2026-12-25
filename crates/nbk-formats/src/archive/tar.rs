//! Tar files, front to back, since they have no list.

use super::{ENTRIES, Entry, Kept, Listing, Packing, limited, safe_path};
use crate::{Error, Result, text};
use std::io::{BufRead, Read};

const BLOCK: usize = 512;
/// A name or a set of notes longer than this is not one.
const NOTES: u64 = 1 << 20;

/// Whether a file starts with a tar header. The sum in it settles that.
pub fn is_header(start: &[u8]) -> bool {
    let Some(head) = start.get(..BLOCK) else {
        return false;
    };
    let sum: u64 = head
        .iter()
        .enumerate()
        .map(|(i, b)| match i {
            // The sum is made as if there were spaces where it stands.
            148..156 => u64::from(b' '),
            _ => u64::from(*b),
        })
        .sum();
    head[0] != 0 && number(&head[148..156]) == Some(sum)
}

/// The same, for something that can only be read once.
pub(super) fn starts(from: &mut impl BufRead) -> Result<bool> {
    Ok(is_header(from.fill_buf()?))
}

pub(super) fn list(from: impl Read) -> Result<Listing> {
    let mut out = Listing::default();
    let mut all = Tar::new(from);
    while out.entries.len() < ENTRIES {
        match all.next() {
            Ok(None) => return Ok(out),
            Err(e) if out.entries.is_empty() => return Err(e),
            // The first part of a file that stops halfway is worth showing.
            Err(_) => break,
            Ok(Some((entry, size))) => {
                out.add(entry);
                if all.skip(size).is_err() {
                    break;
                }
            }
        }
    }
    out.cut = true;
    Ok(out)
}

pub(super) fn one(from: impl Read, index: usize, most: u64) -> Result<Vec<u8>> {
    let mut all = Tar::new(from);
    while let Some((entry, size)) = all.next()? {
        if entry.index == index {
            let out = limited((&mut all.from).take(size), most)?;
            return match out.len() as u64 == size {
                true => Ok(out),
                false => Err(Error::damaged("it stops halfway")),
            };
        }
        all.skip(size)?;
    }
    Err(Error::missing(format!("entry {index}")))
}

struct Tar<R> {
    from: Counted<R>,
    index: usize,
}

/// Knows how much was read.
struct Counted<R> {
    from: R,
    at: u64,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.from.read(into)?;
        self.at += read as u64;
        Ok(read)
    }
}

impl<R: Read> Tar<R> {
    fn new(from: R) -> Self {
        Self {
            from: Counted { from, at: 0 },
            index: 0,
        }
    }

    /// The next file or folder, and how many bytes follow it.
    fn next(&mut self) -> Result<Option<(Entry, u64)>> {
        let (mut name, mut size): (Option<String>, Option<u64>) = (None, None);
        loop {
            let mut head = [0; BLOCK];
            match self.from.read(&mut head[..1])? {
                0 => return Ok(None),
                _ => self.from.read_exact(&mut head[1..])?,
            }
            if head.iter().all(|b| *b == 0) {
                return Ok(None);
            }
            if !is_header(&head) {
                return Err(Error::damaged("it stops making sense in the middle"));
            }
            let long = number(&head[124..136]).unwrap_or_default();
            match head[156] {
                // Notes about the file that comes next.
                kind @ (b'x' | b'L') => {
                    let notes = limited((&mut self.from).take(long), NOTES)?;
                    self.pad(long)?;
                    match kind {
                        b'L' => {
                            let end = notes.iter().position(|b| *b == 0);
                            let notes = &notes[..end.unwrap_or(notes.len())];
                            name = Some(text::decode(notes).text);
                        }
                        _ => {
                            name = note(&notes, "path").or(name);
                            size = note(&notes, "size").and_then(|s| s.parse().ok()).or(size);
                        }
                    }
                }
                b'g' | b'K' => self.skip(long)?,
                kind => {
                    let own = || {
                        let part = |from: usize, to: usize| {
                            let part = &head[from..to];
                            let end = part.iter().position(|b| *b == 0);
                            text::decode(&part[..end.unwrap_or(part.len())]).text
                        };
                        let before = match &head[257..262] == b"ustar" {
                            true => part(345, 500),
                            false => String::new(),
                        };
                        format!("{before}/{}", part(0, 100))
                    };
                    let name = name.take().unwrap_or_else(own);
                    let folder = kind == b'5' || name.ends_with('/');
                    // Links and devices have no contents, whatever they say.
                    let file = matches!(kind, 0 | b'0' | b'7') && !folder;
                    let long = size.take().unwrap_or(long);
                    let index = self.index;
                    self.index += 1;
                    let changed = number(&head[136..148]).and_then(|s| i64::try_from(s).ok());
                    let changed = changed.and_then(|s| jiff::Timestamp::from_second(s).ok());
                    let path = safe_path(&name);
                    if path.is_empty() {
                        self.skip(if file { long } else { 0 })?;
                        continue;
                    }
                    let bytes = if file { long } else { 0 };
                    let entry = Entry {
                        index,
                        path,
                        folder,
                        bytes,
                        modified: changed.map(|c| c.to_string()),
                        locked: false,
                        kept: file.then_some(Kept {
                            at: self.from.at,
                            long: bytes,
                            sum: 0,
                            packing: Packing::Tar,
                        }),
                    };
                    return Ok(Some((entry, bytes)));
                }
            }
        }
    }

    /// Passes over the contents of a file.
    fn skip(&mut self, size: u64) -> Result<()> {
        let passed = std::io::copy(&mut (&mut self.from).take(size), &mut std::io::sink())?;
        if passed < size {
            return Err(Error::damaged("it stops halfway"));
        }
        self.pad(size)
    }

    /// Everything starts at a full block.
    fn pad(&mut self, size: u64) -> Result<()> {
        // Not by going to the next block, which some sizes do not have.
        let block = BLOCK as u64;
        let rest = (block - size % block) % block;
        std::io::copy(&mut (&mut self.from).take(rest), &mut std::io::sink())?;
        Ok(())
    }
}

/// Digits from 0 to 7 as text, or a plain number if the first bit is set.
fn number(field: &[u8]) -> Option<u64> {
    if field.first()? & 0x80 != 0 {
        let start = field.len().checked_sub(8)?;
        return Some(u64::from_be_bytes(field[start..].try_into().ok()?));
    }
    let text = std::str::from_utf8(field).ok()?;
    let text = text.trim_matches(['\0', ' ']);
    match text.is_empty() {
        true => Some(0),
        false => u64::from_str_radix(text, 8).ok(),
    }
}

/// `25 path=some/long/name\n`, one after the other.
fn note(notes: &[u8], name: &str) -> Option<String> {
    let mut rest = notes;
    while let Some(space) = rest.iter().position(|b| *b == b' ') {
        let long: usize = std::str::from_utf8(&rest[..space]).ok()?.parse().ok()?;
        let line = rest.get(space + 1..long)?;
        let line = std::str::from_utf8(line).ok()?.trim_end_matches('\n');
        if let Some(value) = line.strip_prefix(name).and_then(|l| l.strip_prefix('=')) {
            return Some(value.to_owned());
        }
        rest = &rest[long..];
    }
    None
}
