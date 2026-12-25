//! Rich text, `.rtf`, as TextEdit, WordPad and Word write it. For reading: the
//! words, headings, lists, tables and links. Fonts, colors and pictures are left
//! out.
//!
//! The format is groups in braces and words that start with `\`. A word changes
//! how the text after it looks, until its group ends. Some groups hold no text
//! for people at all, such as the list of fonts.

use crate::doc::{Block, Document, Span, Table, is_blank, push};
use crate::{Error, Limit, Result, html, office};
use encoding_rs::Encoding;
use std::collections::HashMap;
use std::rc::Rc;

/// Groups in groups. Word goes some twenty deep.
const DEEP: usize = 500;

/// What the text in a group is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum For {
    #[default]
    People,
    /// Nobody, such as the bytes of a picture.
    Nobody,
    /// Facts about the document, of which we want the title.
    Facts,
    Title,
    Fonts,
    Colors,
    Styles,
    /// Where a link leads.
    Field,
    /// The dot or the number in front of something in a list.
    Dot,
}

/// Everything that is over when a group ends.
#[derive(Debug, Clone, Default)]
struct Group {
    is: For,
    bold: bool,
    italic: bool,
    strike: bool,
    hidden: bool,
    /// Half points. 0 if nothing was said.
    size: i32,
    color: usize,
    /// Something is behind the text, so white text can be seen.
    behind: bool,
    font: i32,
    link: Option<Rc<str>>,
    /// How many letters stand after `\u`, for programs that do not know it.
    instead: usize,
    /// It is a note, which goes in brackets.
    note: bool,
    line: Line,
}

/// What a whole paragraph is.
#[derive(Debug, Clone, Copy, Default)]
struct Line {
    level: Option<u8>,
    style: i32,
    /// How deep in lists, from 1.
    list: Option<u8>,
    /// How far in it starts, and how much further its first line does.
    left: i32,
    first: i32,
    cell: bool,
}

struct Reading {
    now: Group,
    above: Vec<Group>,
    /// Letters that wait for the rest of theirs.
    bytes: Vec<u8>,
    /// The first half of a letter that takes two.
    half: Option<u16>,
    /// How many letters to leave out, because we know the one they stand for.
    skip: usize,
    page: &'static Encoding,
    fonts: HashMap<i32, &'static Encoding>,
    white: Vec<bool>,
    /// The color that is being read.
    rgb: [i32; 3],
    styles: HashMap<i32, u8>,
    /// Text that is not for people: the name of a style, a title, a link.
    aside: String,
    dot: String,
    text: Vec<Span>,
    row: Vec<Vec<Span>>,
    table: Table,
    out: Document,
}

/// Reads a rich text file.
pub fn read(file: &[u8]) -> Result<Document> {
    if !file.starts_with(b"{\\rtf") {
        return Err(Error::not_that("rich text"));
    }
    let mut it = Reading {
        now: Group {
            instead: 1,
            ..Group::default()
        },
        above: Vec::new(),
        bytes: Vec::new(),
        half: None,
        skip: 0,
        page: encoding_rs::WINDOWS_1252,
        fonts: HashMap::new(),
        white: Vec::new(),
        rgb: [0; 3],
        styles: HashMap::new(),
        aside: String::new(),
        dot: String::new(),
        text: Vec::new(),
        row: Vec::new(),
        table: Table::default(),
        out: Document::default(),
    };
    it.all(file)?;
    it.letters();
    it.paragraph();
    it.end_table();
    it.out.hidden = it.out.hidden.trim().to_owned();
    // Every group should have ended.
    it.out.cut = !it.above.is_empty();
    even_out(&mut it.out.blocks);
    it.out.blocks = office::tidy(it.out.blocks);
    Ok(it.out)
}

