//! Unpacking a picture, also one that browsers cannot show: photos of an iPhone,
//! the files of cameras, TIFF, Photoshop and what games keep textures in.

use crate::picture::{self, PIXELS};
use crate::source::ReadSeek;
use crate::{Error, Limit, Result};
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader};
use image::{GrayImage, RgbImage, RgbaImage, metadata::Orientation};
use memchr::memmem;
use std::io::{BufReader, Cursor, Read};

/// The longest side of a picture that is unpacked.
const LONGEST: u32 = 30_000;
/// How much memory unpacking one may take.
const MEMORY: u64 = 400 << 20;

/// An unpacked picture, the right way up.
pub(crate) struct Drawn {
    pub picture: DynamicImage,
    /// What its numbers mean, as an ICC profile. Without it the colors of an iPhone
    /// look dull.
    pub colors: Option<Vec<u8>>,
}

impl Drawn {
    fn of(picture: impl Into<DynamicImage>) -> Self {
        Self {
            picture: picture.into(),
            colors: None,
        }
    }
}

/// What a picture is that browsers do not know, by its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Other {
    /// HEIF, with HEVC inside.
    Heic,
    /// The file of a camera, which has a JPEG inside to look at.
    Raw,
    Photoshop,
    Targa,
}

pub(crate) fn other(bytes: &[u8]) -> Option<Other> {
    let is = |at: usize, what: &[u8]| bytes.get(at..at + what.len()) == Some(what);
    let raw: [&[u8]; 7] = [
        b"FUJIFILMCCD-RAW",
        b"IIRO",
        b"IIRS",
        b"MMOR",
        b"IIU\0",
        b"\0MRM",
        b"FOVb",
    ];
    match () {
        () if is(4, b"ftypcrx ") => Some(Other::Raw),
        () if is(4, b"ftyp") && is_heic(bytes) => Some(Other::Heic),
        () if raw.iter().any(|raw| is(0, raw)) || is_raw_tiff(bytes) => Some(Other::Raw),
        () if is(0, b"8BPS\0\x01") || is(0, b"8BPS\0\x02") => Some(Other::Photoshop),
        () if is_targa(bytes) => Some(Other::Targa),
        () => None,
    }
}

fn is_heic(bytes: &[u8]) -> bool {
    let brand = bytes.get(8..12).unwrap_or_default();
    [
        b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"mif1", b"msf1",
    ]
    .iter()
    .any(|one| brand == *one)
}

/// Many cameras write a TIFF whose first picture is tiny, or not one at all. They
/// say so in the first list of what is in it.
fn is_raw_tiff(bytes: &[u8]) -> bool {
    let large = match bytes.get(..4) {
        Some(b"II*\0") => false,
        Some(b"MM\0*") => true,
        _ => return false,
    };
    let two = |at: usize| {
        let b = bytes.get(at..at.checked_add(2)?)?;
        Some(if large {
            u16::from_be_bytes([b[0], b[1]])
        } else {
            u16::from_le_bytes([b[0], b[1]])
        })
    };
    let four = |at: usize| {
        Some(match large {
            true => u32::from(two(at)?) << 16 | u32::from(two(at.checked_add(2)?)?),
            false => u32::from(two(at.checked_add(2)?)?) << 16 | u32::from(two(at)?),
        })
    };
    // Canon has two letters of its own there.
    if bytes.get(8..10) == Some(b"CR") {
        return true;
    }
    let raw = || {
        let list = four(4)? as usize;
        for n in 0..usize::from(two(list)?.min(200)) {
            let at = list.checked_add(2 + n * 12)?;
            let value = || four(at + 8);
            match two(at)? {
                // The version of DNG, and how Sony, Nikon and Pentax pack.
                0xc612 => return Some(true),
                0x0103 if matches!(value()? & 0xffff, 0x7fff | 0x8799 | 0xffff) => {
                    return Some(true);
                }
                _ => {}
            }
        }
        // A smaller copy first, and the real one in a list of its own.
        let has = |tag: u16| {
            (0..usize::from(two(list).unwrap_or(0).min(200)))
                .any(|n| two(list + 2 + n * 12) == Some(tag))
        };
        Some(has(0x014a) && (has(0x00fe) || has(0x0201)) && has(0x010f))
    };
    raw().unwrap_or(false)
}

/// Targa has nothing at its start that says what it is, so everything there has to
/// make sense.
fn is_targa(bytes: &[u8]) -> bool {
    let Some(head) = bytes.get(..18) else {
        return false;
    };
    let two = |at: usize| u32::from(u16::from_le_bytes([head[at], head[at + 1]]));
    let (mapped, kind, bits) = (head[1], head[2], head[16]);
    let kinds = match mapped {
        0 => matches!(kind, 2 | 3 | 10 | 11),
        1 => matches!(kind, 1 | 9),
        _ => false,
    };
    let map = match mapped {
        1 => matches!(head[7], 15 | 16 | 24 | 32) && two(5) > 0,
        _ => head[3..8] == [0; 5],
    };
    let (wide, high) = (two(12), two(14));
    kinds
        && map
        && matches!(bits, 8 | 15 | 16 | 24 | 32)
        && wide > 0
        && high > 0
        && head[17] & 0xc0 == 0
}

