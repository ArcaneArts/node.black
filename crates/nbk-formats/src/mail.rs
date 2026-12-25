//! Mail, `.eml`: who, what, when, the text, and the parts.
//!
//! The hairy work, which is MIME and forty kinds of text encoding, is done by
//! [`mail_parser`]. This turns its answer into plain data and keeps its types
//! to ourselves.

use crate::{Error, Result, html, name::safe_name, text::seen};
use mail_parser::{
    Address, HeaderName, HeaderValue, Message, MessageParser, MessagePart, MimeHeaders, PartType,
};
use mail_parser::{Encoding, decoders};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// One message.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Mail {
    /// The subject, or nothing.
    pub subject: String,
    /// Who wrote it. Anybody can write anything here, also more than one.
    pub from: Vec<Person>,
    /// Who sent it, if that is somebody else.
    pub sender: Vec<Person>,
    /// Where an answer should go, if not to `from`.
    pub reply_to: Vec<Person>,
    /// Who it is for.
    pub to: Vec<Person>,
    /// Who gets a copy.
    pub cc: Vec<Person>,
    /// Who gets a copy in secret. Only in mail we sent.
    pub bcc: Vec<Person>,
    /// When it was written, by the writer's own clock.
    pub sent: Option<Sent>,
    /// Its ID, without the angle brackets.
    pub id: Option<String>,
    /// The IDs it answers.
    pub in_reply_to: Vec<String>,
    /// The IDs of the conversation so far, oldest first.
    pub references: Vec<String>,
    /// The text to read. Made from the HTML if there is nothing else, and then
    /// without what is hidden from people.
    pub text: String,
    /// The HTML as it was sent. **Not safe to show**: see
    /// [`html::clean`].
    pub html: Option<String>,
    /// Everything it is made of, in order. The first is the message itself.
    pub parts: Vec<Part>,
    /// Every header, in order, with folded lines joined.
    pub headers: Vec<Header>,
}

/// A name and an address.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Person {
    /// Their name, if the mail gives one.
    pub name: Option<String>,
    /// Such as `dana@example.org`.
    pub address: String,
}

/// When something was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// Milliseconds since 1970, UTC.
    pub at: i64,
    /// How many minutes the writer's clock was ahead of UTC.
    pub ahead: i32,
}

/// One header.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Header {
    /// Such as `List-Unsubscribe`, as the mail has it.
    pub name: String,
    /// Its value.
    pub value: String,
}

/// One part of a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    /// Its number, for [`part`].
    pub index: usize,
    /// The number of the part it is in.
    pub inside: Option<usize>,
    /// Such as `image/png`. Only what the sender says it is.
    pub media: String,
    /// Its file name, made safe.
    pub name: Option<String>,
    /// What `cid:` links in the HTML call it.
    pub content_id: Option<String>,
    /// What it is for.
    pub role: Role,
    /// How big it is when saved as a file.
    pub bytes: u64,
}

/// What a part is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The text of the message. It is in [`Mail::text`] and [`Mail::html`].
    Body,
    /// Something the HTML shows, such as a picture.
    Inline,
    /// A file that came with it.
    Attachment,
    /// Only holds other parts.
    Holder,
}

impl Mail {
    /// The first header with this name.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut all = self.headers.iter();
        all.find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }
    /// The files that came with it.
    pub fn attachments(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|p| p.role == Role::Attachment)
    }
}

/// How wide a mail is when nobody says so. Most are made for this.
const WIDTH: u32 = 600;

/// Reads a message.
pub fn read(file: &[u8]) -> Result<Mail> {
    let message = parse(file)?;
    let mut mail = head_of(&message, file);
    let styled = |id: &u32| match &message.part(*id)?.body {
        PartType::Html(html) => Some(html.to_string()),
        PartType::Text(text) => Some(decoders::html::text_to_html(text)),
        _ => None,
    };
    let text = |id: &u32| match &message.part(*id)?.body {
        // Only what a person would see. The rest may be meant for an AI.
        PartType::Html(html) => html::clean(html, WIDTH).ok().map(|c| c.text),
        PartType::Text(text) => Some(seen(text).0),
        _ => None,
    };
    let is_html = |id: &u32| message.part(*id).is_some_and(MessagePart::is_text_html);
    if message.html_body.iter().any(is_html) {
        let all: Vec<_> = message.html_body.iter().filter_map(styled).collect();
        mail.html = Some(all.join("\n"));
    }
    let bodies = match message.text_body.is_empty() {
        true => &message.html_body,
        false => &message.text_body,
    };
    let all: Vec<_> = bodies.iter().filter_map(text).collect();
    mail.text = all.join("\n").replace("\r\n", "\n");
    mail.parts = parts(&message, file, mail.html.as_deref());
    Ok(mail)
}

/// Reads only the headers, which is much less work. The text and the parts
/// stay empty. The file may stop anywhere after the headers.
pub fn head(file: &[u8]) -> Result<Mail> {
    let message = MessageParser::default().parse_headers(file);
    let message = message.filter(|m| looks_like_mail(m));
    let message = message.ok_or_else(|| Error::not_that("a mail"))?;
    Ok(head_of(&message, file))
}