impl Reading {
    fn all(&mut self, file: &[u8]) -> Result<()> {
        let mut at = 0;
        // `\*` says that the next word may be unknown, and its group is then
        // for nobody.
        let mut may_skip = false;
        while let Some(byte) = file.get(at) {
            at += 1;
            match byte {
                b'{' => {
                    self.letters();
                    self.skip = 0;
                    if self.above.len() >= DEEP {
                        return Err(Error::too_much(Limit::Nesting));
                    }
                    let mut inside = self.now.clone();
                    inside.note = false;
                    self.above.push(std::mem::replace(&mut self.now, inside));
                }
                b'}' => {
                    self.letters();
                    self.skip = 0;
                    self.end_group();
                    if self.above.is_empty() {
                        // Some mail programs write more after the end.
                        return Ok(());
                    }
                }
                b'\r' | b'\n' => {}
                b'\\' => match file.get(at) {
                    Some(b'\'') => {
                        let hex = file.get(at + 1..at + 3);
                        let hex = hex.and_then(|h| std::str::from_utf8(h).ok());
                        let byte = hex.and_then(|h| u8::from_str_radix(h, 16).ok());
                        at += if byte.is_some() { 3 } else { 1 };
                        if let Some(byte) = byte {
                            self.byte(byte);
                        }
                    }
                    Some(b'*') => {
                        at += 1;
                        may_skip = true;
                        continue;
                    }
                    Some(c) if c.is_ascii_alphabetic() => {
                        let (word, number, end) = word(file, at);
                        at = end;
                        if word == "bin" {
                            let size = usize::try_from(number.unwrap_or(0)).unwrap_or(0);
                            at = at.saturating_add(size);
                        } else {
                            self.word(word, number, may_skip);
                        }
                    }
                    Some(c) => {
                        at += 1;
                        match c {
                            b'~' => self.say("\u{a0}"),
                            b'_' => self.say("-"),
                            b'\r' | b'\n' => self.word("par", None, false),
                            b'-' | b'|' | b':' => {}
                            c => self.byte(*c),
                        }
                    }
                    None => {}
                },
                byte => self.byte(*byte),
            }
            may_skip = false;
        }
        Ok(())
    }

    fn byte(&mut self, byte: u8) {
        if self.skip > 0 {
            self.skip -= 1;
        } else if self.now.is != For::Nobody {
            self.bytes.push(byte);
        }
    }

