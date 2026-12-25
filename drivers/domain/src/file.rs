//! Zone files: what every name server and most registrars can write and read.
//!
//! Reading goes line by line and never gives up. A line that makes no sense is
//! left out, with its number and the reason, and the rest comes in.

use crate::data::{self, Data};
use crate::zone::{Server, TTL, Zone};
use hickory_proto::rr::{Name, RData};
use nbk_driver::{Record, Result};
use std::collections::HashSet;
use std::fmt::Write as _;

/// The largest file that is read, in bytes.
pub(crate) const LARGEST: usize = 4 << 20;
/// How many records one domain can have. More would be slow to show and to save.
pub(crate) const MOST: usize = 10_000;
/// How many lines that were left out are named.
const NAMED: usize = 100;

/// What was in a file.
#[derive(Debug, Default)]
pub(crate) struct Read {
    pub domain: Option<Name>,
    /// What is in it, with the comment behind each.
    pub all: Vec<(Data, Option<String>)>,
    /// The name servers it had.
    pub servers: Vec<String>,
    /// Lines that were left out, and why.
    pub left_out: Vec<(usize, String)>,
    /// How many of those there were.
    pub left: usize,
}

impl Read {
    fn leave(&mut self, line: usize, why: impl Into<String>) {
        self.left += 1;
        if self.left_out.len() < NAMED {
            self.left_out.push((line, why.into()));
        }
    }
}

/// A word, and whether it stood in quotes.
type Word = (String, bool);

/// One entry of the file, which can go over several lines.
struct Entry {
    line: usize,
    /// It began with a space, so it is about the same name as the one before.
    same: bool,
    words: Vec<Word>,
    note: Option<String>,
}

/// Takes the text apart into entries.
fn entries(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut open: Option<Entry> = None;
    let mut deep = 0_usize;
    for (at, line) in text.lines().enumerate() {
        let entry = open.get_or_insert_with(|| Entry {
            line: at + 1,
            same: line.starts_with([' ', '\t']),
            words: Vec::new(),
            note: None,
        });
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                ';' => {
                    let note: String = chars.by_ref().collect();
                    let note = note.trim_matches([';', ' ', '\t', '\r']);
                    if !note.is_empty() {
                        entry.note = Some(note.to_owned());
                    }
                }
                '(' => deep += 1,
                ')' => deep = deep.saturating_sub(1),
                '"' => {
                    let mut word = String::new();
                    while let Some(c) = chars.next() {
                        match c {
                            '"' => break,
                            '\\' => word.extend(escaped(&mut chars)),
                            c => word.push(c),
                        }
                    }
                    entry.words.push((word, true));
                }
                c if c.is_whitespace() => {}
                c => {
                    let mut word = String::from(c);
                    while let Some(c) =
                        chars.next_if(|c| !c.is_whitespace() && !matches!(c, ';' | '(' | ')' | '"'))
                    {
                        word.push(c);
                    }
                    entry.words.push((word, false));
                }
            }
        }
        if deep == 0
            && let Some(entry) = open.take().filter(|entry| !entry.words.is_empty())
        {
            out.push(entry);
        }
    }
    out.extend(open.filter(|entry| !entry.words.is_empty()));
    out
}

/// What comes after a `\`: a letter as it is, or three digits for a byte.
fn escaped(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<char> {
    let first = chars.next()?;
    if !first.is_ascii_digit() {
        return Some(first);
    }
    let mut number = String::from(first);
    while number.len() < 3
        && let Some(digit) = chars.next_if(char::is_ascii_digit)
    {
        number.push(digit);
    }
    number.parse::<u8>().ok().map(char::from)
}

/// A time as such files have it: `3600` or `1h30m`.
fn seconds(text: &str) -> Option<i64> {
    if let Ok(plain) = text.parse::<u32>() {
        return Some(plain.into());
    }
    let (mut sum, mut number) = (0_i64, String::new());
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c.to_ascii_lowercase() {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 24 * 3600,
            'w' => 7 * 24 * 3600,
            _ => return None,
        };
        let count = std::mem::take(&mut number).parse::<u32>().ok()?;
        sum = sum.checked_add(i64::from(count).checked_mul(unit)?)?;
    }
    (number.is_empty() && !text.is_empty()).then_some(sum)
}

