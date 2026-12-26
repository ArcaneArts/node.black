//! One DNS record: what somebody typed, made into what goes over the wire.
//!
//! Names are kept the way people read them, whole and without a dot at the end:
//! `mail.example.org`. A name without any dot belongs to the domain, so `mail`
//! means the same. In front of a record stands only what comes before the domain,
//! and `@` for the domain itself.

use hickory_proto::rr::rdata::{A, AAAA, CNAME, MX, NS, NULL, PTR, SRV, TXT};
use hickory_proto::rr::{Name, RData, RecordType};
use nbk_driver::{Error, Record, Result};
use std::net::{Ipv4Addr, Ipv6Addr};

/// Every type somebody can add, the usual ones first.
pub(crate) const TYPES: &[&str] = &[
    "A", "AAAA", "CNAME", "MX", "TXT", "SRV", "CAA", "NS", "PTR", "TLSA", "SSHFP", "HTTPS", "SVCB",
    "NAPTR", "DS",
];

/// The longest text in one record. What fits in a packet over TCP is more, and
/// nobody needs it.
const LONGEST: usize = 8 * 1024;
/// How many bytes one piece of a text can have.
const PIECE: usize = 255;
/// A week. Longer, and a mistake stays with others for longer than that.
const LONGEST_TTL: i64 = 7 * 24 * 60 * 60;

/// A record that makes sense.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Data {
    /// In front of the domain, or `@`.
    pub name: String,
    pub kind: &'static str,
    /// Tidied up, and what is kept.
    pub value: String,
    pub priority: Option<u16>,
    pub ttl: Option<u32>,
    /// The whole name, for the wire.
    pub whole: Name,
    pub wire: RData,
}

fn wrong<T>(field: &str, why: impl Into<String>) -> Result<T> {
    Err(Error::bad_input(field, why))
}

/// Reads the name of a domain, such as `Example.org.`. Gives it in small letters,
/// the way it goes over the wire.
pub(crate) fn domain(text: &str) -> Result<Name> {
    let text = text.trim().trim_end_matches('.');
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    let text = text.trim_end_matches('/');
    if text.is_empty() {
        return wrong("name", "is missing. It looks like example.org");
    }
    let name = host(text).or_else(|why| wrong("name", why))?;
    if name.num_labels() < 2 {
        return wrong("name", "needs an ending, as in example.org");
    }
    Ok(name)
}

/// How a name is shown and kept: whole, and without the dot.
pub(crate) fn plain(name: &Name) -> String {
    let text = name.to_ascii().to_lowercase();
    match text.trim_end_matches('.') {
        "" => ".".into(),
        text => text.to_owned(),
    }
}

/// A whole name that somebody typed. The error is only the end of a sentence.
fn host(text: &str) -> std::result::Result<Name, String> {
    let fits = |c: char| c.is_alphanumeric() || "-_.*/".contains(c);
    if let Some(c) = text.chars().find(|c| !fits(*c)) {
        return Err(match c {
            ' ' => "has a space in it".into(),
            c => format!("cannot have {c:?} in it"),
        });
    }
    if text.split('.').any(str::is_empty) {
        return Err("has two dots without anything between them".into());
    }
    let name = Name::from_utf8(text).map_err(|_| "is not a name".to_owned())?;
    let mut name = name.to_lowercase();
    name.set_fqdn(true);
    match name.len() > 254 {
        true => Err("is too long".into()),
        false => Ok(name),
    }
}

/// The name in front of a record: what is typed there, or the whole name.
pub(crate) fn owner(domain: &Name, text: &str) -> Result<(String, Name)> {
    let text = text.trim().trim_end_matches('.').to_lowercase();
    let own = plain(domain);
    if text.is_empty() || text == "@" || text == own {
        return Ok(("@".into(), domain.clone()));
    }
    let front = text.strip_suffix(&format!(".{own}")).unwrap_or(&text);
    let whole = host(&format!("{front}.{own}")).or_else(|why| wrong("name", why))?;
    if front.split('.').skip(1).any(|label| label == "*") {
        return wrong("name", "can only have a * at the very front");
    }
    let shown = plain(&whole);
    let front = shown.strip_suffix(&format!(".{own}")).unwrap_or(&shown);
    Ok((front.to_owned(), whole))
}

/// A name that a record leads to.
pub(crate) fn target(domain: &Name, text: &str) -> std::result::Result<Name, String> {
    let text = text.trim();
    if text == "@" {
        return Ok(domain.clone());
    }
    if text == "." {
        return Ok(Name::root());
    }
    if text.parse::<Ipv4Addr>().is_ok() || text.parse::<Ipv6Addr>().is_ok() {
        return Err("has to be a name and not an address".into());
    }
    let text = text.trim_end_matches('.');
    let text = text.split_once("://").map_or(text, |(_, rest)| rest);
    match text.contains('.') {
        true => host(text),
        // Nobody means the top of the internet with a name like `mail`.
        false => host(&format!("{text}.{}", plain(domain))),
    }
}

