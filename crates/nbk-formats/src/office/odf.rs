//! OpenDocument files, `.odt`, `.ods` and `.odp`, from LibreOffice and others.

use super::xml::{Piece, Tag, Xml};
use super::{Package, Places};
use crate::doc::{Block, Document, Span, Table, is_blank, push};
use crate::html;
use crate::source::ReadSeek;
use crate::{Error, Result};
use std::collections::HashMap;

/// More than this many rows of a sheet are left out, and the document says so.
const ROWS: usize = 20_000;
const COLUMNS: usize = 200;
const CELLS: usize = 500_000;

/// What a style does to text.
#[derive(Debug, Clone, Default)]
struct Look {
    above: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    hidden: Option<bool>,
    is: Option<Is>,
}

/// What the well-known styles are for. Their names are the same in every
/// language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Title,
    Quote,
    Code,
}

struct Reading {
    looks: HashMap<String, Look>,
    /// Lists that have numbers.
    numbered: HashMap<String, bool>,
    out: Document,
    cells: usize,
    places: Places,
}

/// A list we are inside of.
struct List {
    numbers: bool,
    next: u32,
    /// Its thing has not been written yet, so it still needs its dot.
    fresh: bool,
}

pub(super) fn read<R: ReadSeek>(package: &mut Package<R>, places: Places) -> Result<Document> {
    let missing = || Error::damaged("its main part is missing");
    let text = package.part("content.xml")?.ok_or_else(missing)?;
    let shared = package.part("styles.xml")?.unwrap_or_default();
    let mut reading = Reading {
        looks: HashMap::new(),
        numbered: HashMap::new(),
        out: Document::default(),
        cells: 0,
        places,
    };
    reading.styles(&shared)?;
    reading.styles(&text)?;
    reading.out.title = title(&package.part("meta.xml")?.unwrap_or_default());
    let mut xml = Xml::new(&text);
    while let Some(piece) = xml.next()? {
        if let Piece::Start(tag) = piece {
            match tag.name.as_str() {
                "body" => reading.body(&mut xml)?,
                // A key means that the contents are locked.
                "encryption-data" => return Err(Error::unsupported("a file with a password")),
                _ => {}
            }
        }
    }
    reading.out.hidden = reading.out.hidden.trim().to_owned();
    Ok(reading.out)
}

