//! Times and names, the way each protocol writes them.

use jiff::civil::DateTime;
use jiff::fmt::rfc2822;
use jiff::tz::TimeZone;
use nbk_driver::Time;

fn in_utc(at: DateTime) -> Option<Time> {
    Some(TimeZone::UTC.to_timestamp(at).ok()?.as_millisecond())
}

/// `2026-12-24T12:30:00.000Z`, as S3 writes it.
pub fn iso(text: &str) -> Option<Time> {
    Some(
        text.trim()
            .parse::<jiff::Timestamp>()
            .ok()?
            .as_millisecond(),
    )
}

/// `Thu, 24 Dec 2026 12:30:00 GMT`, as web servers write it.
pub fn web(text: &str) -> Option<Time> {
    let text = text.trim().replace("GMT", "+0000");
    let found = rfc2822::DateTimeParser::new().parse_timestamp(&text);
    Some(found.ok()?.as_millisecond())
}

/// `20261224123000` with perhaps `.123` behind it, as FTP writes it.
pub fn digits(text: &str) -> Option<Time> {
    let text = text.trim().split('.').next()?;
    in_utc(DateTime::strptime("%Y%m%d%H%M%S", text).ok()?)
}

/// `20261224T123000Z`, as a signature for S3 wants it.
pub fn stamp(now: Time) -> String {
    let at = jiff::Timestamp::from_millisecond(now).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    at.strftime("%Y%m%dT%H%M%SZ").to_string()
}

/// Writes a text so that nothing in it means anything in a web address. With
/// `slashes` they stay.
pub fn in_an_address(text: &str, slashes: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        let plain = byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
        if plain || slashes && byte == b'/' {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The other way round. What makes no sense stays as it is.
pub fn from_an_address(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::with_capacity(bytes.len()), 0);
    while at < bytes.len() {
        let two = text.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        match two.and_then(|two| u8::from_str_radix(two, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// The name something has while it arrives. The same for the same contents, so
/// that whoever tries again finds what is there of it.
pub fn part_name(sha256: &str) -> String {
    format!(".nbk-{}.part", &sha256[..sha256.len().min(24)])
}

/// Whether something is only on its way, so that it is nobody's file yet.
pub fn is_part(name: &str) -> bool {
    let inside = name
        .strip_prefix(".nbk-")
        .and_then(|n| n.strip_suffix(".part"));
    inside.is_some_and(|inside| inside.len() == 24 && inside.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The folder something is in, and its name there.
pub fn split(at: &str) -> (&str, &str) {
    at.rsplit_once('/').unwrap_or(("", at))
}

/// Puts a name after the way to its folder.
pub fn join(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_kind_of_time() {
        let at = 1_798_115_400_000;
        assert_eq!(iso("2026-12-24T12:30:00.000Z"), Some(at));
        assert_eq!(web("Thu, 24 Dec 2026 12:30:00 GMT"), Some(at));
        assert_eq!(digits("20261224123000"), Some(at));
        assert_eq!(digits("20261224123000.250"), Some(at));
        assert_eq!(stamp(at), "20261224T123000Z");
        for bad in ["", "yesterday", "2026"] {
            assert_eq!(
                (iso(bad), web(bad), digits(bad)),
                (None, None, None),
                "{bad}"
            );
        }
    }

    #[test]
    fn writes_names_so_that_they_come_back() {
        for name in ["a b.txt", "100%.md", "ü/é+&=?#", "%41", "日本"] {
            assert_eq!(from_an_address(&in_an_address(name, true)), name);
            assert!(!in_an_address(name, false).contains('/'));
        }
        assert_eq!(in_an_address("a b/~c", true), "a%20b/~c");
        assert_eq!(from_an_address("50%"), "50%");
    }

    #[test]
    fn knows_what_is_on_its_way() {
        let name = part_name("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(is_part(&name));
        for other in [".nbk-notes.part", "plan.part", ".nbk-ba78.part"] {
            assert!(!is_part(other), "{other}");
        }
    }
}