/// Reads what somebody typed.
pub(crate) fn read(
    domain: &Name,
    name: &str,
    kind: &str,
    value: &str,
    priority: Option<i64>,
    ttl: Option<i64>,
) -> Result<Data> {
    let (name, whole) = owner(domain, name)?;
    let typed = kind.trim().to_uppercase();
    let kind = TYPES.iter().find(|known| **known == typed);
    let Some(kind) = kind else {
        return wrong("type", format!("{typed:?} is not a type of record we know"));
    };
    let ttl = match ttl {
        None => None,
        Some(ttl @ 1..=LONGEST_TTL) => u32::try_from(ttl).ok(),
        Some(_) => return wrong("ttl", "has to be between a second and a week"),
    };
    let value = value.trim();
    if value.is_empty() {
        return wrong("value", "is missing");
    }
    if value.len() > LONGEST {
        return wrong("value", "is too long");
    }
    if value
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return wrong("value", "has invisible characters in it");
    }
    let priority = match priority {
        None => None,
        Some(priority) => match u16::try_from(priority) {
            Ok(priority) => Some(priority),
            Err(_) => return wrong("priority", "has to be between 0 and 65535"),
        },
    };
    let (value, priority, wire) =
        by_kind(domain, kind, value, priority).or_else(|(field, why)| wrong(field, why))?;
    Ok(Data {
        name,
        kind,
        value,
        priority,
        ttl,
        whole,
        wire,
    })
}

type Read = (String, Option<u16>, RData);
type No = (&'static str, String);

fn by_kind(
    domain: &Name,
    kind: &str,
    value: &str,
    priority: Option<u16>,
) -> std::result::Result<Read, No> {
    let no = |why: String| ("value", why);
    let leads = |text: &str| target(domain, text).map_err(no);
    // Whoever copies a line from somewhere brings the number along.
    let words: Vec<_> = value.split_whitespace().collect();
    let numbered = |rest: usize| match words.split_first() {
        Some((first, others)) if others.len() == rest => {
            first.parse::<u16>().ok().map(|first| (Some(first), others))
        }
        _ => None,
    };
    Ok(match kind {
        "A" => {
            let ip = value.parse::<Ipv4Addr>().map_err(|_| {
                no(match value.parse::<Ipv6Addr>() {
                    Ok(_) => "is an IPv6 address, which goes in an AAAA record".into(),
                    Err(_) if value.contains(|c: char| c.is_alphabetic()) => {
                        "is a name, which goes in a CNAME record. An A record has an address \
                         such as 192.0.2.1"
                            .into()
                    }
                    Err(_) => "is not an address such as 192.0.2.1".into(),
                })
            })?;
            (ip.to_string(), None, RData::A(A(ip)))
        }
        "AAAA" => {
            let ip = value.parse::<Ipv6Addr>().map_err(|_| {
                no(match value.parse::<Ipv4Addr>() {
                    Ok(_) => "is an IPv4 address, which goes in an A record".into(),
                    Err(_) => "is not an address such as 2001:db8::1".into(),
                })
            })?;
            (ip.to_string(), None, RData::AAAA(AAAA(ip)))
        }
        "CNAME" | "NS" | "PTR" => {
            let to = leads(value)?;
            let wire = match kind {
                "CNAME" => RData::CNAME(CNAME(to.clone())),
                "NS" => RData::NS(NS(to.clone())),
                _ => RData::PTR(PTR(to.clone())),
            };
            (plain(&to), None, wire)
        }
        "MX" => {
            let (priority, to) = match (priority, numbered(1)) {
                (None, Some((first, rest))) => (first, rest[0]),
                (priority, _) => (priority, value),
            };
            let (priority, to) = (priority.unwrap_or(10), leads(to)?);
            let wire = RData::MX(MX::new(priority, to.clone()));
            (plain(&to), Some(priority), wire)
        }
        "SRV" => {
            let (priority, words) = match (priority, numbered(3)) {
                (None, Some((first, rest))) => (first, rest),
                (priority, _) => (priority, &words[..]),
            };
            let shape =
                || no("is written as a weight, a port and a name: 5 5060 calls.example.org".into());
            let [weight, port, to] = words else {
                return Err(shape());
            };
            let weight = weight.parse::<u16>().map_err(|_| shape())?;
            let port = port.parse::<u16>().map_err(|_| shape())?;
            let (priority, to) = (priority.unwrap_or(10), leads(to)?);
            let wire = RData::SRV(SRV::new(priority, weight, port, to.clone()));
            let value = format!("{weight} {port} {}", plain(&to));
            (value, Some(priority), wire)
        }
        "TXT" => {
            let text = unquoted(value).map_err(no)?;
            let wire = TXT::try_new(text.as_bytes().chunks(PIECE));
            let wire = RData::TXT(wire.map_err(|e| no(e.to_string()))?);
            (text, None, wire)
        }
        "DS" => {
            let (value, bytes) = ds(&words).ok_or_else(|| {
                no("is written as four things: 12345 13 2 and a long number in hex".into())
            })?;
            let wire = RData::Unknown {
                code: RecordType::Unknown(43),
                rdata: NULL::with(bytes),
            };
            (value, None, wire)
        }
        // These have a shape that people copy from somewhere.
        other => {
            let known = other.parse::<RecordType>();
            let known = known.map_err(|e| no(e.to_string()))?;
            let wire = RData::try_from_str(known, value);
            let wire = wire.map_err(|_| no(format!("is not how {other} is written")))?;
            (words.join(" "), None, wire)
        }
    })
}

/// A delegation that is signed, for a part of the domain that somebody else looks
/// after. `None` if it is not one.
fn ds(words: &[&str]) -> Option<(String, Vec<u8>)> {
    let [tag, way, digest, rest @ ..] = words else {
        return None;
    };
    let (tag, way, digest) = (
        tag.parse::<u16>().ok()?,
        way.parse::<u8>().ok()?,
        digest.parse::<u8>().ok()?,
    );
    let hex = rest.concat().to_lowercase();
    if hex.len() < 40 || hex.len() % 2 != 0 || !hex.is_ascii() {
        return None;
    }
    let mut bytes = [&tag.to_be_bytes()[..], &[way, digest]].concat();
    for at in (0..hex.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&hex[at..at + 2], 16).ok()?);
    }
    Some((format!("{tag} {way} {digest} {hex}"), bytes))
}

