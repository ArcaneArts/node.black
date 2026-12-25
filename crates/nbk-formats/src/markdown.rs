//! Any file as Markdown, for an AI and for reading along. What cannot be read
//! this way gives an error that says so.

use crate::component::Component;
use crate::doc::{Block, Document, Span, Table};
use crate::kind::{self, Group, Kind};
use crate::source::ReadSeek;
use crate::{
    Error, Result, Source, archive, html, ics, mail, mbox, notebook, office, pdf, rtf, table, text,
    vcf,
};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek};

/// Rows of a table, or files in an archive, that go into the text.
const ROWS: usize = 2_000;
/// How wide a page is when nobody says so.
const WIDTH: u32 = 1_000;
/// The largest file that is read whole.
const MOST: u64 = 128 << 20;

/// What a search wants from a file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    /// The title the file has inside, if it has one.
    pub title: Option<String>,
    /// Its text, without any marks. A long one is cut.
    pub text: String,
    /// Where its links lead.
    pub links: Vec<String>,
    /// When it was written or happened, in milliseconds since 1970, if that is
    /// said inside.
    pub when: Option<i64>,
}

/// How much text of one file a search gets to see.
const SEEN: usize = 1 << 20;
const LINKS: usize = 200;

/// Gets the text and the links out of a file, for a search. Text that is hidden
/// from people is left out, so nobody finds a file by words that they cannot
/// see in it.
pub fn found(file: Source, name: &str) -> Result<Found> {
    let mut parts = file.parts();
    let kind = kind::of(&mut parts, name)?;
    let mut out = match open(parts, &kind)? {
        Opened::Text(text) | Opened::Code(text) => Found {
            text,
            ..Found::default()
        },
        Opened::Document(document, when) => {
            let spans = document.blocks.iter().flat_map(spans);
            let mut links: Vec<String> = Vec::new();
            for link in spans.filter_map(|s| s.link.as_ref()) {
                if links.len() < LINKS && !links.contains(link) {
                    links.push(link.clone());
                }
            }
            Found {
                text: document.text(),
                title: document.title,
                links,
                when,
            }
        }
    };
    let mut end = SEEN.min(out.text.len());
    while !out.text.is_char_boundary(end) {
        end -= 1;
    }
    out.text.truncate(end);
    Ok(out)
}

fn spans(block: &Block) -> Vec<&Span> {
    match block {
        Block::Heading { text, .. }
        | Block::Paragraph(text)
        | Block::Item { text, .. }
        | Block::Quote(text) => text.iter().collect(),
        Block::Table(table) => table.rows.iter().flatten().flatten().collect(),
        Block::Code { .. } | Block::Picture(_) | Block::Part(_) => Vec::new(),
    }
}

/// A file, taken apart as far as it can be.
enum Opened {
    /// Text that is Markdown already, or as good as.
    Text(String),
    /// Text where every space counts.
    Code(String),
    /// Everything else, and when it was written.
    Document(Document, Option<i64>),
}

/// Turns a file into Markdown. `name` only helps where the contents do not say
/// what it is.
pub fn read(file: Source, name: &str) -> Result<String> {
    let mut parts = file.parts();
    let kind = kind::of(&mut parts, name)?;
    Ok(match open(parts, &kind)? {
        Opened::Text(text) => text,
        Opened::Code(text) => {
            let language = kind.language;
            let blocks = vec![Block::Code { language, text }];
            Document {
                blocks,
                ..Document::default()
            }
            .markdown()
        }
        // Only the names of pages, or not even that.
        Opened::Document(found, _)
            if found.blocks.iter().all(|b| matches!(b, Block::Part(_)))
                && kind.group == Group::Pdf =>
        {
            return Err(Error::unsupported(
                "a PDF without any text, such as a scan,",
            ));
        }
        Opened::Document(found, _) => found.markdown(),
    })
}