    /// Makes text out of the bytes so far. A letter can take several.
    fn letters(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.bytes);
        let page = self.fonts.get(&self.now.font).copied();
        let text = page
            .unwrap_or(self.page)
            .decode_without_bom_handling(&bytes)
            .0;
        self.text(&text);
    }

    /// Text that is written as a word, after whatever came before it.
    fn say(&mut self, text: &str) {
        self.letters();
        if self.skip > 0 {
            self.skip -= 1;
        } else {
            self.text(text);
        }
    }

    fn text(&mut self, text: &str) {
        match self.now.is {
            For::People => {
                let look = &self.now;
                let white = self.white.get(look.color).copied().unwrap_or(false);
                let tiny = (1..=4).contains(&look.size);
                if look.hidden || tiny || (white && !look.behind) {
                    self.out.hidden.push_str(text);
                    return;
                }
                let span = Span {
                    text: text.to_owned(),
                    bold: look.bold,
                    italic: look.italic,
                    strike: look.strike,
                    code: false,
                    link: look.link.as_deref().map(str::to_owned),
                };
                push(&mut self.text, span);
            }
            For::Dot => self.dot.push_str(text),
            For::Title | For::Field => self.aside.push_str(text),
            For::Styles => {
                for part in text.split_inclusive(';') {
                    self.aside.push_str(part.trim_end_matches(';'));
                    if part.ends_with(';') {
                        self.end_style();
                    }
                }
            }
            For::Colors => {
                for _ in text.matches(';') {
                    self.white.push(self.rgb.iter().all(|c| *c >= 0xf0));
                    self.rgb = [0; 3];
                }
            }
            For::Nobody | For::Facts | For::Fonts => {}
        }
    }

    /// The name of a style is complete. Headings have the same in every
    /// language.
    fn end_style(&mut self) {
        let name = std::mem::take(&mut self.aside).trim().to_lowercase();
        let level = match name.as_str() {
            "title" => Some(1),
            name => name.strip_prefix("heading ").and_then(|n| n.parse().ok()),
        };
        if let Some(level) = level {
            self.styles.insert(self.now.line.style, level);
        }
    }

    fn end_group(&mut self) {
        let Some(above) = self.above.pop() else {
            return;
        };
        let was = std::mem::replace(&mut self.now, above);
        if was.is == For::Title && self.now.is != For::Title {
            let title = std::mem::take(&mut self.aside).trim().to_owned();
            self.out.title = Some(title).filter(|t| !t.is_empty());
        }
        if was.note {
            self.text(")");
        }
    }

    fn word(&mut self, word: &str, number: Option<i32>, may_skip: bool) {
        self.letters();
        if word == "u" {
            return number.into_iter().for_each(|number| self.letter(number));
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        // These begin something else, whatever the group was for.
        let is = match word {
            "fonttbl" => Some(For::Fonts),
            "colortbl" => Some(For::Colors),
            "stylesheet" => Some(For::Styles),
            "info" => Some(For::Facts),
            "title" if self.now.is == For::Facts => Some(For::Title),
            "listtext" | "pntext" => Some(For::Dot),
            "fldinst" => {
                self.aside.clear();
                Some(For::Field)
            }
            // The words in a box, in the middle of how the box looks.
            "shptxt" => Some(For::People),
            "pict" | "nonshppict" | "header" | "headerl" | "headerr" | "headerf" | "footer"
            | "footerl" | "footerr" | "footerf" | "filetbl" | "xe" | "tc" | "sp" => {
                Some(For::Nobody)
            }
            // What somebody took out while changes were recorded.
            "deleted" if number != Some(0) => Some(For::Nobody),
            _ if may_skip => Some(For::Nobody),
            _ => None,
        };
        if let Some(is) = is {
            self.now.is = is;
        } else if self.now.is != For::Nobody {
            self.change(word, number);
        }
    }

    /// A word that changes how things look, or stands for something.
    fn change(&mut self, word: &str, number: Option<i32>) {
        let on = number != Some(0);
        let value = number.unwrap_or(0);
        match word {
            "ansicpg" => self.page = page(value).unwrap_or(self.page),
            "mac" => self.page = encoding_rs::MACINTOSH,
            "f" => self.now.font = value,
            "fcharset" if self.now.is == For::Fonts => {
                if let Some(page) = charset(value) {
                    self.fonts.insert(self.now.font, page);
                }
            }
            "red" => self.rgb[0] = value,
            "green" => self.rgb[1] = value,
            "blue" => self.rgb[2] = value,
            "uc" => self.now.instead = usize::try_from(value).unwrap_or(0).min(100),
            "plain" => {
                let g = &mut self.now;
                (g.bold, g.italic, g.strike, g.hidden) = (false, false, false, false);
                (g.size, g.color, g.behind, g.font) = (0, 0, false, 0);
            }
            "b" => self.now.bold = on,
            "i" => self.now.italic = on,
            "strike" | "striked" => self.now.strike = on,
            "v" => self.now.hidden = on,
            "fs" => self.now.size = value,
            "cf" => self.now.color = usize::try_from(value).unwrap_or(0),
            "cb" | "highlight" | "chcbpat" | "cbpat" | "clcbpat" => self.now.behind = value != 0,
            "fldrslt" => self.now.link = leads_to(&self.aside).or(self.now.link.take()),
            "footnote" => {
                let last = self.text.last().and_then(|span| span.text.chars().last());
                let apart = last.is_none_or(char::is_whitespace);
                self.text(if apart { "(" } else { " (" });
                self.now.note = true;
            }
            "pard" => self.now.line = Line::default(),
            "s" => self.now.line.style = value,
            "outlinelevel" => self.now.line.level = u8::try_from(value).ok().filter(|n| *n < 9),
            "ls" if value == 0 => self.now.line.list = None,
            "ls" => self.now.line.list = self.now.line.list.or(Some(1)),
            "ilvl" => self.now.line.list = Some(value.clamp(0, 8) as u8 + 1),
            "li" => self.now.line.left = value,
            "fi" => self.now.line.first = value,
            "intbl" | "trowd" => self.now.line.cell = true,
            "par" | "sect" | "page" => self.paragraph(),
            "cell" | "nestcell" => {
                self.dot.clear();
                self.row.push(std::mem::take(&mut self.text));
            }
            "row" | "nestrow" => self.end_row(),
            "line" => self.text("\n"),
            "tab" => self.text("\t"),
            "emdash" => self.text("\u{2014}"),
            "endash" => self.text("\u{2013}"),
            "bullet" => self.text("\u{2022}"),
            "lquote" => self.text("\u{2018}"),
            "rquote" => self.text("\u{2019}"),
            "ldblquote" => self.text("\u{201c}"),
            "rdblquote" => self.text("\u{201d}"),
            "emspace" | "enspace" | "qmspace" => self.text(" "),
            _ => {}
        }
    }

    /// A letter by its number, as 16 bits with a sign.
    fn letter(&mut self, number: i32) {
        self.skip = self.now.instead;
        let unit = (number & 0xffff) as u16;
        let units = match self.half.take() {
            Some(half) => vec![half, unit],
            None if (0xd800..0xdc00).contains(&unit) => {
                self.half = Some(unit);
                return;
            }
            None => vec![unit],
        };
        let known = char::decode_utf16(units).map(|c| match c {
            // Symbols of old fonts, which nobody else has. Most are dots.
            Ok('\u{f000}'..='\u{f0ff}') => '\u{2022}',
            Ok(c) if c.is_control() => ' ',
            Ok(c) => c,
            Err(_) => char::REPLACEMENT_CHARACTER,
        });
        let text: String = known.collect();
        self.text(&text);
    }

    fn paragraph(&mut self) {
        let line = self.now.line;
        let mut dot = std::mem::take(&mut self.dot);
        if line.cell {
            // One of several in a cell.
            if !is_blank(&self.text) {
                push(&mut self.text, Span::new("\n"));
            }
            return;
        }
        let mut text = std::mem::take(&mut self.text);
        if is_blank(&text) {
            return;
        }
        self.end_table();
        // Many programs write the dot as text, and hang it out to the left.
        if line.first < 0
            && dot.trim().is_empty()
            && let Some(first) = text.first_mut()
            && let Some((before, after)) = first.text.split_once('\t')
            && is_dot(before.trim())
        {
            dot = before.to_owned();
            first.text = after.to_owned();
            text.retain(|span| !span.text.is_empty());
        }
        let style = self.styles.get(&line.style).copied();
        let block = if let Some(level) = line.level.map(|n| n + 1).or(style) {
            Block::Heading {
                level: level.clamp(1, 6),
                text,
            }
        } else if !dot.trim().is_empty() || line.list.is_some() {
            let by_space = u8::try_from(line.left / 360).unwrap_or(0).min(8);
            Block::Item {
                depth: line.list.unwrap_or(by_space),
                number: dot.trim().trim_matches(['.', ')', '(']).parse().ok(),
                done: None,
                text,
            }
        } else {
            Block::Paragraph(text)
        };
        self.out.blocks.push(block);
    }

    fn end_row(&mut self) {
        let row = std::mem::take(&mut self.row);
        if row.iter().any(|cell| !is_blank(cell)) {
            self.table.rows.push(row);
        }
    }

    fn end_table(&mut self) {
        // A row without an end is still something to read.
        self.end_row();
        let mut table = std::mem::take(&mut self.table);
        if table.rows.is_empty() {
            return;
        }
        for cell in table.rows.iter_mut().flatten() {
            if let Some(last) = cell.last_mut() {
                last.text.truncate(last.text.trim_end().len());
            }
            cell.retain(|span| !span.text.is_empty());
        }
        // One cell is a frame around something.
        if table.rows.iter().all(|row| row.len() == 1) {
            let lines = table.rows.into_iter().flatten().filter(|c| !is_blank(c));
            self.out.blocks.extend(lines.map(Block::Paragraph));
            return;
        }
        table.head = table.rows.len() > 1;
        self.out.blocks.push(Block::Table(table));
    }
}

