//! Names of files as text, and back.

use std::ffi::{OsStr, OsString};

/// A byte that is no text gets a sign from here on, in a part of Unicode that is
/// nobody's. A name that has one of these signs itself is written byte by byte.
#[cfg(unix)]
const ODD: u32 = 0x10_ff00;

#[cfg(unix)]
fn sign(byte: u8) -> char {
    char::from_u32(ODD + u32::from(byte)).unwrap_or(char::REPLACEMENT_CHARACTER)
}

#[cfg(unix)]
fn byte(sign: char) -> Option<u8> {
    u8::try_from(u32::from(sign).checked_sub(ODD)?).ok()
}

/// A name as text. No two names are the same text.
#[cfg(unix)]
pub(super) fn write(name: &OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for chunk in name.as_bytes().utf8_chunks() {
        for c in chunk.valid().chars() {
            match byte(c) {
                None => out.push(c),
                Some(_) => out.extend(c.encode_utf8(&mut [0; 4]).bytes().map(sign)),
            }
        }
        out.extend(chunk.invalid().iter().copied().map(sign));
    }
    out
}

/// The name that was written like this.
#[cfg(unix)]
pub(super) fn read(text: &str) -> OsString {
    use std::os::unix::ffi::OsStringExt;
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match byte(c) {
            Some(byte) => out.push(byte),
            None => out.extend(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    OsString::from_vec(out)
}

#[cfg(not(unix))]
pub(super) fn write(name: &OsStr) -> String {
    name.to_string_lossy().into_owned()
}

#[cfg(not(unix))]
pub(super) fn read(text: &str) -> OsString {
    text.into()
}

/// Whether something can be the name of one file, and nothing else.
pub(super) fn is_one(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    let plain = !bytes.is_empty() && bytes != b"." && bytes != b"..";
    let one = !bytes.iter().any(|byte| matches!(byte, 0 | b'/'));
    plain && one && (!cfg!(windows) || is_one_on_windows(&name.to_string_lossy()))
}

/// There, more signs lead somewhere else, and some names are devices.
fn is_one_on_windows(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |of: &str| {
        let rest = stem.strip_prefix(of);
        rest.is_some_and(|rest| rest.chars().count() == 1 && rest != "0")
    };
    let device = matches!(&*stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT");
    let odd = |c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c);
    !device && !name.contains(odd) && !name.ends_with(['.', ' '])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn every_name_leads_back_to_itself() {
        use std::os::unix::ffi::OsStringExt;
        let own = "a\u{10ff41}b";
        let names = [
            b"notes.md".to_vec(),
            "grün 日本".into(),
            b"caf\xe9.txt".to_vec(),
            vec![0xff, 0xfe, b'x', 0xc3],
            own.into(),
            // What the one before would be, if it was not written byte by byte.
            b"aAb".to_vec(),
            b"a\xf4\x8f\xbd".to_vec(),
        ];
        let mut seen = std::collections::HashSet::new();
        for name in names {
            let name = OsString::from_vec(name);
            let text = write(&name);
            assert_eq!(read(&text), name, "{text:?}");
            assert!(seen.insert(text), "{name:?}");
        }
        assert_eq!(write(OsStr::new("a b.md")), "a b.md");
    }

    #[test]
    fn a_name_is_one_name() {
        for not in ["", ".", "..", "a/b", "/", "../x", "a\0b"] {
            assert!(!is_one(OsStr::new(not)), "{not:?}");
        }
        for fine in ["...", "-rf", "$(reboot)", "a\nb", "; rm -rf ~", " "] {
            assert!(cfg!(windows) || is_one(OsStr::new(fine)), "{fine:?}");
        }
        for not in ["a:b", "NUL", "nul.txt", "com1", "a.", "a ", r"a\b", "a*"] {
            assert!(!is_one_on_windows(not), "{not:?}");
        }
        assert!(is_one_on_windows("console.txt") && is_one_on_windows("com10.txt"));
    }
}