/// A text without the quotes a zone file has around it. Several pieces are one
/// text, which is what everybody who reads it does with them.
fn unquoted(value: &str) -> std::result::Result<String, String> {
    if !(value.starts_with('"') && value.ends_with('"') && value.len() > 1) {
        return Ok(value.to_owned());
    }
    let mut out = String::new();
    let (mut inside, mut escaped) = (false, false);
    for c in value.chars() {
        match c {
            c if escaped => {
                out.push(c);
                escaped = false;
            }
            '\\' if inside => escaped = true,
            '"' => inside = !inside,
            c if inside => out.push(c),
            c if c.is_whitespace() => {}
            _ => return Err("has something between the quotes and outside of them".into()),
        }
    }
    match inside {
        true => Err("has a quote that does not end".into()),
        false => Ok(out),
    }
}

impl Data {
    /// Reads one that is kept.
    pub fn of(domain: &Name, record: &Record) -> Result<Self> {
        read(
            domain,
            record.text("name"),
            record.text("type"),
            record.text("value"),
            record.number("priority"),
            record.number("ttl"),
        )
    }

    /// Puts it in a record.
    pub fn into(self, record: &mut Record) {
        let mut set = |field: &str, value: Option<nbk_driver::Value>| match value {
            Some(value) => {
                record.fields.insert(field.into(), value);
            }
            None => {
                record.fields.remove(field);
            }
        };
        set("name", Some(self.name.into()));
        set("type", Some(self.kind.into()));
        set("value", Some(self.value.into()));
        set("priority", self.priority.map(Into::into));
        set("ttl", self.ttl.map(Into::into));
    }