/// Every program pushes its lists in from another place. Each list starts at 0.
fn even_out(blocks: &mut [Block]) {
    let depth = |block: &Block| match block {
        Block::Item { depth, .. } => Some(*depth),
        _ => None,
    };
    let together = |a: &Block, b: &Block| depth(a).is_some() && depth(b).is_some();
    for list in blocks.chunk_by_mut(together) {
        let least = list.iter().filter_map(depth).min().unwrap_or(0);
        for one in list {
            if let Block::Item { depth, .. } = one {
                *depth -= least;
            }
        }
    }
}

/// A word at a place, its number, and where the text goes on. One space after it
/// belongs to it.
fn word(file: &[u8], from: usize) -> (&str, Option<i32>, usize) {
    let run = |from: usize, is: fn(&u8) -> bool| {
        let rest = file.get(from..).unwrap_or_default();
        from + rest.iter().take(40).take_while(|b| is(b)).count()
    };
    let name = run(from, u8::is_ascii_alphabetic);
    let sign = name + usize::from(file.get(name) == Some(&b'-'));
    let end = run(sign, u8::is_ascii_digit);
    let text = |from: usize, to: usize| std::str::from_utf8(&file[from..to]).unwrap_or_default();
    let number = (end > sign).then(|| {
        let size = text(sign, end).parse::<i32>().unwrap_or(i32::MAX);
        if sign > name { -size } else { size }
    });
    let end = if number.is_some() { end } else { name };
    let space = usize::from(file.get(end) == Some(&b' '));
    (text(from, name), number, end + space)
}

