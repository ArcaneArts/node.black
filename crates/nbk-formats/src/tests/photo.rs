use super::archive::zip;
use crate::media::{self, Media};
use crate::photo::{Photo, read, thumbnail};
use crate::{Error, Limit};
use exif::{Field, In, Rational, Tag, Value, experimental::Writer};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;

/// Red on the left and blue on the right, so one can tell which way up it is.
fn painted(width: u32, height: u32, clear: bool) -> DynamicImage {
    let mut out = RgbaImage::from_pixel(width, height, Rgba([200, 0, 0, 255]));
    for (x, _, pixel) in out.enumerate_pixels_mut() {
        if x >= width / 2 {
            *pixel = Rgba([0, 0, 200, if clear { 0 } else { 255 }]);
        }
    }
    out.into()
}

fn saved(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let picture = match format {
        ImageFormat::Jpeg => DynamicImage::from(picture.to_rgb8()),
        _ => picture.clone(),
    };
    picture.write_to(&mut out, format).unwrap();
    out.into_inner()
}

/// A photo from a phone that was held on its side.
pub fn photo() -> Vec<u8> {
    let field = |tag, value| Field {
        tag,
        ifd_num: In::PRIMARY,
        value,
    };
    let text = |text: &str| Value::Ascii(vec![text.as_bytes().to_vec()]);
    let degrees = |a, b| {
        Value::Rational(vec![
            Rational { num: a, denom: 1 },
            Rational { num: b, denom: 1 },
            Rational { num: 0, denom: 1 },
        ])
    };
    let all = [
        field(Tag::Orientation, Value::Short(vec![6])),
        field(Tag::Make, text("Example")),
        field(Tag::Model, text("Phone 9")),
        field(Tag::DateTimeOriginal, text("2026:12:24 12:30:00")),
        field(Tag::GPSLatitude, degrees(52, 30)),
        field(Tag::GPSLatitudeRef, text("N")),
        field(Tag::GPSLongitude, degrees(4, 45)),
        field(Tag::GPSLongitudeRef, text("W")),
    ];
    let mut writer = Writer::new();
    all.iter().for_each(|f| writer.push_field(f));
    let mut notes = Cursor::new(Vec::new());
    writer.write(&mut notes, false).unwrap();
    let notes = [b"Exif\0\0".as_slice(), &notes.into_inner()].concat();
    let picture = saved(&painted(400, 200, false), ImageFormat::Jpeg);
    let mut out = picture[..2].to_vec();
    out.extend([0xff, 0xe1]);
    out.extend((notes.len() as u16 + 2).to_be_bytes());
    out.extend(notes);
    out.extend(&picture[2..]);
    out
}

#[test]
fn reads_what_a_photo_says() {
    let found = read(Cursor::new(photo())).unwrap();
    let expected = Photo {
        width: 200,
        height: 400,
        turned: true,
        taken: Some("2026-12-24T12:30:00".into()),
        camera: Some("Example Phone 9".into()),
        place: Some((52.5, -4.75)),
    };
    assert_eq!(found, expected);
    assert_eq!(
        read(Cursor::new(b"hello")),
        Err(Error::not_that("a picture"))
    );
}

#[test]
fn a_small_copy_is_the_right_way_up() {
    let small = thumbnail(Cursor::new(photo()), 100).unwrap();
    assert_eq!((small.about.width, small.about.height), (50, 100));
    assert_eq!(small.about.media, "image/jpeg");
    let small = image::load_from_memory(&small.bytes).unwrap().to_rgb8();
    // What was on the left is at the top.
    assert!(small.get_pixel(25, 10).0[0] > 150 && small.get_pixel(25, 90).0[2] > 150);
}

#[test]
fn every_kind_of_picture_gets_smaller_or_stays() {
    for format in [
        ImageFormat::Png,
        ImageFormat::Gif,
        ImageFormat::WebP,
        ImageFormat::Bmp,
        ImageFormat::Tiff,
    ] {
        let file = saved(&painted(300, 200, false), format);
        let found = read(Cursor::new(&file)).unwrap();
        assert_eq!((found.width, found.height), (300, 200), "{format:?}");
        let small = thumbnail(Cursor::new(&file), 60).unwrap();
        assert_eq!(
            (small.about.width, small.about.height),
            (60, 40),
            "{format:?}"
        );
    }
    let clear = thumbnail(
        Cursor::new(saved(&painted(40, 40, true), ImageFormat::Png)),
        100,
    )
    .unwrap();
    assert_eq!(
        (clear.about.width, clear.about.media.as_str()),
        (40, "image/png")
    );
}

#[test]
fn a_document_may_bring_its_own_picture() {
    let picture = saved(&painted(300, 200, false), ImageFormat::Jpeg);
    let pages = zip(&[("Index/Document.iwa", b"x"), ("preview.jpg", &picture)]);
    let small = thumbnail(Cursor::new(&pages), 60).unwrap();
    assert_eq!((small.about.width, small.about.height), (60, 40));
    let none = thumbnail(Cursor::new(zip(&[("a.txt", b"hello")])), 60);
    assert_eq!(
        none,
        Err(Error::unsupported("a small picture of this file"))
    );
    assert!(thumbnail(Cursor::new(b"hello"), 60).is_err());
}