/// A name as such a file means it: without a dot at the end it goes on with the
/// origin.
fn whole(text: &str, origin: &str) -> String {
    match text {
        "@" => format!("{origin}."),
        text if text.ends_with('.') => text.to_owned(),
        text if origin.is_empty() => format!("{text}."),
        text => format!("{text}.{origin}."),
    }
}

/// Which words of a value are names.
fn names_in(kind: &str) -> &'static [usize] {
    match kind {
        "CNAME" | "NS" | "PTR" => &[0],
        "MX" => &[1],
        "SRV" => &[3],
        "NAPTR" => &[5],
        "HTTPS" | "SVCB" => &[1],
        _ => &[],
    }
}

/// Reads a file. `domain` is the one it is for. Without one, the file has to say.
pub(crate) fn read(text: &str, domain: Option<&Name>) -> Read {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Read::default();
    let entries = entries(text);
    // The domain is what the file begins with, whichever way it says so.
    let begins = || {
        let soa = entries.iter().find(|entry| {
            let is = |word: &Word| word.0.eq_ignore_ascii_case("SOA") && !word.1;
            entry.words.iter().take(4).any(is)
        });
        let named = soa.map(|entry| entry.words[0].0.clone());
        let named = named.filter(|name| name.ends_with('.') && name.len() > 1);
        let origin = entries.iter().find(|entry| {
            entry.words[0].0.eq_ignore_ascii_case("$ORIGIN") && entry.words.len() > 1
        });
        let origin = origin.map(|entry| entry.words[1].0.clone());
        data::domain(&named.or(origin)?).ok()
    };
    let Some(domain) = domain.cloned().or_else(begins) else {
        out.leave(1, "The file does not say which domain it is for");
        return out;
    };
    out.domain = Some(domain.clone());
    let own = data::plain(&domain);
    let (mut origin, mut ttl) = (own.clone(), None);
    let mut there = HashSet::new();
    let mut last: Option<String> = None;
    for entry in entries {
        let line = entry.line;
        let mut words = entry.words;
        let first = words[0].0.to_uppercase();
        if first.starts_with('$') && !entry.same {
            match (first.as_str(), words.get(1)) {
                ("$ORIGIN", Some((name, _))) => {
                    origin = whole(name, &origin).trim_end_matches('.').to_lowercase();
                }
                ("$TTL", Some((time, _))) => ttl = seconds(time),
                // The first would read other files of this server, and the second
                // makes thousands of records out of one line.
                _ => out.leave(line, format!("{first} is not supported")),
            }
            continue;
        }
        let name = match entry.same {
            true => last.clone().unwrap_or_else(|| format!("{origin}.")),
            false => whole(&words.remove(0).0, &origin),
        };
        last = Some(name.clone());
        // How long, and the class, in any order.
        let mut its = ttl;
        while let Some((word, false)) = words.first() {
            if let Some(time) = seconds(word) {
                its = Some(time);
            } else if !["IN", "CH", "HS"].contains(&word.to_uppercase().as_str()) {
                break;
            }
            words.remove(0);
        }
        if words.is_empty() {
            out.leave(line, "There is no type");
            continue;
        }
        let kind = words.remove(0).0.to_uppercase();
        let text = name.trim_end_matches('.').to_lowercase();
        if text != own && !text.ends_with(&format!(".{own}")) {
            out.leave(line, format!("{text} is not in {own}"));
            continue;
        }
        match kind.as_str() {
            // We make our own.
            "SOA" => continue,
            "RRSIG" | "NSEC" | "NSEC3" | "NSEC3PARAM" | "DNSKEY" | "CDS" | "CDNSKEY" => {
                out.leave(line, "Signatures are not supported");
                continue;
            }
            _ => {}
        }
        for at in names_in(&kind) {
            if let Some((word, _)) = words.get_mut(*at) {
                *word = whole(word, &origin);
            }
        }
        let value = match kind.as_str() {
            "TXT" | "SPF" => words.iter().map(|(word, _)| word.as_str()).collect(),
            _ => {
                let quoted = |(word, quoted): &Word| match quoted {
                    true => format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\"")),
                    false => word.clone(),
                };
                let all: Vec<_> = words.iter().map(quoted).collect();
                all.join(" ")
            }
        };
        if kind == "NS" && text == own {
            out.servers.push(value.trim_end_matches('.').to_lowercase());
            continue;
        }
        if out.all.len() >= MOST {
            out.leave(line, format!("More than {MOST} records do not fit"));
            continue;
        }
        // Otherwise a text in quotes would lose them.
        let value = match kind.as_str() {
            "TXT" => requoted(&value),
            _ => value,
        };
        let its = its.filter(|time| *time != i64::from(TTL) && *time > 0);
        match data::read(&domain, &text, &kind, &value, None, its) {
            Ok(data) => {
                if there.insert(key(&data)) {
                    out.all.push((data, entry.note));
                }
            }
            Err(nbk_driver::Error::BadInput { field, why }) => {
                let what = match field.as_str() {
                    "value" => value.clone(),
                    "name" => text.clone(),
                    "ttl" => "The time".into(),
                    _ => kind.clone(),
                };
                out.leave(line, format!("{} {why}", short(&what)));
            }
            Err(e) => out.leave(line, e.to_string()),
        }
    }
    out
}

