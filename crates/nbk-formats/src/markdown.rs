//! Any file as Markdown, for an AI and for reading along. What cannot be read
//! this way gives an error that says so.

use crate::component::Component;
use crate::doc::{Block, Document, Span, Table};
use crate::kind::{self, Group};
use crate::source::ReadSeek;
use crate::{Error, Result, Source, archive, html, ics, mail, mbox, office, pdf, table, text, vcf};
use std::io::{Read, Seek};

/// Rows of a table, or files in an archive, that go into the text.
const ROWS: usize = 2_000;
/// How wide a page is when nobody says so.
const WIDTH: u32 = 1_000;
/// The largest file that is read whole.
const MOST: u64 = 128 << 20;

/// Turns a file into Markdown. `name` only helps where the contents do not say
/// what it is.
pub fn read(file: Source, name: &str) -> Result<String> {
    let mut parts = file.parts();
    let kind = kind::of(&mut parts, name)?;
    let bytes = |mut parts: Box<dyn ReadSeek>| -> Result<Vec<u8>> {
        parts.rewind()?;
        let mut out = Vec::new();
        parts.take(MOST + 1).read_to_end(&mut out)?;
        match out.len() as u64 > MOST {
            true => Err(Error::too_much(crate::Limit::Input)),
            false => Ok(out),
        }
    };
    Ok(match kind.group {
        Group::Office => office::read(parts)?.markdown(),
        Group::Pdf => {
            let found = pdf::read(&bytes(parts)?)?;
            // Only the names of pages, or not even that.
            if found.blocks.iter().all(|b| matches!(b, Block::Part(_))) {
                return Err(Error::unsupported(
                    "a PDF without any text, such as a scan,",
                ));
            }
            found.markdown()
        }
        Group::Archive => listing(archive::list(parts)?).markdown(),
        Group::Mailbox => mailbox(mbox::list(parts, 0, ROWS)?).markdown(),
        Group::Table => table::document(&bytes(parts)?, ROWS)?.markdown(),
        Group::Web => html::document(&html::decode(&bytes(parts)?), WIDTH)?.markdown(),
        Group::Mail => letter(&mail::read(&bytes(parts)?)?)?.markdown(),
        Group::Calendar => calendar(&ics::read(&bytes(parts)?)?.components).markdown(),
        Group::Contacts => contacts(vcf::contacts(&bytes(parts)?)?).markdown(),
        Group::Text | Group::Markdown | Group::Log => text::decode(&bytes(parts)?).text,
        Group::Code | Group::Data | Group::Diff | Group::Drawing | Group::Notebook => {
            let code = Block::Code {
                language: kind.language,
                text: text::decode(&bytes(parts)?).text,
            };
            Document {
                blocks: vec![code],
                ..Document::default()
            }
            .markdown()
        }
        Group::Rtf | Group::Picture | Group::Sound | Group::Video | Group::Font | Group::Other => {
            return Err(Error::unsupported(format!(
                "text in a file of type {}",
                kind.media
            )));
        }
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
