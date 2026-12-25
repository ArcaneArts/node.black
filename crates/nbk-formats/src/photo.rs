//! Pictures as people take them: how large they are, which way up, when they were taken, and a small
//! copy to show in a list.

use crate::archive::zip::Zip;
use crate::source::ReadSeek;
use crate::{Error, Result, draw, media};
use image::codecs::{jpeg::JpegEncoder, png::PngEncoder};
use image::{DynamicImage, ImageEncoder};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Seek};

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

/// Reads what a picture says about itself, without unpacking it.
pub fn read(file: impl ReadSeek) -> Result<Photo> {
    let mut file = BufReader::new(file);
    file.rewind()?;
    let size = match draw::size(&mut file)? {
        Some(size) => size,
        None => {
            file.rewind()?;
            let size = imagesize::reader_size(&mut file).ok();
            // A Windows bitmap may be stored from the top down, and says so with a
            // height below zero.
            let side = |n: usize| (n as u32).cast_signed().unsigned_abs();
            match size {
                Some(size) => (side(size.width), side(size.height)),
                None => draw::measure(&mut file)?,
            }
        }
    };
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
    let (mut width, mut height) = size;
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
pub fn thumbnail(file: impl ReadSeek, side: u32) -> Result<Small> {
    let side = side.clamp(16, 2048);
    let drawn = draw::draw(&to_look_at(file)?)?;
    let picture = fit(drawn.picture, side);
    saved(&picture, drawn.colors, false)
}

/// A copy that every browser can show, for a device that cannot show the picture
/// itself. It is as large as the picture, unless a side has more than `side`
/// pixels. One with few of them stays exactly as it is, for whoever looks at each.
pub fn preview(file: impl ReadSeek, side: u32) -> Result<Small> {
    let drawn = draw::draw(&to_look_at(file)?)?;
    let picture = fit(drawn.picture, side.clamp(16, 8192));
    let few = u64::from(picture.width()) * u64::from(picture.height()) <= FEW;
    saved(&picture, drawn.colors, few)
}

/// A picture with fewer pixels than this is a drawing or a texture more often than
/// a photo, and takes little room without losing anything.
const FEW: u64 = 512 * 512;

/// The picture in a file, or the file itself if it is one.
fn to_look_at(mut file: impl ReadSeek) -> Result<Vec<u8>> {
    let none = || Error::unsupported("a small picture of this file");
    let mut all = Vec::new();
    file.rewind()?;
    file.read_to_end(&mut all)?;
    if all.starts_with(b"PK\x03\x04") {
        return own_picture(file).ok_or_else(none);
    }
    if draw::can_draw(&all) {
        return Ok(all);
    }
    drop(all);
    media::cover(file)?.ok_or_else(none)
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

/// A picture that is small already stays as it is.
fn fit(picture: DynamicImage, side: u32) -> DynamicImage {
    match picture.width().max(picture.height()) > side {
        true => picture.thumbnail(side, side),
        false => picture,
    }
}

/// As a JPEG, or as a PNG if one can see through it or nothing may get lost.
fn saved(picture: &DynamicImage, colors: Option<Vec<u8>>, exactly: bool) -> Result<Small> {
    let clear = picture.color().has_alpha() && picture.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut bytes = Vec::new();
    // Colors that cannot be kept are no reason to have no picture.
    let media = if clear || exactly {
        let mut encoder = PngEncoder::new(&mut bytes);
        let _ = colors.map(|colors| encoder.set_icc_profile(colors));
        let written = match clear {
            true => DynamicImage::from(picture.to_rgba8()).write_with_encoder(encoder),
            false => DynamicImage::from(picture.to_rgb8()).write_with_encoder(encoder),
        };
        written.map_err(draw::wrong)?;
        "image/png"
    } else {
        let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 85);
        let _ = colors.map(|colors| encoder.set_icc_profile(colors));
        let written = DynamicImage::from(picture.to_rgb8()).write_with_encoder(encoder);
        written.map_err(draw::wrong)?;
        "image/jpeg"
    };
    let about = Thumbnail {
        media: media.into(),
        width: picture.width(),
        height: picture.height(),
    };
    Ok(Small { about, bytes })
}
