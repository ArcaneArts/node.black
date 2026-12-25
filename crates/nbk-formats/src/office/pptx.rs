//! PowerPoint files, `.pptx`: the words of each slide, in order, and the notes.

use super::xml::{Piece, Xml};
use super::{Package, title};
use crate::Result;
use crate::doc::{Block, Document, Span, Table, is_blank, push};
use crate::html;
use crate::source::ReadSeek;
use std::collections::HashMap;

pub(super) fn read<R: ReadSeek>(
    package: &mut Package<R>,
    main: &str,
    text: &str,
) -> Result<Document> {
    let links = package.links(main)?;
    let mut out = Document {
        title: title(package),
        ..Document::default()
    };
    let (mut xml, mut number) = (Xml::new(text), 0);
    while let Some(piece) = xml.next()? {
        let Piece::Start(tag) = piece else { continue };
        let slide = tag.get("r:id").filter(|_| tag.name == "sldId");
        let Some(part) = slide.and_then(|id| links.get(id)) else {
            continue;
        };
        let Some(text) = package.part(part)? else {
            continue;
        };
        number += 1;
        let its = package.links(part)?;
        let (hidden, mut blocks) = slide_of(&text, &its)?;
        out.blocks.push(Block::Part(match hidden {
            true => format!("Slide {number} (hidden)"),
            false => format!("Slide {number}"),
        }));
        out.blocks.append(&mut blocks);
        let notes = package.linked(part, "notesSlide")?.into_iter().next();
        if let Some((_, notes)) = notes
            && let Some(text) = package.part(&notes)?
        {
            let (_, blocks) = slide_of(&text, &HashMap::new())?;
            let lines = blocks.into_iter().filter_map(|b| match b {
                Block::Paragraph(text) | Block::Item { text, .. } => Some(text),
                _ => None,
            });
            let mut all = Vec::new();
            for line in lines {
                let start = if all.is_empty() { "Notes: " } else { "\n" };
                push(&mut all, Span::new(start));
                line.into_iter().for_each(|span| push(&mut all, span));
            }
            if !all.is_empty() {
                out.blocks.push(Block::Quote(all));
            }
        }
    }
    Ok(out)
}

/// What a shape is for, as far as the slide says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Title,
    /// The main text, which has dots unless it says otherwise.
    Body,
    /// The number of the slide, the day, the small print.
    Edge,
    Free,
}

fn slide_of(text: &str, links: &HashMap<String, String>) -> Result<(bool, Vec<Block>)> {
    let (mut out, mut xml) = (Vec::new(), Xml::new(text));
    let (mut hidden, mut place) = (false, Place::Free);
    while let Some(piece) = xml.next()? {
        let Piece::Start(tag) = piece else { continue };
        match tag.name.as_str() {
            "sld" => hidden = tag.get("show") == Some("0"),
            "sp" => place = Place::Free,
            "ph" => {
                place = match tag.get("type") {
                    Some("title" | "ctrTitle") => Place::Title,
                    Some("sldNum" | "dt" | "ftr" | "hdr") => Place::Edge,
                    Some("subTitle") => Place::Free,
                    _ => Place::Body,
                }
            }
            "p" if place == Place::Edge => xml.skip()?,
            "p" => out.extend(paragraph(&mut xml, links, place)?),
            "tbl" => {
                let table = table(&mut xml, links)?;
                out.push(Block::Table(table));
            }
            "cNvPr" => {
                let words = tag.get("descr").unwrap_or_default().trim();
                if !words.is_empty() {
                    out.push(Block::Picture(words.to_owned()));
                }
            }
            "Fallback" => xml.skip()?,
            _ => {}
        }
    }
    Ok((hidden, out))
}

fn paragraph(
    xml: &mut Xml<'_>,
    links: &HashMap<String, String>,
    place: Place,
) -> Result<Option<Block>> {
    let (mut line, mut look) = (Vec::new(), Span::default());
    let (mut depth, mut dots, mut numbers) = (0, place == Place::Body, false);
    while let Some(piece) = xml.next()? {
        let tag = match piece {
            Piece::Start(tag) => tag,
            Piece::End(name) if name == "p" => break,
            _ => continue,
        };
        match tag.name.as_str() {
            "pPr" => depth = tag.number("lvl").unwrap_or(0).clamp(0, 9) as u8,
            "buNone" => dots = false,
            "buChar" | "buBlip" => dots = true,
            "buAutoNum" => (dots, numbers) = (true, true),
            "r" | "fld" => look = Span::default(),
            "rPr" => {
                let on = |name| matches!(tag.get(name), Some("1" | "true"));
                (look.bold, look.italic) = (on("b"), on("i"));
                look.strike = matches!(tag.get("strike"), Some("sngStrike" | "dblStrike"));
            }
            "hlinkClick" => {
                let link = tag.get("r:id").and_then(|id| links.get(id));
                look.link = link.and_then(|l| html::address(l));
            }
            "t" => {
                let text = xml.text()?;
                push(
                    &mut line,
                    Span {
                        text,
                        ..look.clone()
                    },
                );
            }
            "br" => push(&mut line, Span::new("\n")),
            _ => {}
        }
    }
    if is_blank(&line) {
        return Ok(None);
    }
    Ok(Some(match place {
        Place::Title => Block::Heading {
            level: 2,
            text: line,
        },
        _ if dots => Block::Item {
            depth,
            // PowerPoint counts for itself. One is right for Markdown.
            number: numbers.then_some(1),
            done: None,
            text: line,
        },
        _ => Block::Paragraph(line),
    }))
}

fn table(xml: &mut Xml<'_>, links: &HashMap<String, String>) -> Result<Table> {
    let mut table = Table::default();
    while let Some(piece) = xml.next()? {
        match piece {
            Piece::Start(tag) => match tag.name.as_str() {
                "tblPr" => table.head = tag.get("firstRow") == Some("1"),
                "tr" => table.rows.push(Vec::new()),
                "tc" => {
                    if let Some(row) = table.rows.last_mut() {
                        row.push(Vec::new());
                    }
                }
                "p" => {
                    let found = paragraph(xml, links, Place::Free)?;
                    let cell = table.rows.last_mut().and_then(|r| r.last_mut());
                    if let (Some(Block::Paragraph(line)), Some(cell)) = (found, cell) {
                        if !cell.is_empty() {
                            push(cell, Span::new("\n"));
                        }
                        line.into_iter().for_each(|span| push(cell, span));
                    }
                }
                _ => {}
            },
            Piece::End(name) if name == "tbl" => break,
            _ => {}
        }
    }
    Ok(table)
}