    /// The value the way a zone file has it.
    pub fn in_a_file(&self) -> String {
        let dotted = |text: &str| match text {
            "." => ".".to_owned(),
            text => format!("{text}."),
        };
        match (self.kind, self.priority) {
            ("CNAME" | "NS" | "PTR", _) => dotted(&self.value),
            ("MX", priority) => format!("{} {}", priority.unwrap_or(10), dotted(&self.value)),
            ("SRV", priority) => format!("{} {}", priority.unwrap_or(10), dotted(&self.value)),
            ("TXT", _) => {
                let quoted = |piece: &[u8]| {
                    let mut out = String::from("\"");
                    for b in piece {
                        match b {
                            b'"' | b'\\' => out.extend(['\\', char::from(*b)]),
                            b' '..=b'~' => out.push(char::from(*b)),
                            other => out += &format!("\\{other:03}"),
                        }
                    }
                    out + "\""
                };
                let pieces = self.value.as_bytes().chunks(PIECE).map(quoted);
                pieces.collect::<Vec<_>>().join(" ")
            }
            _ => self.value.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(name: &str, kind: &str, value: &str) -> Result<Data> {
        let domain = domain("example.test").unwrap();
        read(&domain, name, kind, value, None, None)
    }

    #[test]
    fn a_name_means_what_people_mean() {
        let domain = domain("Example.Test.").unwrap();
        for (typed, front, whole) in [
            ("", "@", "example.test."),
            ("@", "@", "example.test."),
            ("example.test", "@", "example.test."),
            ("www", "www", "www.example.test."),
            ("WWW.Example.test.", "www", "www.example.test."),
            ("a.b", "a.b", "a.b.example.test."),
            ("*.dev", "*.dev", "*.dev.example.test."),
            ("_dmarc", "_dmarc", "_dmarc.example.test."),
            ("bücher", "xn--bcher-kva", "xn--bcher-kva.example.test."),
        ] {
            let (got, name) = owner(&domain, typed).unwrap();
            assert_eq!((got.as_str(), name.to_ascii().as_str()), (front, whole));
        }
        for typed in ["a b", "a..b", "a.*.b", "a\"b", &"x".repeat(64)] {
            assert!(owner(&domain, typed).is_err(), "{typed}");
        }
        for typed in ["", "test", "a b.test", "http://", "..", "ex_ample!.test"] {
            assert!(super::domain(typed).is_err(), "{typed}");
        }
        assert_eq!(
            super::domain("https://example.test/").unwrap(),
            super::domain("example.test").unwrap()
        );
    }

    #[test]
    fn a_value_is_kept_whole_and_tidy() {
        for (kind, typed, kept, number) in [
            ("A", " 192.0.2.1 ", "192.0.2.1", None),
            ("AAAA", "2001:DB8:0::1", "2001:db8::1", None),
            ("CNAME", "web", "web.example.test", None),
            ("CNAME", "Web.other.test.", "web.other.test", None),
            ("CNAME", "@", "example.test", None),
            ("MX", "20 mail", "mail.example.test", Some(20)),
            ("MX", "mail.other.test", "mail.other.test", Some(10)),
            ("MX", "0 .", ".", Some(0)),
            ("SRV", "5 5060 calls", "5 5060 calls.example.test", Some(10)),
            (
                "SRV",
                "1 5 5060 calls",
                "5 5060 calls.example.test",
                Some(1),
            ),
            ("TXT", "\"v=spf1 \" \"-all\"", "v=spf1 -all", None),
            ("TXT", "says \"hi\" to", "says \"hi\" to", None),
            ("CAA", "0 issue \"ca.test\"", "0 issue \"ca.test\"", None),
        ] {
            let read = all("x", kind, typed).unwrap_or_else(|e| panic!("{kind} {typed}: {e}"));
            assert_eq!(
                (read.value.as_str(), read.priority),
                (kept, number),
                "{typed}"
            );
            // What is kept is read as the same thing again.
            let mut record = Record::new("record", "r1");
            read.clone().into(&mut record);
            let domain = domain("example.test").unwrap();
            assert_eq!(Data::of(&domain, &record).unwrap(), read);
        }
    }

    #[test]
    fn what_makes_no_sense_says_what_would() {
        for (kind, typed, says) in [
            ("A", "2001:db8::1", "AAAA"),
            ("A", "www.example.test", "CNAME"),
            ("A", "300.1.1.1", "192.0.2.1"),
            ("AAAA", "192.0.2.1", "A record"),
            ("CNAME", "192.0.2.1", "not an address"),
            ("MX", "10 192.0.2.1", "not an address"),
            ("SRV", "calls.example.test", "weight"),
            ("TXT", "\"a\" b \"c\"", "outside"),
            ("CAA", "letsencrypt.org", "CAA"),
            ("DS", "1 2 3", "four things"),
            ("SPF", "x", "not a type"),
            ("A", "", "missing"),
        ] {
            let e = all("x", kind, typed).unwrap_err().to_string();
            assert!(e.contains(says), "{kind} {typed}: {e}");
        }
    }

    #[test]
    fn a_long_text_goes_out_in_pieces() {
        let long = "k".repeat(600);
        let read = all("key", "TXT", &long).unwrap();
        let RData::TXT(txt) = &read.wire else {
            panic!("{read:?}");
        };
        let sizes: Vec<_> = txt.txt_data.iter().map(|piece| piece.len()).collect();
        assert_eq!((read.value.len(), sizes), (600, vec![255, 255, 90]));
        assert_eq!(read.in_a_file().matches('"').count(), 6);
    }
}