impl Reading {
    fn styles(&mut self, text: &str) -> Result<()> {
        let mut xml = Xml::new(text);
        let (mut style, mut list) = (None::<String>, None::<String>);
        while let Some(piece) = xml.next()? {
            let Piece::Start(tag) = piece else { continue };
            let value = |name| tag.get(name).map(str::to_owned);
            match tag.name.as_str() {
                "body" => return Ok(()),
                "style" => {
                    style = value("style:name");
                    let look = Look {
                        above: value("parent-style-name"),
                        ..Look::default()
                    };
                    self.looks.extend(style.clone().map(|name| (name, look)));
                }
                "text-properties" => {
                    let Some(look) = style.as_ref().and_then(|s| self.looks.get_mut(s)) else {
                        continue;
                    };
                    look.bold = tag
                        .get("fo:font-weight")
                        .map(|w| w != "normal")
                        .or(look.bold);
                    look.italic = tag
                        .get("fo:font-style")
                        .map(|w| w != "normal")
                        .or(look.italic);
                    let line = tag.get("text-line-through-style");
                    look.strike = line.map(|w| w != "none").or(look.strike);
                    let gone = tag.get("text:display").map(|d| d == "none");
                    look.hidden = gone.or(look.hidden);
                }
                "list-style" => list = value("style:name"),
                "list-level-style-number" | "list-level-style-bullet" => {
                    if let Some(list) = &list {
                        // The first depth speaks for the list.
                        let numbers = tag.name.ends_with("number");
                        self.numbered.entry(list.clone()).or_insert(numbers);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn look(&self, name: Option<&str>) -> Look {
        let (mut out, mut next) = (Look::default(), name.map(str::to_owned));
        for _ in 0..20 {
            // Some files use these without saying what they are.
            out.is = out.is.or(match next.as_deref() {
                Some("Title") => Some(Is::Title),
                Some("Quotations" | "Quote") => Some(Is::Quote),
                Some("Preformatted_20_Text") => Some(Is::Code),
                _ => None,
            });
            let Some(look) = next.as_ref().and_then(|n| self.looks.get(n)) else {
                break;
            };
            out.bold = out.bold.or(look.bold);
            out.italic = out.italic.or(look.italic);
            out.strike = out.strike.or(look.strike);
            out.hidden = out.hidden.or(look.hidden);
            next.clone_from(&look.above);
        }
        out
    }

    fn body(&mut self, xml: &mut Xml<'_>) -> Result<()> {
        let mut lists: Vec<List> = Vec::new();
        let mut slides = 0;
        // Sheets are tables with a name. In a text, a table is only a table.
        let mut sheets = false;
        while let Some(piece) = xml.next()? {
            let tag = match piece {
                Piece::Start(tag) => tag,
                Piece::End(name) => {
                    match name.as_str() {
                        "list" => drop(lists.pop()),
                        "body" => return Ok(()),
                        _ => {}
                    }
                    continue;
                }
                Piece::Text(_) => continue,
            };
            match tag.name.as_str() {
                "spreadsheet" => sheets = true,
                "tracked-changes" | "annotation" | "forms" | "table-of-content-source" => {
                    xml.skip()?
                }
                "page" => {
                    slides += 1;
                    self.out.blocks.push(Block::Part(format!("Slide {slides}")));
                }
                "list" => {
                    let known = tag
                        .get("text:style-name")
                        .and_then(|s| self.numbered.get(s));
                    let above = lists.last().is_some_and(|l: &List| l.numbers);
                    lists.push(List {
                        numbers: known.copied().unwrap_or(above),
                        next: 1,
                        fresh: false,
                    });
                }
                "list-item" => {
                    if let Some(list) = lists.last_mut() {
                        list.fresh = true;
                    }
                }
                "h" => {
                    let level = tag.number("outline-level").unwrap_or(1).clamp(1, 6) as u8;
                    let text = self.line(xml, &tag)?;
                    if !is_blank(&text) {
                        self.out.blocks.push(Block::Heading { level, text });
                    }
                }
                "p" => {
                    let is = self.look(tag.get("text:style-name")).is;
                    let text = self.line(xml, &tag)?;
                    let words = || text.iter().map(|s| s.text.as_str()).collect();
                    let block = match is {
                        _ if is_blank(&text) => continue,
                        Some(Is::Title) => Block::Heading { level: 1, text },
                        Some(Is::Quote) => Block::Quote(text),
                        Some(Is::Code) => Block::Code {
                            language: None,
                            text: words(),
                        },
                        None => shaped(text, &mut lists),
                    };
                    self.out.blocks.push(block);
                }
                "table" => {
                    let name = tag.get("table:name").unwrap_or_default();
                    if sheets {
                        self.out.blocks.push(Block::Part(name.to_owned()));
                    }
                    let table = self.table(xml, sheets)?;
                    if !table.rows.is_empty() {
                        self.out.blocks.push(Block::Table(table));
                    }
                }
                // How a picture is described.
                "title" | "desc" => {
                    let words = xml.text()?.trim().to_owned();
                    if !words.is_empty() {
                        self.out.blocks.push(Block::Picture(words));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The text of the paragraph that just started.
    fn line(&mut self, xml: &mut Xml<'_>, tag: &Tag) -> Result<Vec<Span>> {
        let mut out = Vec::new();
        // How it looks at each depth, with the link around it.
        let mut looks = vec![(self.look(tag.get("text:style-name")), None::<String>)];
        // Headings are bold by themselves, which says nothing.
        if tag.name == "h" {
            (looks[0].0.bold, looks[0].0.italic) = (None, None);
        }
        while let Some(piece) = xml.next()? {
            let (look, link) = looks.last().cloned().unwrap_or_default();
            let text = match piece {
                Piece::Text(text) => spaces(&text),
                Piece::End(_) => {
                    looks.pop();
                    if looks.is_empty() {
                        break;
                    }
                    continue;
                }
                Piece::Start(tag) => match tag.name.as_str() {
                    "s" => {
                        xml.skip()?;
                        " ".repeat(tag.number("c").unwrap_or(1).clamp(1, 1000) as usize)
                    }
                    "tab" => {
                        xml.skip()?;
                        "\t".into()
                    }
                    "line-break" => {
                        xml.skip()?;
                        "\n".into()
                    }
                    "note" => format!(" ({})", self.note(xml)?),
                    "annotation" | "frame" | "ruby-text" => {
                        xml.skip()?;
                        continue;
                    }
                    name => {
                        let own = self.look(tag.get("text:style-name").filter(|_| name != "a"));
                        let look = Look {
                            above: None,
                            is: None,
                            bold: own.bold.or(look.bold),
                            italic: own.italic.or(look.italic),
                            strike: own.strike.or(look.strike),
                            hidden: own.hidden.or(look.hidden),
                        };
                        let leads = tag.get("xlink:href").and_then(html::address);
                        looks.push((look, leads.or(link)));
                        continue;
                    }
                },
            };
            if look.hidden == Some(true) {
                self.out.hidden.push_str(&text);
                continue;
            }
            // Two spaces in a row are written in another way, so these are the
            // same as one.
            let double = |out: &Vec<Span>| {
                out.last()
                    .is_none_or(|s: &Span| s.text.ends_with([' ', '\n']))
            };
            let text = match text.starts_with(' ') && double(&out) && text.trim() != "" {
                true => text.trim_start().to_owned(),
                false => text,
            };
            push(
                &mut out,
                Span {
                    text,
                    bold: look.bold == Some(true),
                    italic: look.italic == Some(true),
                    strike: look.strike == Some(true),
                    code: false,
                    link,
                },
            );
        }
        Ok(out)
    }

    /// A note at the foot of a page, put where it belongs.
    fn note(&mut self, xml: &mut Xml<'_>) -> Result<String> {
        let mut out = String::new();
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(tag) if tag.name == "note-citation" => xml.skip()?,
                Piece::Start(_) => {}
                Piece::Text(text) => out.push_str(&text),
                Piece::End(name) if name == "note" => break,
                Piece::End(_) => {}
            }
        }
        Ok(out.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn table(&mut self, xml: &mut Xml<'_>, sheet: bool) -> Result<Table> {
        let mut table = Table::default();
        let (mut row, mut again, mut in_head) = (Vec::new(), 1, false);
        // Empty rows only count if something follows them.
        let mut gap = 0_i64;
        let most_empty = match self.places {
            Places::Kept => ROWS as i64,
            Places::Free => 3,
        };
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(tag) => match tag.name.as_str() {
                    "table-header-rows" => in_head = true,
                    "table-row" => {
                        // The rest of a sheet is one empty row, a million times.
                        again = tag.number("number-rows-repeated").unwrap_or(1).max(1);
                        row = Vec::new();
                    }
                    "table-cell" | "covered-table-cell" => {
                        let times = tag.number("number-columns-repeated").unwrap_or(1).max(1);
                        let cell = self.cell(xml, &tag.name)?;
                        let room = COLUMNS.saturating_sub(row.len());
                        let times = usize::try_from(times).unwrap_or(usize::MAX);
                        self.out.cut |= !cell.is_empty() && times > room;
                        row.extend(std::iter::repeat_n(cell, times.min(room)));
                    }
                    "shapes" | "annotation" => xml.skip()?,
                    _ => {}
                },
                Piece::End(name) => match name.as_str() {
                    "table-row" => {
                        while row.last().is_some_and(Vec::is_empty) {
                            row.pop();
                        }
                        table.head |= in_head;
                        if row.is_empty() {
                            gap = gap.saturating_add(again).min(most_empty);
                            continue;
                        }
                        let empty = std::iter::repeat_n(&[][..], gap as usize);
                        let full = std::iter::repeat_n(&row[..], again.min(ROWS as i64) as usize);
                        gap = 0;
                        for row in empty.chain(full) {
                            if table.rows.len() >= ROWS || self.cells >= CELLS {
                                self.out.cut = true;
                                break;
                            }
                            self.cells += row.len().max(1);
                            table.rows.push(row.to_vec());
                        }
                    }
                    "table-header-rows" => in_head = false,
                    "table" => break,
                    _ => {}
                },
                Piece::Text(_) => {}
            }
        }
        while table.rows.last().is_some_and(Vec::is_empty) {
            table.rows.pop();
        }
        table.head |= !sheet && table.rows.len() > 1;
        Ok(table)
    }

    /// The words in a cell, which are already the way people see them.
    fn cell(&mut self, xml: &mut Xml<'_>, until: &str) -> Result<Vec<Span>> {
        let mut out = Vec::new();
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(tag) => match tag.name.as_str() {
                    "p" | "h" => {
                        let line = self.line(xml, &tag)?;
                        if !out.is_empty() && !line.is_empty() {
                            push(&mut out, Span::new("\n"));
                        }
                        line.into_iter().for_each(|span| push(&mut out, span));
                    }
                    "annotation" | "frame" => xml.skip()?,
                    _ => {}
                },
                Piece::End(name) if name == until => break,
                _ => {}
            }
        }
        Ok(out)
    }
}

/// A paragraph in a list gets a dot or a number, if it is the first of its
/// thing.
fn shaped(text: Vec<Span>, lists: &mut [List]) -> Block {
    let depth = lists.len().saturating_sub(1).min(9) as u8;
    let Some(list) = lists.last_mut().filter(|l| l.fresh) else {
        return Block::Paragraph(text);
    };
    list.fresh = false;
    let number = list.next;
    list.next = number.saturating_add(1);
    Block::Item {
        depth,
        number: list.numbers.then_some(number),
        done: None,
        text,
    }
}

/// Line breaks and tabs in the file are only there to make it look nice.
fn spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match matches!(c, ' ' | '\t' | '\n' | '\r') {
            true if out.ends_with(' ') => {}
            true => out.push(' '),
            false => out.push(c),
        }
    }
    out
}

fn title(text: &str) -> Option<String> {
    let mut xml = Xml::new(text);
    while let Ok(Some(piece)) = xml.next() {
        if matches!(&piece, Piece::Start(tag) if tag.name == "title") {
            let title = xml.text().ok()?.trim().to_owned();
            return (!title.is_empty()).then_some(title);
        }
    }
    None
}
