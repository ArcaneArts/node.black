//! What is inside `.zip`, `.tar`, `.tar.gz` and `.gz`, without unpacking them.
//!
//! Only the list is read, and then the one file somebody asks for. How large a
//! file says it will be is never believed.

mod tar;
pub use tar::is_header as looks_like_tar;
pub(crate) use tar::is_header as is_tar;
pub(crate) mod zip;
pub use zip::{End, TAIL, zip_end, zip_list};

use crate::source::ReadSeek;
use crate::{Error, Limit, Result, name::safe_name};
use flate2::read::MultiGzDecoder;
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Read, SeekFrom};

/// What is in an archive.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Listing {
    /// Everything in it, in the order of the file.
    pub entries: Vec<Entry>,
    /// There is more than is listed here.
    pub cut: bool,
    /// It is packed as a whole, as a `.tar.gz` is. Where its files are is counted
    /// in what comes out.
    pub packed: bool,
    /// It is one file that was packed by itself, and no archive.
    pub one: bool,
}

impl Listing {
    /// For one file that was packed by itself, which does not say its name.
    pub fn of_one() -> Self {
        Self {
            entries: vec![Entry {
                path: "contents".into(),
                ..Entry::default()
            }],
            one: true,
            packed: true,
            cut: false,
        }
    }

    /// Whether two files use the same bytes of the archive. No program that packs
    /// does that. 10 MB can hold 280 TB this way.
    pub fn overlaps(&self) -> bool {
        // A file has a head of at least 30 bytes, and its name again.
        let kept = self.entries.iter().filter_map(|entry| entry.kept.as_ref());
        let mut all: Vec<_> = kept.map(|kept| (kept.at, kept.long)).collect();
        all.sort_unstable();
        all.windows(2)
            .any(|two| two[0].0.saturating_add(30).saturating_add(two[0].1) > two[1].0)
    }

    /// Adds one, unless its path is made to hurt whoever goes down it.
    fn add(&mut self, entry: Entry) {
        let deep = entry.path.bytes().filter(|b| *b == b'/').count();
        match deep < LEVELS && entry.path.len() <= LONGEST {
            true => self.entries.push(entry),
            false => self.cut = true,
        }
    }
}

/// Where a file is in its archive, to read it without the rest.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Kept {
    /// Where it starts. In a zip a head of 30 bytes and more comes first.
    pub at: u64,
    /// How many bytes it takes there.
    pub long: u64,
    /// The sum of what is in it, for a zip.
    pub sum: u32,
    /// How it is packed.
    pub packing: Packing,
}

/// How a file is packed in its archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Packing {
    /// Not at all, as in a tar.
    Tar,
    /// In a zip, and not packed.
    Stored,
    /// In a zip, with deflate.
    Deflate,
    /// In a way we cannot read.
    #[default]
    Other,
}

/// One file or folder in an archive.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    /// Its number, for [`one`].
    pub index: usize,
    /// Its path, with `/` between folders. Made safe: it never starts at the
    /// top of a disk and never leads out of the folder it is unpacked in.
    pub path: String,
    /// Whether it is a folder.
    pub folder: bool,
    /// How large it says it is once unpacked.
    pub bytes: u64,
    /// When it was changed, on the clock of whoever packed it, such as
    /// `2026-12-24T12:30:00`.
    pub modified: Option<String>,
    /// It has a password, and cannot be opened here.
    pub locked: bool,
    /// Where it is. A folder is nowhere.
    pub kept: Option<Kept>,
}

impl Entry {
    /// When it was changed, in milliseconds since 1970. Often it only says so on the
    /// clock of whoever packed it, which nobody knows. Then this can be off by some
    /// hours.
    pub fn changed(&self) -> Option<i64> {
        let text = self.modified.as_deref()?;
        let civil = || {
            let at: jiff::civil::DateTime = text.parse().ok()?;
            jiff::tz::TimeZone::UTC.to_timestamp(at).ok()
        };
        let at: Option<jiff::Timestamp> = text.parse().ok().or_else(civil);
        at.map(jiff::Timestamp::as_millisecond)
    }
}

/// A list longer than this is cut.
const ENTRIES: usize = 150_000;
/// So deep and so long are paths at most. No system can unpack longer ones.
const LEVELS: usize = 200;
const LONGEST: usize = 4096;

/// Lists what is in an archive, whichever kind it is.
pub fn list(mut file: impl ReadSeek) -> Result<Listing> {
    match kind(&mut file)? {
        Kind::Zip => zip::Zip::open(file).map(|z| z.listing()),
        Kind::Tar => tar::list(BufReader::new(file)),
        Kind::Packed => {
            let mut inside = BufReader::new(MultiGzDecoder::new(BufReader::new(file)));
            match tar::starts(&mut inside)? {
                true => Ok(Listing {
                    packed: true,
                    ..tar::list(inside)?
                }),
                false => Ok(Listing::of_one()),
            }
        }
    }
}

/// One file from an archive, if it is not larger than `most`.
pub fn one(mut file: impl ReadSeek, index: usize, most: u64) -> Result<Vec<u8>> {
    match kind(&mut file)? {
        Kind::Zip => zip::Zip::open(file)?.read(index, most),
        Kind::Tar => tar::one(BufReader::new(file), index, most),
        Kind::Packed => {
            let mut inside = BufReader::new(MultiGzDecoder::new(BufReader::new(file)));
            match tar::starts(&mut inside)? {
                true => tar::one(inside, index, most),
                false if index == 0 => limited(inside, most),
                false => Err(Error::missing(format!("entry {index}"))),
            }
        }
    }
}

enum Kind {
    Zip,
    Tar,
    /// Packed with gzip. Often a tar is inside.
    Packed,
}

fn kind(file: &mut impl ReadSeek) -> Result<Kind> {
    file.seek(SeekFrom::Start(0))?;
    let mut start = Vec::new();
    file.by_ref().take(512).read_to_end(&mut start)?;
    file.seek(SeekFrom::Start(0))?;
    match start.as_slice() {
        [0x1f, 0x8b, ..] => Ok(Kind::Packed),
        start if tar::is_header(start) => Ok(Kind::Tar),
        // A zip may have anything in front of it, so its end decides.
        _ => Ok(Kind::Zip),
    }
}

/// Reads to the end, or gives up.
pub(crate) fn limited(from: impl Read, most: u64) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    from.take(most.saturating_add(1)).read_to_end(&mut out)?;
    match out.len() as u64 > most {
        true => Err(Error::too_much(Limit::Output)),
        false => Ok(out),
    }
}

/// `../../etc/passwd` becomes `etc/passwd`.
pub(crate) fn safe_path(raw: &str) -> String {
    let parts = raw
        .split(['/', '\\'])
        .filter(|p| !matches!(*p, "" | "." | ".."));
    parts.filter_map(safe_name).collect::<Vec<_>>().join("/")
}