/// The headers of many messages that stand one after the other in a file, for an
/// import. `sizes` says how long each one is. `None` stands for one that is not
/// a mail, so that it does not spoil the others.
///
/// A few thousand at a time is fine. Many more do not fit in the question.
pub fn heads(file: &[u8], sizes: &[u64]) -> Result<Vec<Option<Mail>>> {
    let mut rest = file;
    let mut out = Vec::with_capacity(sizes.len().min(10_000));
    for size in sizes {
        let split = usize::try_from(*size)
            .ok()
            .and_then(|s| rest.split_at_checked(s));
        let wrong = || Error::damaged("the sizes do not fit the file");
        let (one, more) = split.ok_or_else(wrong)?;
        // If the parser dies on one of them, the others still count.
        let read = std::panic::catch_unwind(|| head(one).ok());
        out.push(read.unwrap_or_default());
        rest = more;
    }
    match rest.is_empty() {
        true => Ok(out),
        false => Err(Error::damaged("the sizes do not fit the file")),
    }
}

/// A message, and its HTML made safe for a frame this many pixels wide.
pub fn shown(file: &[u8], width: u32) -> Result<(Mail, Option<html::Clean>)> {
    let mail = read(file)?;
    let clean = mail.html.as_deref().map(|h| html::clean(h, width));
    let clean = clean.transpose()?;
    Ok((mail, clean))
}

/// One part as a file, byte for byte as the sender attached it.
pub fn part(file: &[u8], index: usize) -> Result<Vec<u8>> {
    let message = parse(file)?;
    let part = message.parts.get(index);
    let part = part.filter(|p| !p.is_multipart());
    let part = part.ok_or_else(|| Error::missing(format!("part {index}")))?;
    Ok(contents(part, file))
}

fn parse(file: &[u8]) -> Result<Message<'_>> {
    // The parser counts places in 32 bits.
    if u32::try_from(file.len()).is_err() {
        return Err(Error::too_much(crate::Limit::Input));
    }
    let message = MessageParser::default().parse(file);
    let message = message.filter(|m| looks_like_mail(m));
    message.ok_or_else(|| Error::not_that("a mail"))
}

/// Any text with a colon in it can be read as a mail, so ask for a header that
/// a mail would have.
fn looks_like_mail(message: &Message<'_>) -> bool {
    let known = [
        "from",
        "to",
        "cc",
        "subject",
        "date",
        "message-id",
        "received",
        "return-path",
        "mime-version",
        "content-type",
        "delivered-to",
        "sender",
    ];
    let mut names = message.headers().iter().map(|h| h.name());
    names.any(|name| known.iter().any(|k| name.eq_ignore_ascii_case(k)))
}

fn head_of(message: &Message<'_>, file: &[u8]) -> Mail {
    let date = message.date().filter(|d| d.is_valid());
    Mail {
        subject: one_line(message.subject().unwrap_or_default()),
        // Servers check the first `From`. If there is another, its people come
        // after, so that whoever shows the first shows what was checked.
        from: message
            .header_values(HeaderName::From)
            .flat_map(|h| people(h.as_address()))
            .collect(),
        sender: people(message.sender()),
        reply_to: people(message.reply_to()),
        to: message.all_to().flat_map(|a| people(Some(a))).collect(),
        cc: message.all_cc().flat_map(|a| people(Some(a))).collect(),
        bcc: message.all_bcc().flat_map(|a| people(Some(a))).collect(),
        sent: date.map(|d| {
            let ahead = i32::from(d.tz_hour) * 60 + i32::from(d.tz_minute);
            Sent {
                at: d.to_timestamp().saturating_mul(1000),
                ahead: if d.tz_before_gmt { -ahead } else { ahead },
            }
        }),
        id: message.message_id().map(str::to_owned),
        in_reply_to: ids(message.in_reply_to()),
        references: ids(message.references()),
        headers: message.headers().iter().map(|h| header(h, file)).collect(),
        ..Mail::default()
    }
}

/// A name or a subject the way it is shown: on one line, and without characters
/// that show nothing or turn around what comes after them.
fn one_line(text: &str) -> String {
    let (text, _) = seen(text);
    let plain = text.replace(char::is_control, " ");
    plain.trim().to_owned()
}

fn header(header: &mail_parser::Header<'_>, file: &[u8]) -> Header {
    let range = header.offset_start() as usize..header.offset_end() as usize;
    let value = match header.value() {
        HeaderValue::Text(text) => text.to_string(),
        _ => String::from_utf8_lossy(file.get(range).unwrap_or_default()).into_owned(),
    };
    let lines = value.lines().map(str::trim).filter(|l| !l.is_empty());
    let value = lines.collect::<Vec<_>>().join(" ");
    Header {
        name: header.name().to_owned(),
        value: match header.name().eq_ignore_ascii_case("X-Gmail-Labels") {
            true => words(&value).unwrap_or(value),
            false => value,
        },
    }
}