#[test]
fn a_picture_that_claims_to_be_huge_is_refused() {
    let mut file = saved(&painted(8, 8, false), ImageFormat::Png);
    // The size stands right after the word for the first part.
    file[16..20].copy_from_slice(&200_000_u32.to_be_bytes());
    file[20..24].copy_from_slice(&200_000_u32.to_be_bytes());
    let mut sum = flate2::Crc::new();
    sum.update(&file[12..29]);
    file[29..33].copy_from_slice(&sum.sum().to_be_bytes());
    assert_eq!(
        thumbnail(Cursor::new(&file), 60),
        Err(Error::too_much(Limit::Memory))
    );
}

/// A box: its length, its name, and what is in it.
fn boxed(name: &[u8], inside: &[u8]) -> Vec<u8> {
    let long = (inside.len() as u32 + 8).to_be_bytes();
    [&long, name, inside].concat()
}

fn numbers(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|n| n.to_be_bytes()).collect()
}

/// A film of 2.5 seconds, taken with a phone held upright.
pub fn film() -> Vec<u8> {
    let kind = |kind: &[u8]| boxed(b"hdlr", &[&[0; 8], kind, &[0; 12]].concat());
    let store = |coded: &[u8]| {
        let entry = boxed(coded, &[0; 8]);
        boxed(
            b"minf",
            &boxed(
                b"stbl",
                &boxed(b"stsd", &[numbers(&[0, 1]), entry].concat()),
            ),
        )
    };
    let track = |about: &[u8], coded: &[u8]| {
        // Turned by a quarter, and 1920 wide by 1080 high before that.
        let turn = [0, 0x1_0000, 0, 0xffff_0000, 0, 0, 0, 0, 0x4000_0000];
        let head = [
            numbers(&[0; 10]),
            numbers(&turn),
            numbers(&[1920 << 16, 1080 << 16]),
        ]
        .concat();
        let media = [kind(about), store(coded)].concat();
        boxed(
            b"trak",
            &[boxed(b"tkhd", &head), boxed(b"mdia", &media)].concat(),
        )
    };
    let made = 2_082_844_800 + 1_798_111_800;
    let head = boxed(b"mvhd", &numbers(&[0, made, made, 1000, 2500]));
    let name = boxed(
        b"ilst",
        &boxed(
            b"\xa9nam",
            &boxed(b"data", &[&[0; 8], b"Film".as_slice()].concat()),
        ),
    );
    let name = boxed(b"udta", &boxed(b"meta", &[vec![0; 4], name].concat()));
    let all = [head, track(b"vide", b"hvc1"), track(b"soun", b"mp4a"), name].concat();
    // The film itself comes first, as phones write it.
    [
        boxed(b"ftyp", b"isom\0\0\0\0"),
        boxed(b"mdat", &[7; 5000]),
        boxed(b"moov", &all),
    ]
    .concat()
}

#[test]
fn reads_what_a_film_says() {
    let found = media::read(Cursor::new(film())).unwrap();
    let expected = Media {
        seconds: Some(2.5),
        width: Some(1080),
        height: Some(1920),
        picture: Some("hvc1".into()),
        sound: Some("mp4a".into()),
        title: Some("Film".into()),
        taken: Some("2026-12-24T11:30:00Z".into()),
        ..Media::default()
    };
    assert_eq!(found, expected);
    let whole = film();
    for end in 0..whole.len() - 1 {
        let _ = media::read(Cursor::new(&whole[..end]));
    }
}

#[test]
fn reads_what_a_web_film_says() {
    let part = |name: &[u8], inside: &[u8]| {
        [
            name,
            &[0x40 | (inside.len() >> 8) as u8, inside.len() as u8],
            inside,
        ]
        .concat()
    };
    let about = [
        part(&[0x2a, 0xd7, 0xb1], &1_000_000_u32.to_be_bytes()),
        part(&[0x44, 0x89], &1500_f64.to_be_bytes()),
        part(&[0x7b, 0xa9], b"Film"),
    ]
    .concat();
    let picture = part(
        &[0xe0],
        &[part(&[0xb0], &[2, 0x80]), part(&[0xba], &[1, 0x68])].concat(),
    );
    let track = part(
        &[0xae],
        &[part(&[0x83], &[1]), part(&[0x86], b"V_VP9"), picture].concat(),
    );
    let all = [
        part(&[0x15, 0x49, 0xa9, 0x66], &about),
        part(&[0x16, 0x54, 0xae, 0x6b], &track),
    ]
    .concat();
    let file = [
        part(&[0x1a, 0x45, 0xdf, 0xa3], b""),
        part(&[0x18, 0x53, 0x80, 0x67], &all),
    ]
    .concat();
    let found = media::read(Cursor::new(file)).unwrap();
    assert_eq!(
        (found.seconds, found.width, found.height),
        (Some(1.5), Some(640), Some(360))
    );
    assert_eq!(
        (found.picture.as_deref(), found.title.as_deref()),
        (Some("vp9"), Some("Film"))
    );
}
