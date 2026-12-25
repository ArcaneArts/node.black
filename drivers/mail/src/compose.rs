//! Writing a message the way mail programs expect it.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jiff::{Timestamp, tz::TimeZone};
use nbk_driver::Time;
use nbk_formats::mail::Person;
use pulldown_cmark::{Event, Options, Parser, html};

/// Everything a message is made of.
#[derive(Debug, Clone, Default)]
pub(crate) struct Letter {
    pub from: Person,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub subject: String,
    pub at: Time,
    /// Its message ID, without the angle brackets.
    pub mid: String,
    /// The IDs of the conversation so far. The last is the one it answers.
    pub refs: Vec<String>,
    /// Markdown.
    pub text: String,
    /// Send it as plain text only.
    pub plain: bool,
    pub quote: Option<Quote>,
    pub files: Vec<Attached>,
    /// A calendar file, and what it is for, such as `REQUEST`.
    pub invite: Option<(String, Vec<u8>)>,
    /// Sent by a rule, and not by a person.
    pub automatic: bool,
}

/// What it answers or passes on.
#[derive(Debug, Clone, Default)]
pub(crate) struct Quote {
    /// `Dana wrote:`, in Markdown.
    pub intro: String,
    pub text: String,
}

/// A file that goes with it.
#[derive(Debug, Clone)]
pub(crate) struct Attached {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Markdown as HTML. HTML in it is shown and not used, and every line break
/// counts, because people who write mail expect that.
pub(crate) fn as_html(text: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(text, options).map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Event::Text(text),
        Event::SoftBreak => Event::HardBreak,
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

fn escaped(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}

impl Letter {
    /// The text for programs that show only text.
    fn as_text(&self) -> String {
        let mut out = self.text.trim_end().to_owned();
        if let Some(quote) = &self.quote {
            out += &format!("\n\n{}\n", quote.intro);
            for line in quote.text.trim_end().lines() {
                let space = if line.starts_with('>') { "" } else { " " };
                out += &format!(">{space}{line}\n");
            }
        }
        out + "\n"
    }

    fn as_page(&self) -> String {
        let mut out = as_html(&self.text);
        if let Some(quote) = &self.quote {
            let text = escaped(quote.text.trim_end()).replace('\n', "<br>\n");
            out += &format!(
                "<div class=\"gmail_quote\">{}<blockquote type=\"cite\" style=\"margin:0 0 0 \
                 .8ex;border-left:1px solid #ccc;padding-left:1ex\">{text}</blockquote></div>\n",
                as_html(&quote.intro)
            );
        }
        format!(
            "<!doctype html>\n<html><body><div style=\"font-family:system-ui,sans-serif;\
             font-size:15px;line-height:1.5\">\n{out}</div></body></html>\n"
        )
    }

    /// The whole message. The one for other people has no `Bcc`, see
    /// [`without_bcc`].
    pub fn write(&self) -> Vec<u8> {
        let mut out = String::new();
        let at = Timestamp::from_millisecond(self.at).unwrap_or(Timestamp::UNIX_EPOCH);
        let at = at.to_zoned_datetime(TimeZone::UTC);
        let at = at.strftime("%a, %d %b %Y %H:%M:%S +0000");
        out += &format!("Date: {at}\r\n");
        out += &people("From", std::slice::from_ref(&self.from));
        out += &people("To", &self.to);
        out += &people("Cc", &self.cc);
        out += &people("Bcc", &self.bcc);
        out += &header("Subject", &self.subject);
        out += &format!("Message-ID: <{}>\r\n", self.mid);
        // Somebody else wrote these, and they go into our own headers.
        if let Some(last) = self.refs.last().filter(|r| is_id(r)) {
            out += &format!("In-Reply-To: <{last}>\r\n");
        }
        let all = self.refs.iter().filter(|r| is_id(r));
        let all: Vec<_> = all.map(|r| format!("<{r}>")).collect();
        if !all.is_empty() {
            out += &format!("References: {}\r\n", all.join("\r\n "));
        }
        if self.automatic {
            out += "Auto-Submitted: auto-forwarded\r\nX-Node-Black: rule\r\n";
        }
        out += "MIME-Version: 1.0\r\n";

        let mut same = vec![text("plain", &self.as_text())];
        if !self.plain {
            same.push(text("html", &self.as_page()));
        }
        if let Some((method, file)) = &self.invite {
            let kind = format!("text/calendar; charset=utf-8; method={method}");
            same.push(encoded(&kind, "", file));
        }
        let body = self.together("alternative", "a", same);
        let mut parts = vec![body];
        for file in &self.files {
            let kind = media(&file.name);
            parts.push(encoded(kind, &disposition(&file.name), &file.bytes));
        }
        if let Some((_, file)) = &self.invite {
            let place = disposition("invite.ics");
            parts.push(encoded("application/ics", &place, file));
        }
        out += &self.together("mixed", "m", parts);
        out.into_bytes()
    }

    /// Parts next to each other. One alone needs nothing around it.
    fn together(&self, how: &str, mark: &str, mut parts: Vec<String>) -> String {
        if parts.len() == 1 {
            return parts.remove(0);
        }
        // Nothing in Base64 or quoted-printable can look like this.
        let name: String = self
            .mid
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let edge = format!("=_{mark}_{}", &name[..name.len().min(40)]);
        let mut out = format!("Content-Type: multipart/{how}; boundary=\"{edge}\"\r\n\r\n");
        for part in parts {
            out += &format!("--{edge}\r\n{part}\r\n");
        }
        out + &format!("--{edge}--\r\n")
    }
}

/// Whether a message ID can stand in a header as it is: no spaces, no line
/// breaks, and not so long that servers refuse the line.
fn is_id(id: &str) -> bool {
    let fine = |b: u8| b.is_ascii_graphic() && b != b'<' && b != b'>';
    (1..=500).contains(&id.len()) && id.bytes().all(fine)
}

/// The message without the people who get it in secret.
pub(crate) fn without_bcc(message: &[u8]) -> Vec<u8> {
    let end = message.windows(4).position(|w| w == b"\r\n\r\n");
    let (head, body) = message.split_at(end.map_or(message.len(), |at| at + 2));
    let mut out = Vec::with_capacity(message.len());
    let mut skip = false;
    for line in head.split_inclusive(|b| *b == b'\n') {
        if !line.starts_with(b" ") && !line.starts_with(b"\t") {
            let name = line.get(..4).unwrap_or_default();
            skip = name.eq_ignore_ascii_case(b"bcc:");
        }
        if !skip {
            out.extend(line);
        }
    }
    out.extend(body);
    out
}

/// A header, in short lines. Letters outside ASCII are written as Base64.
fn header(name: &str, value: &str) -> String {
    let value: String = value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let mut out = format!("{name}:");
    if !value.is_ascii() || value.contains("=?") || value.split(' ').any(|w| w.len() > 70) {
        return out + " " + &words(&value) + "\r\n";
    }
    let mut width = out.len();
    for word in value.split(' ') {
        if width + word.len() > 75 && width > 1 {
            out += "\r\n";
            width = 0;
        }
        out += " ";
        out += word;
        width += word.len() + 1;
    }
    out + "\r\n"
}

/// `=?utf-8?B?...?=`, as many as it takes.
fn words(text: &str) -> String {
    let mut out = Vec::new();
    let mut held = String::new();
    for c in text.chars() {
        if held.len() + c.len_utf8() > 42 {
            out.push(std::mem::take(&mut held));
        }
        held.push(c);
    }
    out.push(held);
    let one = |text: &String| format!("=?utf-8?B?{}?=", STANDARD.encode(text));
    out.iter().map(one).collect::<Vec<_>>().join("\r\n ")
}

fn people(name: &str, all: &[Person]) -> String {
    if all.is_empty() {
        return String::new();
    }
    let one = |p: &Person| {
        let plain = |c: char| c.is_ascii_alphanumeric() || " -_'".contains(c);
        let clean = |c: &char| !c.is_control();
        match &p.name {
            None => p.address.clone(),
            Some(n) if n.chars().all(plain) => format!("{n} <{}>", p.address),
            Some(n) if n.is_ascii() => {
                let n: String = n.chars().filter(clean).collect();
                let n = n.replace('\\', "\\\\").replace('"', "\\\"");
                format!("\"{n}\" <{}>", p.address)
            }
            Some(n) => {
                let n: String = n.chars().filter(clean).collect();
                format!("{} <{}>", words(&n), p.address)
            }
        }
    };
    let all: Vec<_> = all.iter().map(one).collect();
    format!("{name}: {}\r\n", all.join(",\r\n "))
}

fn text(kind: &str, text: &str) -> String {
    format!(
        "Content-Type: text/{kind}; charset=utf-8\r\n\
         Content-Transfer-Encoding: quoted-printable\r\n\r\n{}",
        quoted_printable(text)
    )
}

fn encoded(kind: &str, more: &str, bytes: &[u8]) -> String {
    let mut out =
        format!("Content-Type: {kind}\r\n{more}Content-Transfer-Encoding: base64\r\n\r\n");
    for line in bytes.chunks(57) {
        STANDARD.encode_string(line, &mut out);
        out += "\r\n";
    }
    out
}

fn disposition(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' => '_',
            c if c.is_ascii_graphic() || c == ' ' => c,
            _ => '_',
        })
        .collect();
    let mut out = "Content-Disposition: attachment".to_owned();
    // The exact name first. Some programs take the first one they see.
    if plain != name {
        let mut exact = String::new();
        for b in name.bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => {
                    exact.push(char::from(b));
                }
                other => exact += &format!("%{other:02X}"),
            }
        }
        out += &format!(";\r\n filename*=UTF-8''{exact}");
    }
    out + &format!(";\r\n filename=\"{plain}\"\r\n")
}

