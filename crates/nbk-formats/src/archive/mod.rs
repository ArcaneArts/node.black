//! What is inside `.zip`, `.tar`, `.tar.gz` and `.gz`, without unpacking them.
//!
//! Only the list is read, and then the one file somebody asks for. How large a
//! file says it will be is never believed.

mod tar;
pub use tar::is_header as looks_like_tar;
pub(crate) use tar::is_header as is_tar;
pub(crate) mod zip;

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
}

/// A list longer than this is cut.
const ENTRIES: usize = 50_000;

/// Lists what is in an archive, whichever kind it is.
pub fn list(mut file: impl ReadSeek) -> Result<Listing> {
    match kind(&mut file)? {
        Kind::Zip => zip::Zip::open(file).map(|z| z.listing()),
        Kind::Tar => tar::list(BufReader::new(file)),
        Kind::Packed => {
            let mut inside = BufReader::new(MultiGzDecoder::new(BufReader::new(file)));
            match tar::starts(&mut inside)? {
                true => tar::list(inside),
                false => Ok(Listing {
                    entries: vec![Entry {
                        path: "contents".into(),
                        ..Entry::default()
                    }],
                    cut: false,
                }),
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
fn limited(from: impl Read, most: u64) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    from.take(most.saturating_add(1)).read_to_end(&mut out)?;
    match out.len() as u64 > most {
        true => Err(Error::too_much(Limit::Output)),
        false => Ok(out),
    }
}

/// `../../etc/passwd` becomes `etc/passwd`.
fn safe_path(raw: &str) -> String {
    let parts = raw
        .split(['/', '\\'])
        .filter(|p| !matches!(*p, "" | "." | ".."));
    parts.filter_map(safe_name).collect::<Vec<_>>().join("/")
}
