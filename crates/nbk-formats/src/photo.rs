//! Pictures as people take them: how large they are, which way up, when they were taken, and a small
//! copy to show in a list.

use crate::archive::zip::Zip;
use crate::source::ReadSeek;
use crate::{Error, Limit, Result, media};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Cursor, Seek};

/// What a picture says about itself.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Photo {
    /// How wide it is the way people see it, in pixels.
    pub width: u32,
    /// How high.
    pub height: u32,
    /// The camera was held on its side, or upside down. Browsers know this and
    /// turn the picture. So does [`thumbnail`].
    pub turned: bool,
    /// When it was taken, on the clock of the camera, such as
    /// `2026-12-24T12:30:00`.
    pub taken: Option<String>,
    /// The camera or the phone.
    pub camera: Option<String>,
    /// Where it was taken: degrees north, and degrees east. Many people do not
    /// know that their pictures say this.
    pub place: Option<(f64, f64)>,
}

/// A small copy of a picture.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Small {
    /// What it is.
    pub about: Thumbnail,
    /// The picture itself.
    pub bytes: Vec<u8>,
}

/// What a small copy is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Thumbnail {
    /// `image/jpeg`, or `image/png` if one can see through it.
    pub media: String,
    /// How wide it is.
    pub width: u32,
    /// How high.
    pub height: u32,
}

/// The longest side of a picture that is unpacked.
const LONGEST: u32 = 30_000;
/// How much memory unpacking one may take.
const MEMORY: u64 = 400 << 20;

/// Reads what a picture says about itself, without unpacking it.
pub fn read(file: impl ReadSeek) -> Result<Photo> {
    let mut file = BufReader::new(file);
    file.rewind()?;
    let size = imagesize::reader_size(&mut file).map_err(|_| Error::not_that("a picture"))?;
    file.rewind()?;
    let notes = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut file);
    // Damaged notes are no reason to refuse a picture.
    let notes = notes.or_else(|e| e.distill_partial_result(|_| {})).ok();
    let text = |tag| {
        let field = notes.as_ref()?.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Ascii(parts) = &field.value else {
            return None;
        };
        let text = String::from_utf8_lossy(parts.first()?)
            .trim()
            .trim_end_matches('\0')
            .to_owned();
        (!text.is_empty()).then_some(text)
    };
    let orientation = notes.as_ref().and_then(|n| {
        n.get_field(exif::Tag::Orientation, exif::In::PRIMARY)?
            .value
            .get_uint(0)
    });
    // A Windows bitmap may be stored from the top down, and says so with a
    // height below zero.
    let side = |n: usize| (n as u32).cast_signed().unsigned_abs();
    let (mut width, mut height) = (side(size.width), side(size.height));
    if matches!(orientation, Some(5..=8)) {
        std::mem::swap(&mut width, &mut height);
    }
    let camera = match (text(exif::Tag::Make), text(exif::Tag::Model)) {
        // `Canon` and `Canon EOS R5`.
        (Some(make), Some(model)) if !model.starts_with(&make) => Some(format!("{make} {model}")),
        (_, Some(model)) => Some(model),
        (make, None) => make,
    };
    let taken = text(exif::Tag::DateTimeOriginal).or_else(|| text(exif::Tag::DateTime));
    let degrees = |tag, side, below| {
        let field = notes.as_ref()?.get_field(tag, exif::In::PRIMARY)?;
        let exif::Value::Rational(parts) = &field.value else {
            return None;
        };
        let part = |i: usize| parts.get(i).map_or(0.0, |r| r.to_f64());
        let value = part(0) + part(1) / 60.0 + part(2) / 3600.0;
        let sign = if text(side).as_deref() == Some(below) {
            -1.0
        } else {
            1.0
        };
        value.is_finite().then_some(value * sign)
    };
    let place = degrees(exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef, "S")
        .zip(degrees(
            exif::Tag::GPSLongitude,
            exif::Tag::GPSLongitudeRef,
            "W",
        ))
        .filter(|(north, east)| {
            north.abs() <= 90.0 && east.abs() <= 180.0 && (*north, *east) != (0.0, 0.0)
        });
    Ok(Photo {
        width,
        height,
        turned: matches!(orientation, Some(2..=8)),
        taken: taken.as_deref().and_then(moment),
        camera,
        place,
    })
}

/// `2026:12:24 12:30:00`.
fn moment(text: &str) -> Option<String> {
    let read = jiff::civil::DateTime::strptime("%Y:%m:%d %H:%M:%S", text.get(..19)?);
    read.ok().map(|at| at.to_string())
}

/// A small copy that fits in a square with sides of this many pixels. Also of a
/// song with a cover, and of a document that has a picture of itself inside.
pub fn thumbnail(mut file: impl ReadSeek, side: u32) -> Result<Small> {
    let none = || Error::unsupported("a small picture of this file");
    let mut start = [0; 12];
    file.rewind()?;
    let read = file.read(&mut start)?;
    file.rewind()?;
    let inside = match &start[..read] {
        [b'P', b'K', 3, 4, ..] => own_picture(file).ok_or_else(none)?,
        start if image::guess_format(start).is_ok() => {
            let mut all = Vec::new();
            file.read_to_end(&mut all)?;
            all
        }
        _ => media::cover(file)?.ok_or_else(none)?,
    };
    shrink(&inside, side.clamp(16, 2048))
}

/// Where programs put a picture of a document inside of it.
fn own_picture(file: impl ReadSeek) -> Option<Vec<u8>> {
    let mut zip = Zip::open(file).ok()?;
    let known = [
        "docProps/thumbnail.jpeg",
        "docProps/thumbnail.png",
        "Thumbnails/thumbnail.png",
        "preview.jpg",
        "QuickLook/Thumbnail.jpg",
        "OEBPS/cover.jpg",
        "OEBPS/images/cover.jpg",
    ];
    let found = known.iter().find_map(|name| zip.find(name))?;
    zip.read(found, 30 << 20).ok()
}

fn shrink(picture: &[u8], side: u32) -> Result<Small> {
    let broken = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => Error::too_much(Limit::Memory),
        image::ImageError::Unsupported(_) => Error::unsupported("a small picture of this kind"),
        other => Error::damaged(other.to_string()),
    };
    let mut reader = ImageReader::new(Cursor::new(picture)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LONGEST), Some(LONGEST));
    limits.max_alloc = Some(MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(broken)?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let whole = DynamicImage::from_decoder(decoder).map_err(broken)?;
    // A picture that is small already stays as it is.
    let mut small = match whole.width().max(whole.height()) > side {
        true => whole.thumbnail(side, side),
        false => whole,
    };
    small.apply_orientation(turned);
    let clear = small.color().has_alpha() && small.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let (small, format, media) = match clear {
        true => (
            DynamicImage::from(small.to_rgba8()),
            ImageFormat::Png,
            "image/png",
        ),
        false => (
            DynamicImage::from(small.to_rgb8()),
            ImageFormat::Jpeg,
            "image/jpeg",
        ),
    };
    let mut out = Cursor::new(Vec::new());
    small.write_to(&mut out, format).map_err(broken)?;
    let about = Thumbnail {
        media: media.into(),
        width: small.width(),
        height: small.height(),
    };
    let bytes = out.into_inner();
    Ok(Small { about, bytes })
}
