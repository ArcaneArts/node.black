//! Archives, which Office files are as well.

use jiff::civil::Date;
use std::io::Write;

/// Packs files into one archive. Names can have folders in them.
pub fn zip(files: &[(&str, &[u8])], day: Date) -> Vec<u8> {
    let files = files.iter().map(|(name, bytes)| (*name, *bytes, day));
    zip_dated(&files.collect::<Vec<_>>())
}

/// The same, with a day for each file.
pub fn zip_dated(files: &[(&str, &[u8], Date)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut list = Vec::new();
    let u16_ = |n: usize| (n as u16).to_le_bytes();
    let u32_ = |n: usize| (n as u32).to_le_bytes();
    // 16:20, in steps of two seconds.
    let time = 16 << 11 | 20 << 5;
    for (name, bytes, day) in files {
        let since_1980 = usize::from(day.year().unsigned_abs()).saturating_sub(1980);
        let (month, date) = (day.month().unsigned_abs(), day.day().unsigned_abs());
        let day = since_1980 << 9 | usize::from(month) << 5 | usize::from(date);
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        let mut packed = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
        let packed = packed
            .write_all(bytes)
            .and_then(|()| packed.finish())
            .expect("memory takes every byte");
        // What is the same in front of the file and in the list at the end.
        let mut about = Vec::new();
        about.extend(u16_(20));
        // The name is UTF-8.
        about.extend(u16_(1 << 11));
        about.extend(u16_(8));
        about.extend(u16_(time));
        about.extend(u16_(day));
        about.extend(crc.sum().to_le_bytes());
        about.extend(u32_(packed.len()));
        about.extend(u32_(bytes.len()));
        about.extend(u16_(name.len()));
        about.extend(u16_(0));
        let start = out.len();
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(packed);
        list.extend(b"PK\x01\x02");
        list.extend(u16_(20));
        list.extend(&about);
        list.extend([0; 10]);
        list.extend(u32_(start));
        list.extend(name.as_bytes());
    }
    let start = out.len();
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(u16_(files.len()));
    out.extend(u16_(files.len()));
    out.extend(u32_(list.len()));
    out.extend(u32_(start));
    out.extend(u16_(0));
    out
}