/// Unpacks a picture, whichever kind it is.
pub(crate) fn draw(bytes: &[u8]) -> Result<Drawn> {
    match other(bytes) {
        Some(Other::Heic) => heic(bytes),
        Some(Other::Raw) => camera(bytes),
        Some(Other::Photoshop) => photoshop(bytes),
        Some(Other::Targa) => known(bytes, Some(ImageFormat::Tga)),
        None => known(bytes, None),
    }
}

/// How large a picture is, where only this knows. Reads all of the file of a
/// camera, because what there is to look at can be anywhere in it.
pub(crate) fn size(file: &mut impl ReadSeek) -> Result<Option<(u32, u32)>> {
    let mut start = Vec::new();
    file.by_ref().take(64 << 10).read_to_end(&mut start)?;
    match other(&start) {
        Some(Other::Targa) => {
            let two = |at: usize| u32::from(u16::from_le_bytes([start[at], start[at + 1]]));
            Ok(Some((two(12), two(14))))
        }
        Some(Other::Raw) => {
            file.read_to_end(&mut start)?;
            let found = to_show(&start).map(|(_, size)| size);
            found.map(Some).ok_or_else(|| Error::not_that("a picture"))
        }
        _ => Ok(None),
    }
}

/// How large a picture is that only the library for unpacking knows.
pub(crate) fn measure(file: &mut impl ReadSeek) -> Result<(u32, u32)> {
    let not = |_| Error::not_that("a picture");
    file.rewind()?;
    let reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
    reader.into_dimensions().map_err(not)
}

/// Whether [`draw`] knows it, by its first bytes.
pub(crate) fn can_draw(start: &[u8]) -> bool {
    other(start).is_some()
        || image::guess_format(start).is_ok_and(|format| format.reading_enabled())
}

fn known(bytes: &[u8], format: Option<ImageFormat>) -> Result<Drawn> {
    let mut reader = match format {
        Some(format) => ImageReader::with_format(Cursor::new(bytes), format),
        None => ImageReader::new(Cursor::new(bytes)).with_guessed_format()?,
    };
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LONGEST), Some(LONGEST));
    limits.max_alloc = Some(MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(wrong)?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let colors = decoder.icc_profile().ok().flatten();
    let mut picture = DynamicImage::from_decoder(decoder).map_err(wrong)?;
    picture.apply_orientation(turned);
    Ok(Drawn { picture, colors })
}

pub(crate) fn wrong(e: ImageError) -> Error {
    match e {
        ImageError::Limits(_) => Error::too_much(Limit::Memory),
        ImageError::Unsupported(_) => Error::unsupported("a picture of this kind"),
        other => Error::damaged(other.to_string()),
    }
}

fn heic(bytes: &[u8]) -> Result<Drawn> {
    use heic::{DecoderConfig, HeicError, Limits, PixelLayout};
    let mut limits = Limits::default();
    (limits.max_width, limits.max_height) = (Some(LONGEST.into()), Some(LONGEST.into()));
    limits.max_pixels = Some(PIXELS);
    limits.max_memory_bytes = Some(MEMORY);
    let decoder = DecoderConfig::new();
    let drawn = decoder.decode_request(bytes);
    let drawn = drawn
        .with_output_layout(PixelLayout::Rgba8)
        .with_limits(&limits);
    let drawn = drawn.decode().map_err(|e| match e.error() {
        HeicError::LimitExceeded(_) | HeicError::OutOfMemory => Error::too_much(Limit::Memory),
        HeicError::Unsupported(_) | HeicError::UnsupportedCodec(_) => {
            Error::unsupported("a photo that is packed like this")
        }
        other => Error::damaged(other.to_string()),
    })?;
    let picture = RgbaImage::from_raw(drawn.width, drawn.height, drawn.data);
    let picture = picture.ok_or_else(|| Error::damaged("its size makes no sense"))?;
    Ok(Drawn {
        colors: decoder.extract_icc(bytes).ok().flatten(),
        picture: picture.into(),
    })
}

/// Unpacking what the sensor saw is a craft of its own for every camera. All of
/// them put a finished picture beside it, for their own screen, and the largest of
/// those is as large as the photo or nearly.
fn camera(bytes: &[u8]) -> Result<Drawn> {
    let none = || Error::unsupported("the file of this camera");
    let (at, _) = to_show(bytes).ok_or_else(none)?;
    let mut drawn = known(&bytes[at..], Some(ImageFormat::Jpeg))?;
    // Some say only outside of it which way up the camera was.
    let inside = turned(&bytes[at..]);
    if let (None, Some(outside)) = (inside, turned(bytes)) {
        drawn.picture.apply_orientation(outside);
    }
    Ok(drawn)
}