/// The kinds of file whose kind matters to the one who opens the mail.
/// Everything else is bytes, and goes by its name.
fn media(name: &str) -> &'static str {
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
    match ending.unwrap_or_default().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

fn quoted_printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 5 / 4);
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut width = 0;
        let last = line.len().saturating_sub(1);
        for (i, b) in line.bytes().enumerate() {
            let plain = matches!(b, b' '..=b'~' | b'\t') && b != b'=';
            // A space at the end of a line gets lost on the way.
            let plain = plain && !(i == last && matches!(b, b' ' | b'\t'));
            let long = if plain { 1 } else { 3 };
            if width + long > 75 {
                out += "=\r\n";
                width = 0;
            }
            match plain {
                true => out.push(char::from(b)),
                false => out += &format!("={b:02X}"),
            }
            width += long;
        }
        out += "\r\n";
    }
    out.truncate(out.len() - 2);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_formats::mail::{self, Role};

    fn person(name: &str, address: &str) -> Person {
        Person {
            name: (!name.is_empty()).then(|| name.to_owned()),
            address: address.into(),
        }
    }

    fn letter() -> Letter {
        Letter {
            from: person("Sam", "sam@example.test"),
            to: vec![
                person("Lee, \"Dana\" \\", "dana@example.test"),
                person("Zoë Łukasz 日本", "zoe@example.test"),
            ],
            bcc: vec![person("", "secret@example.test")],
            subject: "Überraschung for Friday, and a subject that goes on for far longer than \
                      one line can hold 🎂"
                .into(),
            at: 1_798_128_000_000,
            mid: "abc@example.test".into(),
            refs: vec!["one@x".into(), "two@x".into()],
            text: "Hello **Dana**,\nsee = you \n.\nFrom here on\n<script>x</script>".into(),
            quote: Some(Quote {
                intro: "Dana wrote:".into(),
                text: "Are you < there?\n> older".into(),
            }),
            files: vec![Attached {
                name: "résumé \"1\".pdf".into(),
                bytes: (0..=255).cycle().take(1000).collect(),
            }],
            ..Letter::default()
        }
    }

    #[test]
    fn others_read_what_was_written() {
        let it = letter();
        let bytes = it.write();
        assert!(bytes.is_ascii());
        let long = |l: &[u8]| l.len() > 78;
        assert!(!bytes.split(|b| *b == b'\n').any(long));
        let read = mail::read(&bytes).unwrap();
        assert_eq!(read.subject, it.subject);
        assert_eq!(
            (&read.from[0], &read.to, &read.bcc),
            (&it.from, &it.to, &it.bcc)
        );
        assert_eq!(read.id.as_deref(), Some("abc@example.test"));
        assert_eq!(read.references, it.refs);
        assert_eq!(read.in_reply_to, ["two@x"]);
        assert_eq!(read.sent.unwrap().at, it.at);
        let text = "Hello **Dana**,\nsee = you \n.\nFrom here on\n<script>x</script>\n\n\
                    Dana wrote:\n> Are you < there?\n>> older\n";
        assert_eq!(read.text.trim_end(), text.trim_end());
        let page = read.html.unwrap();
        assert!(page.contains("<strong>Dana</strong>,<br"));
        assert!(page.contains("&lt;script&gt;") && page.contains("Are you &lt; there?<br>"));
        let file = read
            .parts
            .iter()
            .find(|p| p.role == Role::Attachment)
            .unwrap();
        // Quotes are not safe in the name of a file, so the reader changes them.
        assert_eq!(file.name.as_deref(), Some("résumé _1_.pdf"));
        assert_eq!(mail::part(&bytes, file.index).unwrap(), it.files[0].bytes);
    }

    #[test]
    fn a_secret_copy_stays_secret() {
        let bytes = letter().write();
        let out = without_bcc(&bytes);
        let text = String::from_utf8(out.clone()).unwrap();
        assert!(!text.contains("secret@"));
        assert_eq!(mail::read(&out).unwrap().to, letter().to);
        assert_eq!(
            bytes.len() - out.len(),
            "Bcc: secret@example.test\r\n".len()
        );
        // Only among the headers.
        let odd = b"A: b\r\nbCC: x,\r\n y\r\nC: d\r\n\r\nBcc: stays\r\n";
        assert_eq!(without_bcc(odd), b"A: b\r\nC: d\r\n\r\nBcc: stays\r\n");
    }

    #[test]
    fn nothing_can_be_slipped_into_a_header() {
        let mut it = letter();
        it.subject = "Hi\r\nBcc: eve@example.test".into();
        it.from.name = Some("Sam\r\nX: y".into());
        let read = mail::read(&it.write()).unwrap();
        assert_eq!(read.bcc.len(), 1);
        assert!(read.header("X").is_none());
    }

    #[test]
    fn plain_is_plain() {
        let mut it = letter();
        (it.plain, it.files, it.quote) = (true, Vec::new(), None);
        let read = mail::read(&it.write()).unwrap();
        assert!(read.html.is_none());
        assert_eq!(read.parts.len(), 1);
    }
}
