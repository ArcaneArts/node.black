//! Zip files, by the list at their end. Also what Word, Excel and OpenDocument
//! files are underneath.

use super::{ENTRIES, Entry, Kept, Listing, Packing, limited, safe_path};
use crate::source::ReadSeek;
use crate::{Error, Result, text};
use flate2::Crc;
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Read, SeekFrom};

/// An open zip file.
pub(crate) struct Zip<R> {
    from: R,
    entries: Vec<Packed>,
    cut: bool,
}

struct Packed {
    name: String,
    /// Where its own header starts.
    at: u64,
    packed: u64,
    bytes: u64,
    sum: u32,
    method: u16,
    locked: bool,
    modified: Option<String>,
}

fn wrong() -> Error {
    Error::not_that("a zip file")
}

fn two(from: &[u8], at: usize) -> Option<u64> {
    let bytes = from.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?).into())
}
fn four(from: &[u8], at: usize) -> Option<u64> {
    let bytes = from.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?).into())
}
fn eight(from: &[u8], at: usize) -> Option<u64> {
    let bytes = from.get(at..at + 8)?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

/// How much of the end of a zip says where its list is, for [`zip_end`]. A note of
/// up to 64 KB may stand after it.
pub const TAIL: u64 = 66_000;

/// What the end of a zip says about its list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// How many files are in the list.
    pub entries: u64,
    /// How many bytes it takes.
    pub long: u64,
    /// Where it starts.
    pub at: u64,
    /// How many bytes stand in front of the zip.
    before: u64,
}

/// Finds the list of a zip that is `long` bytes, from its last [`TAIL`] bytes or
/// all of it.
pub fn zip_end(tail: &[u8], long: u64) -> Result<End> {
    let at = long.checked_sub(tail.len() as u64).ok_or_else(wrong)?;
    end_in(tail, at, |large| {
        let from = large.checked_sub(at).and_then(|n| usize::try_from(n).ok());
        let from = from.and_then(|from| tail.get(from..)).ok_or_else(wrong)?;
        Ok(from[..from.len().min(56)].to_vec())
    })
}

/// What is in a zip, from its list alone.
pub fn zip_list(list: &[u8], end: &End) -> Result<Listing> {
    zip_list_of(list, end, ENTRIES)
}

/// The same, for more files than anybody would look through.
pub(crate) fn zip_list_of(list: &[u8], end: &End, most: usize) -> Result<Listing> {
    let (entries, cut) = read_list(list, end, most)?;
    Ok(listing(&entries, cut))
}

impl<R: ReadSeek> Zip<R> {
    pub fn open(from: R) -> Result<Self> {
        Self::open_large(from, ENTRIES)
    }

    /// The same, for one that can have many more files in it than anybody would
    /// look through.
    pub fn open_large(mut from: R, most: usize) -> Result<Self> {
        let length = from.seek(SeekFrom::End(0))?;
        let end = end(&mut from, length)?;
        from.seek(SeekFrom::Start(end.at))?;
        let list = BufReader::new((&mut from).take(end.long));
        let (entries, cut) = read_list(list, &end, most)?;
        Ok(Self { from, entries, cut })
    }

    pub fn listing(&self) -> Listing {
        listing(&self.entries, self.cut)
    }

    /// The names of everything in it, as they are.
    pub fn names(&self) -> impl Iterator<Item = &str> + Clone {
        self.entries.iter().map(|e| e.name.as_str())
    }

    /// The number of a file, by its name in the zip.
    pub fn find(&self, name: &str) -> Option<usize> {
        let mut all = self.entries.iter();
        all.position(|e| e.name.trim_start_matches('/').eq_ignore_ascii_case(name))
    }

    /// Goes to where one file starts, and gives what it has to be afterwards.
    fn go_to(&mut self, index: usize) -> Result<&Packed> {
        let missing = || Error::missing(format!("entry {index}"));
        let entry = self.entries.get(index).ok_or_else(missing)?;
        if entry.locked {
            return Err(Error::unsupported("a file with a password"));
        }
        self.from.seek(SeekFrom::Start(entry.at))?;
        let mut head = [0; 30];
        self.from.read_exact(&mut head)?;
        if !head.starts_with(b"PK\x03\x04") {
            return Err(Error::damaged("a file in it is not where it should be"));
        }
        let skip = two(&head, 26).unwrap_or_default() + two(&head, 28).unwrap_or_default();
        self.from.seek(SeekFrom::Current(skip as i64))?;
        Ok(entry)
    }

