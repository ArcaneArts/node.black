//! `.mp4`, `.mov` and `.m4a`: boxes in boxes, each with its length in front. The
//! box that says everything may stand at the very end.

use super::Media;
use crate::source::ReadSeek;
use crate::{Error, Result};
use std::io::{Read, SeekFrom};

/// The box that says everything is a few kilobytes, or a few megabytes for a
/// long film.
const LARGEST: u64 = 200 << 20;

pub(super) fn read(mut file: impl ReadSeek) -> Result<Media> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    // A file has a handful of boxes at the top, and one made in pieces has
    // thousands.
    for _ in 0..200_000 {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        if end.saturating_sub(at) < 8 {
            break;
        }
        file.read_exact(&mut head[..8])?;
        let mut long = u64::from(four(&head, 0));
        let mut skip = 8;
        match long {
            0 => long = end - at,
            1 => {
                file.read_exact(&mut head[8..])?;
                long = u64::from(four(&head, 8)) << 32 | u64::from(four(&head, 12));
                skip = 16;
            }
            _ => {}
        }
        if long < skip {
            break;
        }
        if &head[4..8] == b"moov" {
            let mut all = Vec::new();
            (&mut file)
                .take((long - skip).min(LARGEST))
                .read_to_end(&mut all)?;
            return Ok(about(&all));
        }
        at = at.saturating_add(long);
    }
    Err(Error::damaged("it stops before it says what it is"))
}

fn four(from: &[u8], at: usize) -> u32 {
    let bytes = from.get(at..at + 4).and_then(|b| b.try_into().ok());
    u32::from_be_bytes(bytes.unwrap_or_default())
}

fn eight(from: &[u8], at: usize) -> u64 {
    u64::from(four(from, at)) << 32 | u64::from(four(from, at + 4))
}

/// The boxes in a box: their names and what is in them.
fn boxes(mut rest: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let long = four(rest, 0) as usize;
        let name = rest.get(4..8)?;
        let long = if long == 0 { rest.len() } else { long };
        let inside = rest.get(8..long.min(rest.len()))?;
        rest = rest.get(long..).unwrap_or_default();
        Some((name, inside))
    })
}

fn find<'a>(from: &'a [u8], path: &[&[u8]]) -> Option<&'a [u8]> {
    path.iter().try_fold(from, |inside, name| {
        boxes(inside).find(|(n, _)| n == name).map(|(_, b)| b)
    })
}

fn about(moov: &[u8]) -> Media {
    let mut out = Media::default();
    if let Some(head) = find(moov, &[b"mvhd"]) {
        // The newer kind has longer numbers.
        let (made, scale, long) = match head.first() {
            Some(1) => (eight(head, 4), four(head, 20), eight(head, 24)),
            _ => (four(head, 4).into(), four(head, 12), four(head, 16).into()),
        };
        let seconds = long as f64 / f64::from(scale.max(1));
        out.seconds = (long > 0 && seconds.is_finite()).then_some(seconds);
        // Counted from 1904. Many programs leave it at zero.
        let since = i64::try_from(made)
            .ok()
            .and_then(|m| m.checked_sub(2_082_844_800));
        let taken = since
            .filter(|s| *s > 0)
            .and_then(|s| jiff::Timestamp::from_second(s).ok());
        out.taken = taken.map(|t| t.to_string());
    }
    for (_, track) in boxes(moov).filter(|(name, _)| *name == b"trak") {
        let kind = find(track, &[b"mdia", b"hdlr"])
            .and_then(|h| h.get(8..12))
            .unwrap_or_default();
        let store = find(track, &[b"mdia", b"minf", b"stbl", b"stsd"]);
        let coded = store
            .and_then(|s| s.get(12..16))
            .map(|n| String::from_utf8_lossy(n).trim().to_owned());
        match kind {
            b"vide" if out.picture.is_none() => {
                out.picture = coded;
                let head = find(track, &[b"tkhd"]).unwrap_or_default();
                let more = if head.first() == Some(&1) { 12 } else { 0 };
                let (width, height) = (four(head, 76 + more) >> 16, four(head, 80 + more) >> 16);
                // A phone held upright stores the picture lying down, and says
                // that it is turned.
                let on_its_side = four(head, 40 + more) == 0 && four(head, 44 + more) != 0;
                let (width, height) = if on_its_side {
                    (height, width)
                } else {
                    (width, height)
                };
                (out.width, out.height) = (
                    Some(width).filter(|w| *w > 0),
                    Some(height).filter(|h| *h > 0),
                );
            }
            b"soun" if out.sound.is_none() => out.sound = coded,
            _ => {}
        }
    }
    out.title = find(moov, &[b"udta", b"meta"])
        .and_then(|meta| find(meta.get(4..)?, &[b"ilst", b"\xa9nam", b"data"]))
        .and_then(|data| Some(String::from_utf8_lossy(data.get(8..)?).trim().to_owned()))
        .filter(|t| !t.is_empty());
    out
}