/// Words that are written in the way of mail, `=?UTF-8?Q?B=C3=BCro?=`. The parser
/// only reads them in the headers it knows, such as a subject.
fn words(value: &str) -> Option<String> {
    let line = format!("Subject: {value}\r\n\r\n");
    let message = MessageParser::default().parse_headers(line.as_bytes())?;
    message.subject().map(str::to_owned)
}

fn people(address: Option<&Address<'_>>) -> Vec<Person> {
    let one = |a: &mail_parser::Addr<'_>| {
        let name = a.name.as_deref().map(one_line).filter(|n| !n.is_empty());
        let address = a.address.as_deref().unwrap_or_default().trim();
        (name.is_some() || !address.is_empty()).then(|| Person {
            name,
            address: address.to_owned(),
        })
    };
    match address {
        Some(Address::List(all)) => all.iter().filter_map(one).collect(),
        Some(Address::Group(groups)) => {
            let all = groups.iter().flat_map(|g| &g.addresses);
            all.filter_map(one).collect()
        }
        None => Vec::new(),
    }
}

fn ids(value: &HeaderValue<'_>) -> Vec<String> {
    match value {
        HeaderValue::Text(one) => vec![one.to_string()],
        HeaderValue::TextList(all) => all.iter().map(|id| id.to_string()).collect(),
        _ => Vec::new(),
    }
}

fn parts(message: &Message<'_>, file: &[u8], html: Option<&str>) -> Vec<Part> {
    let mut inside = vec![None; message.parts.len()];
    for (index, part) in message.parts.iter().enumerate() {
        for child in part.sub_parts().unwrap_or_default() {
            if let Some(slot) = inside.get_mut(*child as usize) {
                *slot = Some(index);
            }
        }
    }
    // Sets, since a mail made to be slow has a million parts.
    let linked = content_ids(html.unwrap_or_default());
    let attachments: HashSet<u32> = message.attachments.iter().copied().collect();
    let one = |(index, part): (usize, &MessagePart<'_>)| {
        let attached = attachments.contains(&(index as u32));
        let content_id = part.content_id().map(|id| id.trim_matches(['<', '>']));
        let asked = part
            .content_disposition()
            .is_some_and(|d| d.is_attachment());
        let role = match &part.body {
            PartType::Multipart(_) => Role::Holder,
            _ if content_id.is_some_and(|id| linked.contains(id)) && !asked => Role::Inline,
            _ if attached || asked => Role::Attachment,
            _ => Role::Body,
        };
        Part {
            index,
            inside: inside[index],
            media: media(part),
            name: file_name(part),
            content_id: content_id.map(str::to_owned),
            role,
            bytes: match &part.body {
                PartType::Multipart(_) => 0,
                PartType::Binary(bytes) | PartType::InlineBinary(bytes) => bytes.len() as u64,
                _ => contents(part, file).len() as u64,
            },
        }
    };
    message.parts.iter().enumerate().map(one).collect()
}

/// The parts that the HTML shows, by the ID it uses for them.
fn content_ids(html: &str) -> HashSet<&str> {
    let end = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '&');
    let links = html.split("cid:").skip(1);
    links.filter_map(|rest| rest.split(end).next()).collect()
}

fn media(part: &MessagePart<'_>) -> String {
    match (part.content_type(), &part.body) {
        (Some(kind), _) => match kind.subtype() {
            Some(sub) => format!("{}/{sub}", kind.ctype()).to_lowercase(),
            None => kind.ctype().to_lowercase(),
        },
        (None, PartType::Html(_)) => "text/html".into(),
        (None, PartType::Text(_)) => "text/plain".into(),
        (None, PartType::Message(_)) => "message/rfc822".into(),
        (None, PartType::Multipart(_)) => "multipart/mixed".into(),
        (None, _) => "application/octet-stream".into(),
    }
}

/// A forwarded message often has no name, and is called after its subject.
fn file_name(part: &MessagePart<'_>) -> Option<String> {
    part.attachment_name().and_then(safe_name).or_else(|| {
        let subject = part.message()?.subject()?;
        safe_name(&format!("{}.eml", subject.trim()))
    })
}

/// The parser turns every text into UTF-8. That is right for reading and wrong
/// for a file, so texts are decoded again from what was sent.
fn contents(part: &MessagePart<'_>, file: &[u8]) -> Vec<u8> {
    let range = part.raw_body_offset() as usize..part.raw_end_offset() as usize;
    let sent = file.get(range).unwrap_or_default();
    match &part.body {
        PartType::Binary(bytes) | PartType::InlineBinary(bytes) => bytes.to_vec(),
        _ => match part.encoding {
            Encoding::Base64 => decoders::base64::base64_decode(sent),
            Encoding::QuotedPrintable => decoders::quoted_printable::quoted_printable_decode(sent),
            Encoding::None => None,
        }
        .unwrap_or_else(|| sent.to_vec()),
    }
}