/// `HYPERLINK "https://bakery.example"`
fn leads_to(field: &str) -> Option<Rc<str>> {
    let rest = field.trim_start().strip_prefix("HYPERLINK")?;
    let quoted = rest.split('"').nth(1);
    let to = quoted.or_else(|| rest.split_whitespace().next())?;
    html::address(to).map(Rc::from)
}

fn is_dot(text: &str) -> bool {
    let number = text.trim_matches(['.', ')', '(']);
    // `2026` alone is a year, and `3.` is a number in a list.
    let counts = (1..5).contains(&number.len()) && number.len() < text.len();
    let dots = [
        "\u{2022}", "\u{b7}", "\u{2013}", "\u{2014}", "-", "*", "o", "\u{25e6}", "\u{25aa}",
    ];
    dots.contains(&text) || (counts && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The letters of a language, by the number Windows has for them.
fn page(number: i32) -> Option<&'static Encoding> {
    let label = match number {
        932 => "shift_jis".to_owned(),
        936 => "gbk".to_owned(),
        949 => "euc-kr".to_owned(),
        950 => "big5".to_owned(),
        10000 => "macintosh".to_owned(),
        65001 => "utf-8".to_owned(),
        n => format!("windows-{n}"),
    };
    Encoding::for_label(label.as_bytes())
}

/// The same, by the number a font has for them.
fn charset(number: i32) -> Option<&'static Encoding> {
    page(match number {
        0 => 1252,
        77 => 10000,
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        _ => return None,
    })
}
