//! How large a picture is, without unpacking it.
//!
//! A picture of 48 KB can say that it is 20,000 pixels wide and high. A browser
//! then takes three gigabytes to show it, and one mail can bring ten of those.
//! Showing pictures is left to browsers. We only read what they say first.

/// The most pixels of one picture. The largest cameras in phones make 50
/// million, and four bytes for each of these are 256 MB.
pub const PIXELS: u64 = 64_000_000;

/// The type of a picture, its width and its height, as it says itself. `None`
/// for anything else, also for SVG, which is a page of its own.
pub fn size(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let starts = |with: &[u8]| bytes.starts_with(with);
    let is = |at: usize, what: &[u8]| bytes.get(at..at + what.len()) == Some(what);
    let (kind, (wide, high)) = match () {
        () if starts(b"\x89PNG\r\n\x1a\n") && is(12, b"IHDR") => {
            ("png", (big(bytes, 16, 4)?, big(bytes, 20, 4)?))
        }
        () if starts(b"GIF87a") || starts(b"GIF89a") => {
            ("gif", (small(bytes, 6, 2)?, small(bytes, 8, 2)?))
        }
        () if starts(b"\xff\xd8\xff") => ("jpeg", jpeg(bytes)?),
        () if starts(b"RIFF") && is(8, b"WEBP") => ("webp", webp(bytes)?),
        () if starts(b"BM") => ("bmp", bmp(bytes)?),
        () if is(4, b"ftypavif") || is(4, b"ftypavis") => ("avif", avif(bytes)?),
        () => return None,
    };
    (wide > 0 && high > 0).then_some((kind, wide, high))
}

/// Whether this is a picture that a browser can show without taking all the
/// memory there is.
pub fn fits(bytes: &[u8]) -> bool {
    pixels(bytes).is_some_and(|n| n <= PIXELS)
}

/// How many pixels a picture says it has.
pub(crate) fn pixels(bytes: &[u8]) -> Option<u64> {
    size(bytes).map(|(_, wide, high)| u64::from(wide) * u64::from(high))
}

/// A number with its largest byte first.
fn big(bytes: &[u8], at: usize, long: usize) -> Option<u32> {
    let part = bytes.get(at..at.checked_add(long)?)?;
    Some(part.iter().fold(0, |n, b| n << 8 | u32::from(*b)))
}

/// A number with its smallest byte first.
fn small(bytes: &[u8], at: usize, long: usize) -> Option<u32> {
    let part = bytes.get(at..at.checked_add(long)?)?;
    Some(part.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b)))
}

/// The size of a JPEG that people look at. Cameras also keep what the sensor saw
/// in one, without any loss and with more than eight bits.
pub(crate) fn jpeg_to_show(bytes: &[u8]) -> Option<(u32, u32)> {
    let (kind, bits, size) = jpeg_start(bytes)?;
    let shows = matches!(kind, 0xc0..=0xc2) && bits == 8;
    (shows && size.0 > 0 && size.1 > 0).then_some(size)
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    jpeg_start(bytes).map(|(_, _, size)| size)
}

/// Piece by piece, up to the one that has the size: how it is packed, how many
/// bits each color has, and how large it is.
fn jpeg_start(bytes: &[u8]) -> Option<(u8, u8, (u32, u32))> {
    let mut at = 2;
    loop {
        // Any number of these may stand between two pieces.
        while bytes.get(at)? == &0xff {
            at += 1;
        }
        let kind = bytes.get(at)?;
        match kind {
            0xc0..=0xcf if !matches!(kind, 0xc4 | 0xc8 | 0xcc) => {
                let size = (big(bytes, at + 6, 2)?, big(bytes, at + 4, 2)?);
                return Some((*kind, *bytes.get(at + 3)?, size));
            }
            // These have no length. After the last one there is only picture.
            0x01 | 0xd0..=0xd8 => at += 1,
            0xd9 | 0xda => return None,
            _ => at = at.checked_add(1 + big(bytes, at + 1, 2)?.max(2) as usize)?,
        }
        if bytes.get(at)? != &0xff {
            return None;
        }
    }
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8 " => Some((small(bytes, 26, 2)? & 0x3fff, small(bytes, 28, 2)? & 0x3fff)),
        b"VP8L" => {
            let both = small(bytes, 21, 4)?;
            Some(((both & 0x3fff) + 1, (both >> 14 & 0x3fff) + 1))
        }
        b"VP8X" => Some((small(bytes, 24, 3)? + 1, small(bytes, 27, 3)? + 1)),
        _ => None,
    }
}

fn bmp(bytes: &[u8]) -> Option<(u32, u32)> {
    match small(bytes, 14, 4)? {
        12 => Some((small(bytes, 18, 2)?, small(bytes, 20, 2)?)),
        // Below zero, the picture stands the right way up.
        _ => {
            let side = |at| Some((small(bytes, at, 4)? as i32).unsigned_abs());
            Some((side(18)?, side(22)?))
        }
    }
}

/// The largest of all the sizes in it. A small one stands beside the real one.
fn avif(bytes: &[u8]) -> Option<(u32, u32)> {
    let head = &bytes[..bytes.len().min(64 * 1024)];
    let all = head.windows(4).enumerate().filter(|(_, w)| *w == b"ispe");
    let sizes = all.filter_map(|(at, _)| Some((big(head, at + 8, 4)?, big(head, at + 12, 4)?)));
    sizes.max_by_key(|(wide, high)| u64::from(*wide) * u64::from(*high))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_picture_says() {
        let png = |wide: u32, high: u32| {
            let sides = [wide.to_be_bytes(), high.to_be_bytes()].concat();
            [
                b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(),
                &sides,
                &[1, 0, 0, 0, 0],
            ]
            .concat()
        };
        assert_eq!(size(&png(20, 10)), Some(("png", 20, 10)));
        assert!(fits(&png(8064, 6048)) && !fits(&png(20_000, 20_000)));
        assert!(!fits(&png(u32::MAX, u32::MAX)) && !fits(&png(0, 5)));
        let all: [(&[u8], &str); 8] = [
            (b"GIF89a\x14\0\x0a\0\0\0\0", "gif"),
            (b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc4\0\x02\xff\xc2\0\x0b\x08\0\x0a\0\x14\x03", "jpeg"),
            (b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x14\x40\x0a\x40", "webp"),
            (b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f\x13\x40\x02\0", "webp"),
            (b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0\x13\0\0\x09\0\0", "webp"),
            (b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x28\0\0\0\x14\0\0\0\xf6\xff\xff\xff", "bmp"),
            (b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x0c\0\0\0\x14\0\x0a\0", "bmp"),
            (b"\0\0\0\x20ftypavif..ispe\0\0\0\0\0\0\0\x01\0\0\0\x01ispe\0\0\0\0\0\0\0\x14\0\0\0\x0a", "avif"),
        ];
        for (bytes, kind) in all {
            assert_eq!(size(bytes), Some((kind, 20, 10)), "{kind}");
            // Half of it is none, and no reason to fall over.
            for end in 0..bytes.len() {
                let _ = size(&bytes[..end]);
            }
        }
        for other in [
            b"<svg/>".as_slice(),
            b"",
            b"\xff\xd8\xff\xda\0\x02",
            b"%PDF",
        ] {
            assert_eq!(size(other), None);
        }
    }
}
