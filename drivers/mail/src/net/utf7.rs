//! Names of folders. IMAP writes everything but ASCII in a kind of Base64 of its
//! own: `Entw&APw-rfe` is Entwürfe.

use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::{GeneralPurpose, general_purpose::NO_PAD};

const CODE: GeneralPurpose = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);

/// The name a person reads. What cannot be read stays as it is.
pub(crate) fn read(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let Some((code, after)) = after.split_once('-') else {
            return name.to_owned();
        };
        if code.is_empty() {
            out.push('&');
        } else {
            let bytes = CODE.decode(code).unwrap_or_default();
            let units = bytes
                .chunks_exact(2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]));
            match String::from_utf16(&units.collect::<Vec<_>>()) {
                Ok(text) if !text.is_empty() => out.push_str(&text),
                _ => return name.to_owned(),
            }
        }
        rest = after;
    }
    out + rest
}

/// The name a server gets.
pub(crate) fn write(name: &str) -> String {
    let mut out = String::new();
    let mut held: Vec<u8> = Vec::new();
    let flush = |held: &mut Vec<u8>, out: &mut String| {
        if !held.is_empty() {
            out.push_str(&format!("&{}-", CODE.encode(&*held)));
            held.clear();
        }
    };
    for c in name.chars() {
        if (' '..='~').contains(&c) {
            flush(&mut held, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            let mut units = [0; 2];
            for unit in c.encode_utf16(&mut units) {
                held.extend(unit.to_be_bytes());
            }
        }
    }
    flush(&mut held, &mut out);
    out
}

#[test]
fn names_survive() {
    assert_eq!(read("Entw&APw-rfe"), "Entwürfe");
    assert_eq!(write("Entwürfe"), "Entw&APw-rfe");
    for name in ["Q&A", "日本語 mail", "🎂", "plain", "a&-b", "ü&ü"] {
        assert_eq!(read(&write(name)), name);
    }
    for odd in ["&", "&!!!-", "&AA-", "&2D8-"] {
        assert_eq!(read(odd), odd);
    }
}
