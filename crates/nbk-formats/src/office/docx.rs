//! Word files, `.docx`.

use super::xml::{Piece, Tag, Xml};
use super::{Package, title};
use crate::Result;
use crate::doc::{Block, Document, Span, Table, flat, is_blank, push};
use crate::html;
use crate::source::ReadSeek;
use std::collections::HashMap;

/// What a style means for reading.
#[derive(Debug, Clone, Default)]
struct Style {
    based_on: Option<String>,
    /// 1 to 9 for a heading, 0 for ordinary text.
    level: Option<u8>,
    list: Option<(String, u8)>,
    code: bool,
    quote: bool,
    hidden: bool,
}

/// How each depth of a list is counted.
type Counting = HashMap<(String, u8), Count>;

#[derive(Debug, Clone, Copy)]
struct Count {
    numbers: bool,
    first: u32,
    /// Some lists have a box for a dot.
    done: Option<bool>,
}

impl Default for Count {
    fn default() -> Self {
        Self {
            numbers: false,
            first: 1,
            done: None,
        }
    }
}

struct Word {
    styles: HashMap<String, Style>,
    counting: Counting,
    links: HashMap<String, String>,
    /// The next number of each list, by depth.
    next: HashMap<String, [Option<u32>; 10]>,
    hidden: String,
    /// The notes the text points at, in the order it does. That is their number.
    notes: Vec<(&'static str, String)>,
}

/// What a paragraph is, from its own words and its style.
#[derive(Debug, Clone, Default)]
struct Shape {
    style: Option<String>,
    level: Option<u8>,
    list: Option<(Option<String>, Option<u8>)>,
}

pub(super) fn read<R: ReadSeek>(
    package: &mut Package<R>,
    main: &str,
    text: &str,
) -> Result<Document> {
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let beside = |name: &str| format!("{folder}/{name}");
    let mut word = Word {
        styles: styles(&package.part(&beside("styles.xml"))?.unwrap_or_default())?,
        counting: counting(&package.part(&beside("numbering.xml"))?.unwrap_or_default())?,
        links: package.links(main)?,
        next: HashMap::new(),
        hidden: String::new(),
        notes: Vec::new(),
    };
    let mut out = Document {
        title: title(package),
        ..Document::default()
    };
    word.blocks(&mut Xml::new(text), "document", &mut out.blocks)?;
    // Notes stand at the end, each with the number the text has for it.
    let mut notes = Vec::new();
    for (part, element) in [("footnotes.xml", "footnote"), ("endnotes.xml", "endnote")] {
        let Some(text) = package.part(&beside(part))? else {
            continue;
        };
        let mut xml = Xml::new(&text);
        while let Some(piece) = xml.next()? {
            let Piece::Start(tag) = piece else { continue };
            let id = tag.get("id").filter(|_| tag.name == element);
            // The first two are only the lines above the notes, and nothing
            // points at them.
            let known = |id: &str| {
                word.notes
                    .iter()
                    .position(|(e, n)| *e == element && n == id)
            };
            if let Some(number) = id.and_then(known) {
                let mut blocks = Vec::new();
                word.blocks(&mut xml, element, &mut blocks)?;
                if let Some(Block::Paragraph(line)) = blocks.first_mut() {
                    if let Some(first) = line.first_mut() {
                        first.text = first.text.trim_start().to_owned();
                    }
                    line.insert(0, Span::new(format!("[{}] ", number + 1)));
                }
                notes.push((number, blocks));
            }
        }
    }
    notes.sort_by_key(|(number, _)| *number);
    out.blocks
        .extend(notes.into_iter().flat_map(|(_, blocks)| blocks));
    out.hidden = word.hidden.trim().to_owned();
    Ok(out)
}

impl Word {
    /// Paragraphs and tables, up to the end of an element.
    fn blocks(&mut self, xml: &mut Xml<'_>, until: &str, out: &mut Vec<Block>) -> Result<()> {
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(tag) => match tag.name.as_str() {
                    "p" => self.paragraph(xml, out)?,
                    "tbl" => {
                        let table = self.table(xml)?;
                        out.push(Block::Table(table));
                    }
                    // A copy for old programs, and what was deleted.
                    "Fallback" | "del" | "moveFrom" | "sectPr" | "sdtPr" => xml.skip()?,
                    _ => {}
                },
                Piece::End(name) if name == until => return Ok(()),
                _ => {}
            }
        }
        Ok(())
    }

    fn table(&mut self, xml: &mut Xml<'_>) -> Result<Table> {
        let mut table = Table::default();
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(tag) => match tag.name.as_str() {
                    "tr" => table.rows.push(Vec::new()),
                    "tblHeader" if table.rows.len() == 1 => table.head = tag.is_on(),
                    // Cells that go across stand once, and leave the others empty.
                    "gridSpan" => {
                        let more = tag.number("val").unwrap_or(1).clamp(1, 60) - 1;
                        if let Some(row) = table.rows.last_mut() {
                            row.extend((0..more).map(|_| Vec::new()));
                        }
                    }
                    "tc" => {
                        let mut inside = Vec::new();
                        let across = self.cell(xml, &mut inside)?;
                        if let Some(row) = table.rows.last_mut() {
                            row.push(one_cell(inside));
                            row.extend((1..across).map(|_| Vec::new()));
                        }
                    }
                    "Fallback" | "del" => xml.skip()?,
                    _ => {}
                },
                Piece::End(name) if name == "tbl" => break,
                _ => {}
            }
        }
        // The first row nearly always says what the columns are, and Word does
        // not make people say so.
        table.head |= table.rows.len() > 1;
        Ok(table)
    }

    /// Returns how many columns the cell takes.
    fn cell(&mut self, xml: &mut Xml<'_>, out: &mut Vec<Block>) -> Result<usize> {
        let mut across = 1;
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(tag) => match tag.name.as_str() {
                    "gridSpan" => across = tag.number("val").unwrap_or(1).clamp(1, 60) as usize,
                    "p" => self.paragraph(xml, out)?,
                    "tbl" => {
                        let table = self.table(xml)?;
                        out.push(Block::Table(table));
                    }
                    "Fallback" | "del" | "moveFrom" => xml.skip()?,
                    _ => {}
                },
                Piece::End(name) if name == "tc" => break,
                _ => {}
            }
        }
        Ok(across)
    }

    fn paragraph(&mut self, xml: &mut Xml<'_>, out: &mut Vec<Block>) -> Result<()> {
        let mut shape = Shape::default();
        let mut line: Vec<Span> = Vec::new();
        // The look of the run we are in, and the link around it.
        let (mut look, mut link) = (Span::default(), None);
        let (mut hidden, mut in_run) = (false, false);
        let mut after = Vec::new();
        while let Some(piece) = xml.next()? {
            let tag = match piece {
                Piece::Start(tag) => tag,
                Piece::End(name) => {
                    match name.as_str() {
                        "p" => break,
                        "hyperlink" => link = None,
                        "r" => in_run = false,
                        _ => {}
                    }
                    continue;
                }
                Piece::Text(_) => continue,
            };
            let mut add = |text: String, word: &mut Self| match hidden {
                true => word.hidden.push_str(&text),
                false => push(
                    &mut line,
                    Span {
                        text,
                        link: link.clone(),
                        ..look.clone()
                    },
                ),
            };
            match tag.name.as_str() {
                "r" => (look, hidden, in_run) = (Span::default(), false, true),
                "pStyle" => shape.style = tag.get("val").map(str::to_owned),
                "outlineLvl" => shape.level = level(&tag),
                "ilvl" => {
                    let depth = tag.number("val").map(|d| d.clamp(0, 9) as u8);
                    shape.list.get_or_insert_default().1 = depth;
                }
                "numId" => shape.list.get_or_insert_default().0 = tag.get("val").map(str::to_owned),
                "b" if in_run => look.bold = tag.is_on(),
                "i" if in_run => look.italic = tag.is_on(),
                "strike" | "dstrike" if in_run => look.strike = tag.is_on(),
                "vanish" | "webHidden" if in_run => hidden |= tag.is_on(),
                // Half points. Nobody can read two of them.
                "sz" if in_run => hidden |= tag.number("val").is_some_and(|n| n <= 4),
                "color" if in_run => {
                    let white = tag
                        .get("val")
                        .is_some_and(|v| v.eq_ignore_ascii_case("ffffff"));
                    hidden |= white;
                }
                // White on something is fine.
                "shd" | "highlight" if in_run => {
                    let fill = tag.get("fill").or(tag.get("val")).unwrap_or_default();
                    if !matches!(
                        fill.to_ascii_lowercase().as_str(),
                        "ffffff" | "auto" | "white" | "none" | "clear" | ""
                    ) {
                        hidden = false;
                    }
                }
                "rStyle" => {
                    let style = tag.get("val").and_then(|s| self.styles.get(s));
                    if let Some(style) = style {
                        look.code |= style.code;
                        hidden |= style.hidden;
                    }
                }
                "t" | "delText" => {
                    let text = xml.text()?;
                    if tag.name == "t" {
                        add(text, self);
                    }
                }
                "tab" if in_run => add("\t".into(), self),
                "br" | "cr" => {
                    if tag.get("type") != Some("page") {
                        add("\n".into(), self);
                    }
                }
                "noBreakHyphen" => add("-".into(), self),
                "footnoteReference" | "endnoteReference" => {
                    let element = match tag.name == "footnoteReference" {
                        true => "footnote",
                        false => "endnote",
                    };
                    let id = tag.get("id").unwrap_or_default().to_owned();
                    self.notes.push((element, id));
                    add(format!("[{}]", self.notes.len()), self);
                }
                "hyperlink" => {
                    let known = tag.get("r:id").and_then(|id| self.links.get(id));
                    link = known.and_then(|l| html::address(l));
                }
                "docPr" => {
                    let words = tag.get("descr").or(tag.get("title")).unwrap_or_default();
                    if !words.trim().is_empty() {
                        after.push(Block::Picture(words.trim().to_owned()));
                    }
                }
                // Words in a shape are paragraphs of their own.
                "txbxContent" => self.blocks(xml, "txbxContent", &mut after)?,
                "Fallback" | "del" | "moveFrom" | "instrText" | "pPrChange" | "rPrChange" => {
                    xml.skip()?;
                }
                _ => {}
            }
        }
        if !is_blank(&line) {
            out.push(self.shaped(&shape, line));
        }
        out.append(&mut after);
        Ok(())
    }

    /// Everything a style is, with what it is based on.
    fn style(&self, id: Option<&String>) -> Style {
        let (mut out, mut next) = (Style::default(), id);
        for _ in 0..20 {
            let Some(style) = next.and_then(|id| self.styles.get(id)) else {
                break;
            };
            out.level = out.level.or(style.level);
            out.list = out.list.or_else(|| style.list.clone());
            out.code |= style.code;
            out.quote |= style.quote;
            next = style.based_on.as_ref();
        }
        out
    }

    fn shaped(&mut self, shape: &Shape, line: Vec<Span>) -> Block {
        let style = self.style(shape.style.as_ref());
        if let Some(level @ 1..) = shape.level.or(style.level) {
            return Block::Heading {
                level: level.min(6),
                text: line,
            };
        }
        let own = shape.list.clone().unwrap_or_default();
        let list = own
            .0
            .or_else(|| style.list.as_ref().map(|(id, _)| id.clone()));
        if let Some(list) = list.filter(|id| id != "0") {
            let depth = own.1.or(style.list.map(|(_, d)| d)).unwrap_or(0);
            let known = self.counting.get(&(list.clone(), depth)).copied();
            let known = known.unwrap_or_default();
            return Block::Item {
                depth,
                number: self.count(&list, depth, known),
                done: known.done,
                text: line,
            };
        }
        if style.code {
            let text = line.iter().map(|s| s.text.as_str()).collect();
            return Block::Code {
                language: None,
                text,
            };
        }
        match style.quote {
            true => Block::Quote(line),
            false => Block::Paragraph(line),
        }
    }

    /// The next number in a list, or `None` if it has dots.
    fn count(&mut self, list: &str, depth: u8, known: Count) -> Option<u32> {
        let next = self.next.entry(list.to_owned()).or_default();
        let at = usize::from(depth).min(9);
        next[at + 1..].fill(None);
        if !known.numbers {
            return None;
        }
        let number = next[at].map_or(known.first, |n| n.saturating_add(1));
        next[at] = Some(number);
        Some(number)
    }
}