    /// One file, to read bit by bit. Reading ends in an error if there is more
    /// than `most`, or if it is not what was packed.
    pub fn open_one(&mut self, index: usize, most: u64) -> Result<Box<dyn Read + '_>> {
        let entry = self.go_to(index)?;
        let (packed, method, sum) = (entry.packed, entry.method, entry.sum);
        let packed = (&mut self.from).take(packed);
        let from: Box<dyn Read + '_> = match method {
            0 => Box::new(packed),
            8 => Box::new(DeflateDecoder::new(BufReader::new(packed))),
            _ => return Err(Error::unsupported("the way this file is packed")),
        };
        Ok(Box::new(Checked {
            from,
            seen: Crc::new(),
            sum,
            left: most,
        }))
    }

    /// Unpacks one file.
    pub fn read(&mut self, index: usize, most: u64) -> Result<Vec<u8>> {
        let entry = self.go_to(index)?;
        let (packed, method, expected) = (entry.packed, entry.method, entry.sum);
        let packed = (&mut self.from).take(packed);
        let out = match method {
            0 => limited(packed, most)?,
            8 => limited(DeflateDecoder::new(BufReader::new(packed)), most)?,
            _ => return Err(Error::unsupported("the way this file is packed")),
        };
        let mut sum = Crc::new();
        sum.update(&out);
        match sum.sum() == expected {
            true => Ok(out),
            false => Err(Error::damaged(
                "a file in it is not what it was when it was packed",
            )),
        }
    }
}

fn read_list(mut list: impl Read, end: &End, most: usize) -> Result<(Vec<Packed>, bool)> {
    let (mut entries, mut cut) = (Vec::new(), false);
    for _ in 0..end.entries {
        let mut head = [0; 46];
        // A list that ends early still has its first part.
        if entries.len() == most
            || list.read_exact(&mut head).is_err()
            || !head.starts_with(b"PK\x01\x02")
        {
            cut = true;
            break;
        }
        let field = |at| two(&head, at).unwrap_or_default();
        let (name, extra, note) = (field(28), field(30), field(32));
        let mut rest = Vec::new();
        (&mut list)
            .take(name + extra + note)
            .read_to_end(&mut rest)?;
        let Some((name, rest)) = rest.split_at_checked(name as usize) else {
            cut = true;
            break;
        };
        entries.push(packed(&head, name, rest, end.before));
    }
    match entries.is_empty() && end.entries > 0 {
        true => Err(Error::damaged("its list of files cannot be read")),
        false => Ok((entries, cut)),
    }
}

fn listing(entries: &[Packed], cut: bool) -> Listing {
    let mut out = Listing {
        cut,
        ..Listing::default()
    };
    for (index, e) in entries.iter().enumerate() {
        let folder = e.name.ends_with(['/', '\\']);
        let entry = Entry {
            index,
            path: safe_path(&e.name),
            folder,
            bytes: e.bytes,
            modified: e.modified.clone(),
            locked: e.locked,
            kept: (!folder).then_some(Kept {
                at: e.at,
                long: e.packed,
                sum: e.sum,
                packing: match e.method {
                    0 => Packing::Stored,
                    8 => Packing::Deflate,
                    _ => Packing::Other,
                },
            }),
        };
        // Nothing is left of a name such as `../`.
        if !entry.path.is_empty() {
            out.add(entry);
        }
    }
    out
}

/// Counts and checks what goes through it.
struct Checked<R> {
    from: R,
    seen: Crc,
    sum: u32,
    left: u64,
}

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.from.read(into)?;
        self.seen.update(&into[..read]);
        let wrong = |why: &str| Err(std::io::Error::other(why));
        match self.left.checked_sub(read as u64) {
            None => return wrong("a file in it is too large"),
            Some(left) => self.left = left,
        }
        if read == 0 && !into.is_empty() && self.seen.sum() != self.sum {
            return wrong("a file in it is not what it was when it was packed");
        }
        Ok(read)
    }
}

/// Finds the end. A note of up to 64 KB may stand after it.
fn end<R: ReadSeek>(from: &mut R, length: u64) -> Result<End> {
    let tail_at = length.saturating_sub(65_557 + 20);
    from.seek(SeekFrom::Start(tail_at))?;
    let mut tail = Vec::new();
    from.by_ref().take(65_557 + 20).read_to_end(&mut tail)?;
    end_in(&tail, tail_at, |large_at| {
        from.seek(SeekFrom::Start(large_at))?;
        let mut large = Vec::new();
        from.by_ref().take(56).read_to_end(&mut large)?;
        Ok(large)
    })
}

