//! Letters, as people write them and as mail servers pass them on.

use crate::when::When;
use jiff::tz::TimeZone;
use jiff::{Timestamp, fmt::rfc2822};
use nbk_core::Time;
use std::collections::BTreeMap;
use std::fmt::Write;

/// A letter from one of the files in `content/mail`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Letter {
    pub at: Time,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub text: String,
    /// The page of a newsletter, by the name of its file.
    pub page: Option<String>,
    /// Files that came with it: a name and what is in it.
    pub files: Vec<(String, Vec<u8>)>,
    /// Its ID, and those of the letters before it.
    pub id: String,
    pub before: Vec<String>,
    /// `new`, `star`, `spam`, `bulk`, `trick`.
    pub flags: Vec<String>,
}

/// The address in `Greta Lind <greta@lind.example>`.
pub fn address(who: &str) -> &str {
    let inside = who
        .rsplit_once('<')
        .map(|(_, rest)| rest.trim_end_matches('>'));
    inside.unwrap_or(who).trim()
}

/// Reads letters. Each starts with a line such as `== -5 14:10 [two] >one new`,
/// or `== ~90 [two]` for some minutes ago.
pub fn read(when: &When, text: &str) -> Vec<Letter> {
    let mut out: Vec<Letter> = Vec::new();
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    // So that the first line can start a letter as well.
    let text = format!("\n{}", when.fill(text));
    for part in text.split("\n== ").skip(1) {
        let (head, rest) = part.split_once('\n').unwrap_or((part, ""));
        let (fields, body) = rest.split_once("\n\n").unwrap_or((rest, ""));
        let mut words = head.split_whitespace();
        let mut letter = Letter::default();
        let first = words.next().unwrap_or_default();
        letter.at = match first.strip_prefix('~') {
            Some(minutes) => when.ago(minutes.parse().expect("minutes")),
            None => {
                let clock = words.next().and_then(|clock| clock.split_once(':'));
                let (hour, minute) = clock.expect("a clock");
                let number = |text: &str| text.parse().expect("a number");
                when.at(first.parse().expect("a day"), number(hour), number(minute))
            }
        };
        for word in words {
            if let Some(name) = word.strip_prefix('[').and_then(|w| w.strip_suffix(']')) {
                ids.insert(name.to_owned(), out.len());
                letter.id = name.to_owned();
            } else if let Some(name) = word.strip_prefix('>') {
                let answered = &out[*ids.get(name).expect("a letter before this one")];
                letter.before.clone_from(&answered.before);
                letter.before.push(answered.id.clone());
            } else {
                letter.flags.push(word.to_owned());
            }
        }
        for line in fields.lines() {
            let Some((name, value)) = line.split_once(": ") else {
                continue;
            };
            let field = match name {
                "From" => &mut letter.from,
                "To" => &mut letter.to,
                "Cc" => &mut letter.cc,
                "Subject" => &mut letter.subject,
                _ => panic!("a letter has no {name}"),
            };
            value.clone_into(field);
        }
        let domain = address(&letter.from)
            .split('@')
            .next_back()
            .unwrap_or("example");
        letter.id = format!("{}.{}@{domain}", letter.id, letter.at / 1000);
        let body = body.trim();
        letter.page = body.strip_prefix("html:").map(str::to_owned);
        if letter.page.is_none() {
            body.clone_into(&mut letter.text);
        }
        out.push(letter);
    }
    out
}