/// What makes two of them the same record, whatever else is known about them.
pub(crate) type Key = (String, &'static str, String, Option<u16>);

pub(crate) fn key(data: &Data) -> Key {
    let (name, value) = (data.name.clone(), data.value.clone());
    (name, data.kind, value, data.priority)
}

fn short(text: &str) -> String {
    match text.char_indices().nth(60) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// Puts quotes around a text that begins and ends with some of its own.
fn requoted(text: &str) -> String {
    match text.starts_with('"') && text.ends_with('"') && text.len() > 1 {
        true => format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
        false => text.to_owned(),
    }
}

/// Writes the file that any other name server can start with.
pub(crate) fn write(
    domain: &Record,
    servers: &[Record],
    records: &[Record],
    now: nbk_driver::Time,
) -> Result<String> {
    let zone = Zone::of(domain, servers, records, now)?;
    let name = &zone.name;
    let own = data::plain(name);
    let mut out = format!("$ORIGIN {own}.\n$TTL {}\n", zone.start().ttl);
    if let RData::SOA(soa) = &zone.start().data {
        let _ = writeln!(out, "@\tIN\tSOA\t{soa}");
    }
    let is_copy = !domain.text("from").is_empty();
    for server in servers.iter().filter(|_| !is_copy) {
        let Ok(server) = Server::of(name, server) else {
            continue;
        };
        let _ = writeln!(out, "@\tIN\tNS\t{}.", data::plain(&server.host));
        if name.zone_of(&server.host) {
            let host = data::owner(name, &data::plain(&server.host))?.0;
            for ip in server.ips {
                let kind = if ip.is_ipv4() { "A" } else { "AAAA" };
                let _ = writeln!(out, "{host}\tIN\t{kind}\t{ip}");
            }
        }
    }
    let mut all: Vec<_> = records
        .iter()
        .filter_map(|record| Some((Data::of(name, record).ok()?, record)))
        .collect();
    // The domain itself first, and then by name.
    all.sort_by(|(a, _), (b, _)| {
        let key = |data: &Data| (data.name != "@", data.name.clone(), data.kind);
        (key(a), &a.value).cmp(&(key(b), &b.value))
    });
    for (data, record) in all {
        // Something that is switched off stays in it, where nobody reads it.
        let off = if record.yes("off") { "; off: " } else { "" };
        let ttl = data.ttl.map(|ttl| format!("{ttl}\t")).unwrap_or_default();
        let note = record.text("note").replace(['\n', '\r'], " ");
        let note = match note.trim() {
            "" => String::new(),
            note => format!(" ; {note}"),
        };
        let (name, kind, value) = (&data.name, data.kind, data.in_a_file());
        let _ = writeln!(out, "{off}{name}\t{ttl}IN\t{kind}\t{value}{note}");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
$ORIGIN example.test.
$TTL 1h
@   IN SOA ns1.old.test. admin.old.test. (
        2026122401 ; serial
        3600 900 1209600 300 )
    IN NS  ns1.old.test.
    IN NS  ns2.old.test.
@       300 IN A 192.0.2.1 ; the web server
www         CNAME @
mail    IN 1d AAAA 2001:db8::25
@       MX 10 mail
        MX 20 backup.other.test.
@       TXT "v=spf1 mx " "-all"
say     TXT "with \"quotes\"; and a \\ in it"
_sip._tcp SRV 1 5 5060 calls
$ORIGIN lab.example.test.
one     A 192.0.2.7
one     A 192.0.2.7
$INCLUDE /etc/passwd
$GENERATE 1-10000 h$ A 10.0.0.$
two     A nonsense
two     RRSIG A 13 3 300 x
far.other.test. A 192.0.2.8
odd
"#;

    #[test]
    fn a_file_is_read_line_by_line() {
        let read = read(FILE, None);
        assert_eq!(read.domain.as_ref().unwrap().to_string(), "example.test.");
        assert_eq!(read.servers, ["ns1.old.test", "ns2.old.test"]);
        let all = read.all.iter().map(|(it, note)| {
            let number = it.priority.map(|p| format!("{p} ")).unwrap_or_default();
            let ttl = it.ttl.map(|t| format!(" ({t})")).unwrap_or_default();
            let note = note.as_ref().map(|n| format!(" ; {n}")).unwrap_or_default();
            format!("{} {} {number}{}{ttl}{note}", it.name, it.kind, it.value)
        });
        assert_eq!(
            all.collect::<Vec<_>>(),
            [
                "@ A 192.0.2.1 (300) ; the web server",
                "www CNAME example.test",
                "mail AAAA 2001:db8::25 (86400)",
                "@ MX 10 mail.example.test",
                "@ MX 20 backup.other.test",
                "@ TXT v=spf1 mx -all",
                "say TXT with \"quotes\"; and a \\ in it",
                "_sip._tcp SRV 1 5 5060 calls.example.test",
                "one.lab A 192.0.2.7",
            ]
        );
        let left: Vec<_> = read
            .left_out
            .iter()
            .map(|(n, why)| format!("{n}: {why}"))
            .collect();
        assert_eq!(left.len(), 6, "{left:?}");
        // Above all, no other file of this server.
        assert!(left[0].contains("$INCLUDE is not supported"), "{left:?}");
        assert!(left[1].contains("$GENERATE is not supported"), "{left:?}");
        assert!(left[2].starts_with("22: nonsense "), "{left:?}");
        assert!(
            left[4].contains("far.other.test is not in example.test"),
            "{left:?}"
        );
        assert!(left[5].contains("no type"), "{left:?}");
    }

    #[test]
    fn what_is_written_is_read_as_the_same() {
        let read = read(FILE, None);
        let records = read.all.iter().enumerate().map(|(n, (data, note))| {
            let mut record = Record::new("record", format!("r{n}"));
            data.clone().into(&mut record);
            if let Some(note) = note {
                record = record.with("note", note.as_str());
            }
            record
        });
        let records: Vec<_> = records.collect();
        let domain = Record::new("domain", "domain").with("name", "example.test");
        let server = Record::new("server", "s")
            .with("host", "ns1")
            .with("ipv4", "192.0.2.53");
        let text = write(&domain, &[server], &records, 1_798_128_000_000).unwrap();
        let again = super::read(&text, None);
        assert_eq!(again.left_out, [], "{text}");
        assert_eq!(again.servers, ["ns1.example.test"]);
        // The address of the name server is in there as well.
        assert_eq!(again.all.len(), read.all.len() + 1, "{text}");
        for (data, note) in &read.all {
            let there = again.all.iter().find(|(other, _)| key(other) == key(data));
            let there = there.unwrap_or_else(|| panic!("{data:?} is missing in {text}"));
            assert_eq!(&there.1, note);
        }
    }

    #[test]
    fn a_broken_file_is_no_trouble() {
        for text in [
            "",
            ";",
            "(",
            ")",
            "\"",
            "@ TXT \"\\",
            "@ TXT \"\\999\"",
            "$ORIGIN",
            "$TTL x\n@ A 192.0.2.1",
            "$ORIGIN ..\n@ A 1",
            "\u{feff}\u{0}",
            "@ 1w1w1w9999999999w A 192.0.2.1",
            &"(".repeat(100_000),
            &"a ".repeat(100_000),
        ] {
            let domain = data::domain("example.test").unwrap();
            let _ = (read(text, None), read(text, Some(&domain)));
        }
    }
}