/// The same from the last bytes, which start at `tail_at`. `large` gives the second
/// end that large files have.
fn end_in(tail: &[u8], tail_at: u64, large: impl FnOnce(u64) -> Result<Vec<u8>>) -> Result<End> {
    let at = tail
        .windows(4)
        .rposition(|w| w == b"PK\x05\x06")
        .ok_or_else(wrong)?;
    let end = &tail[at..];
    let read = || Some((two(end, 10)?, four(end, 12)?, four(end, 16)?));
    let (mut entries, mut size, mut list_at) = read().ok_or_else(wrong)?;
    let mut stop = tail_at + at as u64;
    // Large files say so in a second end, and where that is just before.
    if entries == 0xffff || size == 0xffff_ffff || list_at == 0xffff_ffff {
        let pointer = at.checked_sub(20).map(|p| &tail[p..at]);
        let pointer = pointer.filter(|p| p.starts_with(b"PK\x06\x07"));
        if let Some(large_at) = pointer.and_then(|p| eight(p, 8)) {
            let large = large(large_at)?;
            let read = || Some((eight(&large, 32)?, eight(&large, 40)?, eight(&large, 48)?));
            if large.starts_with(b"PK\x06\x06") {
                (entries, size, list_at) = read().ok_or_else(wrong)?;
                stop = large_at;
            }
        }
    }
    // A program that unpacks itself stands in front, and nobody counted it.
    let expected = list_at.checked_add(size).ok_or_else(wrong)?;
    let before = stop
        .checked_sub(expected)
        .ok_or_else(|| Error::damaged("it stops halfway, or something is missing in the middle"))?;
    Ok(End {
        entries,
        long: size,
        at: list_at + before,
        before,
    })
}

fn packed(head: &[u8; 46], name: &[u8], rest: &[u8], before: u64) -> Packed {
    let field = |at| two(head, at).unwrap_or_default();
    let long = |at| four(head, at).unwrap_or_default();
    let (mut packed, mut bytes, mut at) = (long(20), long(24), long(42));
    let mut exactly = None;
    // Sizes that do not fit stand in an extra field, in this order.
    let mut extra = rest.get(..field(30) as usize).unwrap_or_default();
    while let (Some(kind), Some(size)) = (two(extra, 0), two(extra, 2)) {
        let body = extra.get(4..).unwrap_or_default();
        let (inside, after) = body.split_at(body.len().min(size as usize));
        if kind == 1 {
            let mut from = 0;
            for value in [&mut bytes, &mut packed, &mut at] {
                if *value == 0xffff_ffff
                    && let Some(large) = eight(inside, from)
                {
                    *value = large;
                    from += 8;
                }
            }
        }
        // The time as it was everywhere, which most programs write as well.
        if kind == 0x5455
            && inside.first().is_some_and(|has| has & 1 != 0)
            && let Some(at) = four(inside, 1)
        {
            let at = jiff::Timestamp::from_second(i64::from(at as u32 as i32)).ok();
            exactly = at.map(|at| at.to_string());
        }
        extra = after;
    }
    let flags = field(8);
    Packed {
        name: match flags & 0x800 != 0 {
            true => String::from_utf8_lossy(name).into_owned(),
            // Nobody says which encoding this is.
            false => text::decode(name).text,
        },
        at: at.saturating_add(before),
        packed,
        bytes,
        sum: long(16) as u32,
        method: field(10) as u16,
        locked: flags & 1 != 0,
        modified: exactly.or_else(|| modified(field(14), field(12))),
    }
}

/// Seven bits for the year since 1980, four for the month, and so on.
fn modified(day: u64, time: u64) -> Option<String> {
    let date = jiff::civil::Date::new(
        1980 + (day >> 9) as i16,
        (day >> 5 & 15) as i8,
        (day & 31) as i8,
    );
    let time = jiff::civil::Time::new(
        (time >> 11) as i8,
        (time >> 5 & 63) as i8,
        ((time & 31) * 2).min(59) as i8,
        0,
    );
    Some(date.ok()?.to_datetime(time.ok()?).to_string())
}