fn open(mut parts: Box<dyn ReadSeek>, kind: &Kind) -> Result<Opened> {
    let plain = |document| Opened::Document(document, None);
    // These are read in part, however large they are.
    match kind.group {
        Group::Office => return Ok(plain(office::read(parts)?)),
        Group::Archive => return Ok(plain(listing(archive::list(parts)?))),
        Group::Mailbox => return Ok(plain(mailbox(mbox::list(parts, 0, ROWS)?))),
        Group::Picture | Group::Sound | Group::Video | Group::Font | Group::Other => {
            let what = format!("text in a file of type {}", kind.media);
            return Err(Error::unsupported(what));
        }
        _ => {}
    }
    parts.rewind()?;
    let mut bytes = Vec::new();
    parts.take(MOST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST {
        return Err(Error::too_much(crate::Limit::Input));
    }
    Ok(match kind.group {
        Group::Pdf => plain(pdf::read(&bytes)?),
        Group::Rtf => plain(rtf::read(&bytes)?),
        Group::Notebook => Opened::Text(notebook::markdown(&bytes)?),
        Group::Table => plain(table::document(&bytes, ROWS)?),
        Group::Web => plain(html::document(&html::decode(&bytes), WIDTH)?),
        Group::Mail => {
            let mail = mail::read(&bytes)?;
            Opened::Document(letter(&mail)?, mail.sent.map(|s| s.at))
        }
        Group::Calendar => plain(calendar(&ics::read(&bytes)?.components)),
        Group::Contacts => plain(contacts(vcf::contacts(&bytes)?)),
        Group::Text | Group::Markdown | Group::Log => Opened::Text(text::decode(&bytes).text),
        _ => Opened::Code(text::decode(&bytes).text),
    })
}

fn heading(level: u8, text: &str) -> Block {
    Block::Heading {
        level,
        text: vec![Span::new(text)],
    }
}

fn line(text: impl Into<String>) -> Block {
    Block::Paragraph(vec![Span::new(text)])
}

/// `**Name:** value`, if there is a value.
fn fact(name: &str, value: &str) -> Option<Block> {
    let name = Span {
        text: format!("{name}:"),
        bold: true,
        ..Span::default()
    };
    let text = vec![name, Span::new(format!(" {}", value.trim()))];
    (!value.trim().is_empty()).then_some(Block::Item {
        depth: 0,
        number: None,
        done: None,
        text,
    })
}

fn table_of(head: &[&str], rows: impl Iterator<Item = Vec<String>>) -> Block {
    let cell = |text: String| vec![Span::new(text)];
    let first = head.iter().map(|h| cell((*h).to_owned())).collect();
    let rows = rows.map(|row| row.into_iter().map(cell).collect());
    Block::Table(Table {
        head: true,
        rows: std::iter::once(first).chain(rows).collect(),
    })
}

fn listing(found: archive::Listing) -> Document {
    let cut = found.cut || found.entries.len() > ROWS;
    let rows = found.entries.into_iter().take(ROWS).map(|e| {
        let size = if e.folder {
            String::new()
        } else {
            e.bytes.to_string()
        };
        vec![e.path, size, e.modified.unwrap_or_default()]
    });
    Document {
        blocks: vec![table_of(&["File", "Bytes", "Changed"], rows)],
        cut,
        ..Document::default()
    }
}

fn people(all: &[mail::Person]) -> String {
    let one = |p: &mail::Person| match &p.name {
        Some(name) => format!("{name} <{}>", p.address),
        None => p.address.clone(),
    };
    all.iter().map(one).collect::<Vec<_>>().join(", ")
}

fn moment(sent: Option<mail::Sent>) -> String {
    let moment = sent.and_then(|s| {
        let zone = jiff::tz::Offset::from_seconds(s.ahead.checked_mul(60)?).ok()?;
        let at = jiff::Timestamp::from_millisecond(s.at).ok()?;
        Some(zone.to_datetime(at).strftime("%Y-%m-%d %H:%M").to_string())
    });
    moment.unwrap_or_default()
}

fn mailbox(page: mbox::Page) -> Document {
    let rows = page
        .messages
        .into_iter()
        .map(|m| vec![moment(m.head.sent), people(&m.head.from), m.head.subject]);
    Document {
        blocks: vec![table_of(&["Sent", "From", "Subject"], rows)],
        cut: page.next.is_some(),
        ..Document::default()
    }
}

fn letter(mail: &mail::Mail) -> Result<Document> {
    let mut blocks = vec![heading(1, &mail.subject)];
    let facts = [
        ("From", people(&mail.from)),
        ("To", people(&mail.to)),
        ("Copy", people(&mail.cc)),
        ("Sent", moment(mail.sent)),
    ];
    blocks.extend(facts.iter().filter_map(|(name, value)| fact(name, value)));
    let mut hidden = String::new();
    // The page has headings, lists and links, which the plain text lost.
    let page = mail
        .html
        .as_ref()
        .and_then(|h| html::document(h, WIDTH).ok());
    match page {
        Some(page) => {
            blocks.extend(page.blocks);
            hidden = page.hidden;
        }
        None => blocks.extend(
            mail.text
                .split("\n\n")
                .filter(|t| !t.trim().is_empty())
                .map(line),
        ),
    }
    let files: Vec<_> = mail.attachments().collect();
    if !files.is_empty() {
        blocks.push(heading(2, "Attachments"));
        let rows = files.into_iter().map(|p| {
            vec![
                p.name.clone().unwrap_or_default(),
                p.media.clone(),
                p.bytes.to_string(),
            ]
        });
        blocks.push(table_of(&["File", "Type", "Bytes"], rows));
    }
    Ok(Document {
        blocks,
        hidden,
        ..Document::default()
    })
}

fn calendar(all: &[Component]) -> Document {
    let mut blocks = Vec::new();
    let mut left: Vec<&Component> = all.iter().rev().collect();
    while let Some(one) = left.pop() {
        left.extend(one.components.iter().rev());
        if one.name == "VCALENDAR"
            && let Some(name) = one.text("X-WR-CALNAME")
        {
            blocks.push(heading(1, &name));
        }
        if !matches!(one.name.as_str(), "VEVENT" | "VTODO" | "VJOURNAL") {
            continue;
        }
        blocks.push(heading(
            2,
            &one.text("SUMMARY").unwrap_or_else(|| "Untitled".into()),
        ));
        let time = |name| {
            let property = one.get(name)?;
            Some(match property.when() {
                Ok(ics::When::Day(day)) => day.to_string(),
                Ok(ics::When::Floating(at)) => at.strftime("%Y-%m-%d %H:%M").to_string(),
                Ok(ics::When::Utc(at)) => at.strftime("%Y-%m-%d %H:%M UTC").to_string(),
                Ok(ics::When::Zoned { at, zone }) => {
                    format!("{} {zone}", at.strftime("%Y-%m-%d %H:%M"))
                }
                Err(_) => property.value.clone(),
            })
        };
        let people = |name| {
            let all = one.all(name).map(|p| {
                let address = p.value.trim_start_matches("mailto:").to_owned();
                p.param("CN").map_or(address, str::to_owned)
            });
            all.collect::<Vec<_>>().join(", ")
        };
        let facts = [
            ("Starts", time("DTSTART").unwrap_or_default()),
            ("Ends", time("DTEND").unwrap_or_default()),
            (
                "Lasts",
                one.get("DURATION")
                    .map(|d| d.value.clone())
                    .unwrap_or_default(),
            ),
            ("Due", time("DUE").unwrap_or_default()),
            (
                "Repeats",
                one.get("RRULE")
                    .map(|r| r.value.clone())
                    .unwrap_or_default(),
            ),
            ("Where", one.text("LOCATION").unwrap_or_default()),
            ("From", people("ORGANIZER")),
            ("With", people("ATTENDEE")),
        ];
        blocks.extend(facts.iter().filter_map(|(name, value)| fact(name, value)));
        blocks.extend(one.text("DESCRIPTION").map(line));
    }
    Document {
        blocks,
        ..Document::default()
    }
}

fn contacts(all: Vec<vcf::Contact>) -> Document {
    let mut blocks = Vec::new();
    for one in all {
        blocks.push(heading(2, &one.name));
        let mut add = |name: &str, value: &str| blocks.extend(fact(name, value));
        add("Works at", &one.organization.join(", "));
        add("As", one.title.as_deref().unwrap_or_default());
        for (name, all) in [
            ("Mail", &one.emails),
            ("Phone", &one.phones),
            ("Address", &one.addresses),
            ("Link", &one.links),
        ] {
            for labelled in all {
                let name = match labelled.label.is_empty() {
                    true => name.to_owned(),
                    false => format!("{name}, {}", labelled.label),
                };
                add(&name, &labelled.value.replace('\n', ", "));
            }
        }
        add("Note", one.note.as_deref().unwrap_or_default());
    }
    Document {
        blocks,
        ..Document::default()
    }
}