/// A cell holds one line of text, whatever is in it.
fn one_cell(blocks: Vec<Block>) -> Vec<Span> {
    let mut out = Vec::new();
    for block in blocks {
        if !out.is_empty() {
            push(&mut out, Span::new("\n"));
        }
        flat(block)
            .into_iter()
            .for_each(|span| push(&mut out, span));
    }
    out
}

/// 0 is the largest in the file.
fn level(tag: &Tag) -> Option<u8> {
    let level = tag.number("val")?;
    (0..9).contains(&level).then_some(level as u8 + 1)
}

fn styles(text: &str) -> Result<HashMap<String, Style>> {
    let (mut out, mut xml) = (HashMap::new(), Xml::new(text));
    let mut now: Option<(String, Style)> = None;
    while let Some(piece) = xml.next()? {
        let tag = match piece {
            Piece::Start(tag) => tag,
            Piece::End(name) if name == "style" => {
                out.extend(now.take());
                continue;
            }
            _ => continue,
        };
        if tag.name == "style" {
            let id = tag.get("styleId").unwrap_or_default().to_owned();
            now = Some((id, Style::default()));
        }
        let Some((_, style)) = &mut now else { continue };
        let value = tag.get("val").unwrap_or_default();
        match tag.name.as_str() {
            // Its name is in English in every language of Word.
            "name" => {
                let name = value.to_ascii_lowercase();
                let heading = name.strip_prefix("heading ").and_then(|n| n.parse().ok());
                style.level = heading.or((name == "title").then_some(1)).or(style.level);
                style.quote = name.contains("quote") || name == "block text";
                style.code = ["code", "html preformatted", "plain text"]
                    .iter()
                    .any(|c| name.contains(c));
            }
            "basedOn" => style.based_on = Some(value.to_owned()),
            "outlineLvl" => style.level = style.level.or(level(&tag)),
            "numId" => style.list.get_or_insert_default().0 = value.to_owned(),
            "ilvl" => {
                style.list.get_or_insert_default().1 =
                    tag.number("val").unwrap_or(0).clamp(0, 9) as u8
            }
            "vanish" => style.hidden = tag.is_on(),
            _ => {}
        }
    }
    // Only a depth, without a list, is nothing.
    for style in out.values_mut() {
        style.list = style.list.take().filter(|(id, _)| !id.is_empty());
    }
    Ok(out)
}

