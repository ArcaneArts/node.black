//! `.webm` and `.mkv`. Like boxes in boxes, with numbers for names, and lengths
//! that take as few bytes as they need.

use super::Media;
use crate::source::ReadSeek;
use crate::{Error, Result};
use std::io::{Read, SeekFrom};

/// Where everything about the file is said, before the first picture.
const START: u64 = 4 << 20;

pub(super) fn read(mut file: impl ReadSeek) -> Result<Media> {
    file.seek(SeekFrom::Start(0))?;
    let mut start = Vec::new();
    file.take(START).read_to_end(&mut start)?;
    let mut out = Media::default();
    let (mut scale, mut long) = (1_000_000.0, None);
    for (name, segment) in parts(&start) {
        if name != 0x1853_8067 {
            continue;
        }
        for (name, inside) in parts(segment) {
            match name {
                0x1549_a966 => {
                    for (name, value) in parts(inside) {
                        match name {
                            0x2a_d7b1 => scale = whole(value) as f64,
                            0x4489 => long = Some(real(value)),
                            0x7ba9 => out.title = text(value),
                            // Nanoseconds since 2001.
                            0x4461 => {
                                let since = whole(value) as i64 / 1_000_000_000;
                                let at =
                                    jiff::Timestamp::from_second(since.saturating_add(978_307_200));
                                out.taken = at.ok().map(|t| t.to_string());
                            }
                            _ => {}
                        }
                    }
                }
                0x1654_ae6b => {
                    for (_, track) in parts(inside).filter(|(name, _)| *name == 0xae) {
                        about(track, &mut out);
                    }
                }
                _ => {}
            }
        }
    }
    let seconds = long.map(|l: f64| l * scale / 1e9);
    out.seconds = seconds.filter(|s| s.is_finite() && *s > 0.0);
    match out == Media::default() {
        true => Err(Error::damaged("it stops before it says what it is")),
        false => Ok(out),
    }
}

fn about(track: &[u8], out: &mut Media) {
    let (mut kind, mut coded) = (0, None);
    for (name, value) in parts(track) {
        match name {
            0x83 => kind = whole(value),
            0x86 => {
                coded = text(value).map(|t| {
                    t.trim_start_matches(['V', 'A'])
                        .trim_start_matches('_')
                        .to_lowercase()
                })
            }
            0xe0 => {
                for (name, value) in parts(value) {
                    match name {
                        0xb0 => out.width = u32::try_from(whole(value)).ok(),
                        0xba => out.height = u32::try_from(whole(value)).ok(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    match kind {
        1 if out.picture.is_none() => out.picture = coded,
        2 if out.sound.is_none() => out.sound = coded,
        _ => {}
    }
}

/// A number that says itself how long it is, by its leading zeros. `keep` leaves
/// that mark in, which is how names are written.
fn number(from: &[u8], keep: bool) -> Option<(u64, usize)> {
    let first = *from.first()?;
    let long = first.leading_zeros() as usize + 1;
    let bytes = from.get(..long).filter(|_| long <= 8)?;
    let mut out = if keep {
        u64::from(first)
    } else {
        u64::from(first) & ((1 << (8 - long)) - 1)
    };
    for b in &bytes[1..] {
        out = out << 8 | u64::from(*b);
    }
    Some((out, long))
}

fn parts(mut rest: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
    std::iter::from_fn(move || {
        let (name, a) = number(rest, true)?;
        let (long, b) = number(&rest[a..], false)?;
        let inside = &rest[a + b..];
        // All ones means that nobody knows how long it is.
        let open = long == (1 << (7 * b)) - 1;
        let long = if open {
            inside.len()
        } else {
            usize::try_from(long).ok()?.min(inside.len())
        };
        let (value, after) = inside.split_at(long);
        rest = after;
        Some((name, value))
    })
}

fn whole(value: &[u8]) -> u64 {
    value.iter().take(8).fold(0, |n, b| n << 8 | u64::from(*b))
}

fn real(value: &[u8]) -> f64 {
    match value.len() {
        4 => f64::from(f32::from_bits(whole(value) as u32)),
        8 => f64::from_bits(whole(value)),
        _ => 0.0,
    }
}

fn text(value: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(value)
        .trim_end_matches('\0')
        .trim()
        .to_owned();
    (!text.is_empty()).then_some(text)
}