/// Where the largest JPEG in a file starts, and its size.
fn to_show(bytes: &[u8]) -> Option<(usize, (u32, u32))> {
    let found = memmem::find_iter(bytes, b"\xff\xd8\xff").take(20_000);
    let found = found.filter_map(|at| Some((at, picture::jpeg_to_show(&bytes[at..])?)));
    found.max_by_key(|(_, (wide, high))| u64::from(*wide) * u64::from(*high))
}

/// Which way up the camera was, if a file says so.
fn turned(bytes: &[u8]) -> Option<Orientation> {
    let notes = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(bytes));
    let notes = notes.or_else(|e| e.distill_partial_result(|_| {})).ok()?;
    let field = notes.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?;
    Orientation::from_exif(u8::try_from(field.value.get_uint(0)?).ok()?)
}

/// The picture of all layers together, which Photoshop puts at the end for programs
/// that know nothing about layers. One color after the other, each for all of the
/// picture.
fn photoshop(bytes: &[u8]) -> Result<Drawn> {
    let short = || Error::damaged("it stops halfway");
    let number = |at: usize, long: usize| {
        let part = bytes.get(at..at.checked_add(long)?)?;
        Some(part.iter().fold(0_u64, |n, b| n << 8 | u64::from(*b)))
    };
    let head = || {
        Some([
            number(4, 2)?,
            number(12, 2)?,
            number(22, 2)?,
            number(24, 2)?,
        ])
    };
    let [version, channels, depth, mode] = head().ok_or_else(short)?;
    let (high, wide) = number(14, 4).zip(number(18, 4)).ok_or_else(short)?;
    if wide == 0 || high == 0 || wide * high > PIXELS {
        return Err(Error::too_much(Limit::Memory));
    }
    // Gray, red with green and blue, and what printers use.
    let colors = match mode {
        1 | 8 => 1,
        3 => 3,
        4 => 4,
        _ => 0,
    };
    if colors == 0 || channels < colors || channels > 56 || !matches!(depth, 8 | 16) {
        return Err(Error::unsupported("a picture with these colors"));
    }
    // Large ones have longer numbers.
    let large = version == 2;
    let mut at = 26_usize;
    for long in [4, 4, if large { 8 } else { 4 }] {
        let skip = number(at, long).and_then(|n| usize::try_from(n).ok());
        at = skip
            .and_then(|n| at.checked_add(long)?.checked_add(n))
            .ok_or_else(short)?;
    }
    let packed = number(at, 2).ok_or_else(short)?;
    at += 2;
    let (wide, high, colors) = (wide as usize, high as usize, colors as usize);
    let each = depth as usize / 8;
    let row = wide * each;
    // How long each row is comes first, if they are packed.
    let count = if large { 4 } else { 2 };
    let mut lengths = at;
    if packed == 1 {
        at += high * channels as usize * count;
    } else if packed != 0 {
        return Err(Error::unsupported("the way this picture is packed"));
    }
    let mut out = vec![0_u8; wide * high * colors];
    let mut line = Vec::with_capacity(row);
    for color in 0..colors {
        for y in 0..high {
            line.clear();
            let long = match packed {
                1 => number(lengths, count).ok_or_else(short)? as usize,
                _ => row,
            };
            lengths += count;
            let end = at.checked_add(long).ok_or_else(short)?;
            let from = bytes.get(at..end).ok_or_else(short)?;
            match packed {
                1 => unroll(from, row, &mut line),
                _ => line.extend(from),
            }
            at = end;
            line.resize(row, 0);
            let start = y * wide * colors + color;
            let pixels = out[start..].iter_mut().step_by(colors);
            for (pixel, value) in pixels.zip(line.chunks_exact(each)) {
                *pixel = value[0];
            }
        }
    }
    let (w, h) = (wide as u32, high as u32);
    let none = || Error::damaged("its size makes no sense");
    Ok(match colors {
        1 => Drawn::of(GrayImage::from_raw(w, h, out).ok_or_else(none)?),
        3 => Drawn::of(RgbImage::from_raw(w, h, out).ok_or_else(none)?),
        _ => {
            // Without the profile of a printer this is only close.
            let mix = |ink: u8, black: u8| (u16::from(ink) * u16::from(black) / 255) as u8;
            let rgb = out
                .chunks_exact(4)
                .flat_map(|p| [0, 1, 2].map(|i| mix(p[i], p[3])));
            Drawn::of(RgbImage::from_raw(w, h, rgb.collect()).ok_or_else(none)?)
        }
    })
}

/// One row: a number, and then as many bytes as they are, or one of them many
/// times.
fn unroll(mut from: &[u8], row: usize, into: &mut Vec<u8>) {
    while let [head, rest @ ..] = from
        && into.len() < row
    {
        let head = head.cast_signed();
        from = match (head, rest) {
            (-128, rest) => rest,
            (0.., rest) => {
                let long = (head as usize + 1).min(rest.len());
                into.extend(&rest[..long]);
                &rest[long..]
            }
            (_, [value, rest @ ..]) => {
                let times = (1 - isize::from(head)).unsigned_abs();
                into.extend(std::iter::repeat_n(*value, times));
                rest
            }
            (_, []) => return,
        };
    }
    into.truncate(row);
}