impl Letter {
    /// The address of everybody who has to do with it.
    pub fn everybody(&self) -> impl Iterator<Item = String> + '_ {
        let all = [&self.from, &self.to, &self.cc].into_iter();
        let all = all.flat_map(|field| field.split(", "));
        let all = all.map(|who| address(who).to_lowercase());
        // What a stranger pretends to be is nobody we know.
        all.filter(|who| who.ends_with(".example"))
    }

    pub fn is(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    /// The bytes that go over the wire. `page` finds the page of a newsletter.
    pub fn raw(&self, page: impl Fn(&str) -> String) -> Vec<u8> {
        let zoned = Timestamp::from_millisecond(self.at).unwrap_or(Timestamp::UNIX_EPOCH);
        let date = rfc2822::to_string(&zoned.to_zoned_datetime(TimeZone::system()));
        let mut out = String::new();
        let mut head = |name: &str, value: &str| {
            let _ = write!(out, "{name}: {}\r\n", word(value));
        };
        if self.is("trick") {
            let results =
                "mail.tidewater.example; spf=fail; dmarc=fail header.from=harbor-bank.example";
            head("Authentication-Results", results);
        }
        head("Date", &date.unwrap_or_default());
        head("From", &self.from);
        head("To", &self.to);
        if !self.cc.is_empty() {
            head("Cc", &self.cc);
        }
        head("Subject", &self.subject);
        head("Message-ID", &format!("<{}>", self.id));
        if let Some(last) = self.before.last() {
            head("In-Reply-To", &format!("<{last}>"));
            let all: Vec<_> = self.before.iter().map(|id| format!("<{id}>")).collect();
            head("References", &all.join(" "));
        }
        if self.is("bulk") {
            head(
                "List-Unsubscribe",
                "<https://smallserver.example/leave?u=8812>",
            );
            head("List-Id", "The Small Server <letter.smallserver.example>");
            head("Precedence", "bulk");
        }
        head("MIME-Version", "1.0");
        let text = |kind: &str, text: &str| {
            let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
            let head = "Content-Transfer-Encoding: 8bit\r\n\r\n";
            format!("Content-Type: text/{kind}; charset=utf-8\r\n{head}{text}\r\n")
        };
        let body = match &self.page {
            Some(name) => text("html", &page(name)),
            None => text("plain", &self.text),
        };
        if self.files.is_empty() {
            return (out + &body).into_bytes();
        }
        let edge = format!("edge-{}", self.at);
        let _ = write!(
            out,
            "Content-Type: multipart/mixed; boundary=\"{edge}\"\r\n\r\n--{edge}\r\n{body}"
        );
        for (name, bytes) in &self.files {
            let kind = match name.rsplit('.').next() {
                Some("pdf") => "application/pdf",
                Some("jpg") => "image/jpeg",
                Some("ics") => "text/calendar; method=REQUEST; charset=utf-8",
                _ => "application/octet-stream",
            };
            let _ = write!(
                out,
                "--{edge}\r\nContent-Type: {kind}; name=\"{name}\"\r\n\
                 Content-Disposition: attachment; filename=\"{name}\"\r\n\
                 Content-Transfer-Encoding: base64\r\n\r\n{}",
                base64(bytes)
            );
        }
        let _ = write!(out, "--{edge}--\r\n");
        out.into_bytes()
    }
}

/// A header with other letters than English ones, the way mail writes them.
fn word(value: &str) -> String {
    match value.is_ascii() {
        true => value.to_owned(),
        false => format!(
            "=?utf-8?B?{}?=",
            base64(value.as_bytes()).replace("\r\n", "")
        ),
    }
}

/// In lines of 76 letters.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for line in bytes.chunks(57) {
        for three in line.chunks(3) {
            let at = |n: usize| u32::from(three.get(n).copied().unwrap_or(0));
            let all = at(0) << 16 | at(1) << 8 | at(2);
            for n in 0..4 {
                let letter = LETTERS[(all >> (18 - 6 * n) & 63) as usize];
                out.push(if n > three.len() {
                    '='
                } else {
                    char::from(letter)
                });
            }
        }
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_answer_each_other() {
        let when = When::new(1_798_195_200_000, TimeZone::UTC);
        let text = "== -1 09:00 [a] star\nFrom: Sam <sam@a.example>\nTo: lee@b.example\n\
                    Subject: Oars\n\nTwo pairs\n\nSam\n\n== ~5 [b] >a new\nFrom: lee@b.example\n\
                    To: sam@a.example\nSubject: Re: Oars\n\nYes\n";
        let all = read(&when, text);
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].at, all[1].at), (when.at(-1, 9, 0), when.ago(5)));
        assert_eq!(all[0].text, "Two pairs\n\nSam");
        assert_eq!(all[1].before, [all[0].id.clone()]);
        assert!(all[0].is("star") && all[1].is("new"));
        let raw = String::from_utf8(all[1].raw(|_| String::new())).unwrap();
        assert!(raw.contains(&format!("\r\nIn-Reply-To: <{}>\r\n", all[0].id)));
    }

    #[test]
    fn base64_is_what_others_make() {
        assert_eq!(base64(b"M"), "TQ==\r\n");
        assert_eq!(base64(b"Ma"), "TWE=\r\n");
        assert_eq!(base64(b"Man"), "TWFu\r\n");
        assert_eq!(base64(&[0; 58]).lines().count(), 2);
    }
}
