//! Files of a zip, out of a few stretches of it. So an archive of 50 GB can stay
//! where it is: whoever imports reads its list and then only what it needs, and
//! gives the reader many small files at once.

use crate::archive::{End, Kept, Listing, Packing, limited, zip};
use crate::{Error, Limit, Result};
use flate2::Crc;
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::io::Read;

/// A file in what the reader was given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bit {
    /// Where it is. `at` counts in what is given, and not in the archive.
    pub kept: Kept,
    /// How long the archive says it is.
    pub bytes: u64,
}

/// Several files, one after the other.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Several {
    /// How long each one is, or why it cannot be read.
    pub sizes: Vec<std::result::Result<u64, Error>>,
    /// All of them.
    pub bytes: Vec<u8>,
}

impl Several {
    /// Each by itself.
    pub fn split(self) -> Vec<std::result::Result<Vec<u8>, Error>> {
        let mut rest = &self.bytes[..];
        let one = |size: std::result::Result<u64, Error>| {
            let size = usize::try_from(size?).map_err(Error::not_working)?;
            let cut = || Error::not_working("fewer bytes than it said");
            let (one, after) = rest.split_at_checked(size).ok_or_else(cut)?;
            rest = after;
            Ok(one.to_vec())
        };
        self.sizes.into_iter().map(one).collect()
    }
}

/// Everything in a zip, from its list and [`zip_end`](crate::archive::zip_end). An
/// error if its files lie on top of each other.
pub fn list(list: &[u8], end: &End) -> Result<Listing> {
    let listing = zip::zip_list_of(list, end, super::FILES)?;
    super::honest(&listing)?;
    Ok(listing)
}

/// One of the files. It has to be exactly as long as it says, and to have its sum.
pub(super) fn one(given: &[u8], bit: &Bit, most: u64) -> Result<Vec<u8>> {
    if bit.bytes > most {
        return Err(Error::too_much(Limit::Output));
    }
    let out = || Error::damaged("a file in it is not where it should be");
    let rest = usize::try_from(bit.kept.at)
        .ok()
        .and_then(|at| given.get(at..));
    let rest = rest.ok_or_else(out)?;
    let head = rest
        .get(..30)
        .filter(|head| head.starts_with(b"PK\x03\x04"));
    let head = head.ok_or_else(out)?;
    let two = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
    let start = 30 + two(26) + two(28);
    let long = usize::try_from(bit.kept.long).map_err(|_| out())?;
    let end = start.checked_add(long).ok_or_else(out)?;
    let packed = rest.get(start..end).ok_or_else(out)?;
    let bytes = match bit.kept.packing {
        Packing::Stored => packed.to_vec(),
        Packing::Deflate => limited(DeflateDecoder::new(packed), bit.bytes)?,
        _ => return Err(Error::unsupported("the way this file is packed")),
    };
    let mut sum = Crc::new();
    sum.update(&bytes);
    match sum.sum() == bit.kept.sum && bytes.len() as u64 == bit.bytes {
        true => Ok(bytes),
        false => Err(Error::damaged(
            "a file in it is not what it was when it was packed",
        )),
    }
}

/// Some of the files. What is too much for one answer has an error in its place.
pub fn several(given: &[u8], bits: &[Bit], most: u64) -> Several {
    let mut out = Several::default();
    for bit in bits {
        let left = most.saturating_sub(out.bytes.len() as u64);
        let read = one(given, bit, left);
        out.sizes.push(read.map(|bytes| {
            out.bytes.extend(&bytes);
            bytes.len() as u64
        }));
    }
    out
}

/// A file that is JSON, whatever it is about.
pub(super) fn json<T: serde::de::DeserializeOwned>(
    given: &[u8],
    bit: &Bit,
    most: u64,
    what: &'static str,
) -> Result<T> {
    let bytes = one(given, bit, most)?;
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    serde_json::from_reader(bytes.take(most)).map_err(|_| Error::not_that(what))
}