/// Lists point at a description, which may be shared.
fn counting(text: &str) -> Result<Counting> {
    let (mut described, mut out) = (Counting::new(), Counting::new());
    let (mut shared, mut list, mut depth) = (String::new(), None::<String>, 0);
    let mut xml = Xml::new(text);
    while let Some(piece) = xml.next()? {
        let Piece::Start(tag) = piece else { continue };
        // What we are describing: a list, or something shared.
        let known = match &list {
            Some(list) => out.entry((list.clone(), depth)),
            None => described.entry((shared.clone(), depth)),
        };
        match tag.name.as_str() {
            "abstractNum" => {
                shared = tag.get("abstractNumId").unwrap_or_default().to_owned();
                list = None;
            }
            "num" => list = tag.get("numId").map(str::to_owned),
            "abstractNumId" => {
                if let (Some(list), Some(shared)) = (&list, tag.get("val")) {
                    for depth in 0..10 {
                        if let Some(known) = described.get(&(shared.to_owned(), depth)) {
                            out.insert((list.clone(), depth), *known);
                        }
                    }
                }
            }
            "lvl" | "lvlOverride" => depth = tag.number("ilvl").unwrap_or(0).clamp(0, 9) as u8,
            "numFmt" => {
                known.or_default().numbers = !matches!(tag.get("val"), Some("bullet" | "none"));
            }
            "lvlText" => {
                let letter = tag.get("val").and_then(|t| t.chars().next());
                known.or_default().done = letter.and_then(super::tick);
            }
            "start" | "startOverride" => {
                let first = tag.number("val").unwrap_or(1).clamp(0, 1_000_000);
                known.or_default().first = first as u32;
            }
            _ => {}
        }
    }
    Ok(out)
}
