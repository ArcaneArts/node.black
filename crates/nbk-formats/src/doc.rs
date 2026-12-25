//! What every kind of document comes down to: headings, paragraphs, lists,
//! tables. Word, Excel, PowerPoint, OpenDocument, RTF, HTML and PDF are all
//! read into this, so a screen, the search and an AI need to know only one
//! thing.
//!
//! It is for reading. What a document looks like, and everything it holds that
//! has no place here, stays in the file.

use serde::{Deserialize, Serialize};
use std::fmt::Write;

/// A document, in the order it is read.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Document {
    /// Its title, if the file says one.
    pub title: Option<String>,
    /// Everything in it.
    pub blocks: Vec<Block>,
    /// Text that is there and hidden from people, such as white on white. It may
    /// be meant for an AI that reads along.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hidden: String,
    /// Something was left out, because there was too much or because it could
    /// not be read.
    pub cut: bool,
}

/// One piece of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Block {
    /// A heading.
    Heading {
        /// 1 is the largest, 6 the smallest.
        level: u8,
        /// What it says.
        text: Vec<Span>,
    },
    /// Ordinary text.
    Paragraph(Vec<Span>),
    /// One thing in a list.
    Item {
        /// How many lists it is inside of, from 0.
        depth: u8,
        /// Its number, if the list has numbers.
        number: Option<u32>,
        /// Whether it is ticked, if it can be.
        done: Option<bool>,
        /// What it says.
        text: Vec<Span>,
    },
    /// A table.
    Table(Table),
    /// Text where every space counts, such as code.
    Code {
        /// What it is written in, if known.
        language: Option<String>,
        /// The text.
        text: String,
    },
    /// Something somebody else said.
    Quote(Vec<Span>),
    /// A picture, by the words that describe it.
    Picture(String),
    /// Where a new page, slide or sheet starts, and what it is called.
    Part(String),
}

/// Rows of cells. Rows may have different lengths.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    /// Whether the first row says what the columns are.
    pub head: bool,
    /// The rows.
    pub rows: Vec<Vec<Vec<Span>>>,
}

/// Text that looks the same from start to end.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Span {
    /// The text. A line break stands for one inside the paragraph.
    pub text: String,
    /// Heavy.
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
    /// Slanted.
    #[serde(skip_serializing_if = "is_false")]
    pub italic: bool,
    /// Struck through.
    #[serde(skip_serializing_if = "is_false")]
    pub strike: bool,
    /// Code.
    #[serde(skip_serializing_if = "is_false")]
    pub code: bool,
    /// Where it leads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Span {
    /// Plain text.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }
    fn same_look(&self, other: &Self) -> bool {
        let look = |s: &Self| (s.bold, s.italic, s.strike, s.code);
        look(self) == look(other) && self.link == other.link
    }
}

/// Adds to a line of text. Word cuts text into pieces that look the same, and
/// this puts them back together.
pub(crate) fn push(line: &mut Vec<Span>, span: Span) {
    if span.text.is_empty() {
        return;
    }
    match line.last_mut() {
        Some(last) if last.same_look(&span) => last.text.push_str(&span.text),
        _ => line.push(span),
    }
}

/// Whether there is nothing to read in it.
pub(crate) fn is_blank(line: &[Span]) -> bool {
    line.iter().all(|s| s.text.trim().is_empty())
}

/// A block as one line, for a cell of a table.
pub(crate) fn flat(block: Block) -> Vec<Span> {
    match block {
        Block::Heading { text, .. }
        | Block::Paragraph(text)
        | Block::Item { text, .. }
        | Block::Quote(text) => text,
        Block::Code { text, .. } | Block::Picture(text) | Block::Part(text) => {
            vec![Span::new(text)]
        }
        Block::Table(table) => {
            let mut out = Vec::new();
            for cell in table.rows.into_iter().flatten().filter(|c| !is_blank(c)) {
                if !out.is_empty() {
                    push(&mut out, Span::new(" "));
                }
                cell.into_iter().for_each(|span| push(&mut out, span));
            }
            out
        }
    }
}

fn plain(line: &[Span]) -> String {
    line.iter().map(|s| s.text.as_str()).collect()
}

impl Document {
    /// Everything in it as plain text, for a search. A form feed starts a new page,
    /// slide or sheet, and the line after it is what that is called.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            match block {
                Block::Heading { text, .. }
                | Block::Paragraph(text)
                | Block::Item { text, .. }
                | Block::Quote(text) => out.push_str(&plain(text)),
                Block::Table(table) => {
                    for (i, row) in table.rows.iter().enumerate() {
                        let cells: Vec<_> = row.iter().map(|c| plain(c)).collect();
                        let line = cells.join("\t");
                        out.push_str(if i > 0 { "\n" } else { "" });
                        out.push_str(line.trim_end());
                    }
                }
                Block::Code { text, .. } => out.push_str(text.trim_end()),
                Block::Picture(text) => out.push_str(text),
                Block::Part(name) => {
                    out.push('\x0c');
                    out.push_str(name);
                }
            }
            out.push('\n');
        }
        out.truncate(out.trim_end().len());
        out
    }

    /// Everything in it as Markdown, for an AI or an editor.
    pub fn markdown(&self) -> String {
        let mut out = String::new();
        let mut before: Option<&Block> = None;
        for block in &self.blocks {
            let list = |b: &Block| matches!(b, Block::Item { .. });
            match before {
                None => {}
                // Things in one list stay together.
                Some(last) if list(last) && list(block) => out.push('\n'),
                Some(_) if matches!(block, Block::Part(_)) => out.push_str("\n\n---\n\n"),
                Some(_) => out.push_str("\n\n"),
            }
            one(block, &mut out);
            before = Some(block);
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out
    }
}

fn one(block: &Block, out: &mut String) {
    match block {
        Block::Heading { level, text } => {
            out.push_str(&"#".repeat((*level).clamp(1, 6).into()));
            out.push(' ');
            // A heading is one line.
            out.push_str(&line(text, false).replace("\\\n", " "));
        }
        Block::Paragraph(text) => out.push_str(&start(&line(text, false))),
        Block::Item {
            depth,
            number,
            done,
            text,
        } => {
            // Four spaces fit under a dot and under any number.
            let space = "    ".repeat((*depth).into());
            let dot = number.map_or("-".to_owned(), |n| format!("{n}."));
            let tick = match done {
                Some(true) => "[x] ",
                Some(false) => "[ ] ",
                None => "",
            };
            let text = line(text, false).replace('\n', &format!("\n{space}    "));
            let _ = write!(out, "{space}{dot} {tick}{text}");
        }
        Block::Table(table) => rows(table, out),
        Block::Code { language, text } => {
            // Longer than any row of ticks inside.
            let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat((longest + 1).max(3));
            let language = language.as_deref().unwrap_or_default();
            let _ = write!(out, "{fence}{language}\n{}\n{fence}", text.trim_end());
        }
        Block::Quote(text) => {
            let text = start(&line(text, false));
            let _ = write!(out, "> {}", text.replace('\n', "\n> "));
        }
        Block::Picture(text) => {
            let text = escape(text, false).replace('\n', " ");
            let _ = write!(out, "*[Picture: {}]*", text.trim());
        }
        Block::Part(name) => {
            let _ = write!(out, "*{}*", escape(name, false).trim());
        }
    }
}

fn rows(table: &Table, out: &mut String) {
    let wide = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    if wide == 0 {
        return;
    }
    let row = |cells: &[Vec<Span>], out: &mut String| {
        for at in 0..wide {
            let text = cells.get(at).map(|c| line(c, true)).unwrap_or_default();
            let _ = write!(out, "| {text} ");
        }
        out.push('|');
    };
    let mut rest = table.rows.as_slice();
    // Markdown needs a first row. Without one it stays empty.
    match table.head {
        true => {
            // A head is bold by itself.
            let mut first = table.rows[0].clone();
            first.iter_mut().flatten().for_each(|s| s.bold = false);
            row(&first, out);
            rest = &table.rows[1..];
        }
        false => row(&[], out),
    }
    out.push('\n');
    out.push_str(&"| --- ".repeat(wide));
    out.push('|');
    for cells in rest {
        out.push('\n');
        row(cells, out);
    }
}

/// A line of text with its looks. In a table there can be no line breaks.
fn line(spans: &[Span], in_table: bool) -> String {
    let mut out = String::new();
    for span in spans {
        // Spaces at the ends of bold text stop it from being bold.
        let inner = span.text.trim();
        let (before, after) = match inner.is_empty() {
            true => (span.text.as_str(), ""),
            false => {
                let from = span.text.len() - span.text.trim_start().len();
                (&span.text[..from], &span.text[from + inner.len()..])
            }
        };
        out.push_str(&space(before, in_table));
        if !inner.is_empty() {
            let mut text = match span.code {
                true => ticks(inner),
                false => space(&escape(inner, in_table), in_table),
            };
            for (on, mark) in [(span.strike, "~~"), (span.italic, "*"), (span.bold, "**")] {
                if on {
                    text = format!("{mark}{text}{mark}");
                }
            }
            if let Some(link) = &span.link {
                let link: String = link.chars().filter(|c| !c.is_whitespace()).collect();
                let link = link.replace('(', "%28").replace(')', "%29");
                text = format!("[{text}]({link})");
            }
            out.push_str(&text);
        }
        out.push_str(&space(after, in_table));
    }
    out.trim().to_owned()
}

fn space(text: &str, in_table: bool) -> String {
    text.replace('\n', if in_table { "<br>" } else { "\\\n" })
}

fn ticks(text: &str) -> String {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let gap = if longest > 0 { " " } else { "" };
    format!("{fence}{gap}{}{gap}{fence}", text.replace('\n', " "))
}

/// Only what would really mean something. Text full of backslashes is no good
/// to anybody.
pub(crate) fn escape(text: &str, in_table: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = ' ';
    let mut all = text.chars().peekable();
    while let Some(c) = all.next() {
        let next = all.peek().copied().unwrap_or(' ');
        let means = match c {
            '\\' => next.is_ascii_punctuation(),
            '`' => true,
            // As in `2 * 3`.
            '*' => !(last.is_whitespace() && next.is_whitespace()),
            // `snake_case` is fine as it is.
            '_' => !(last.is_alphanumeric() && next.is_alphanumeric()),
            // Brackets alone are harmless. Only these make a link of them.
            ']' => matches!(next, '(' | '[' | ':'),
            '<' => next.is_ascii_alphabetic() || matches!(next, '/' | '!' | '?'),
            '~' => next == '~' || last == '~',
            '|' => in_table,
            _ => false,
        };
        if means {
            out.push('\\');
        }
        out.push(c);
        last = c;
    }
    out
}

/// A paragraph that starts like a heading or a list is still a paragraph.
fn start(text: &str) -> String {
    let digits = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let numbered = digits.len() < text.len() && digits.starts_with(['.', ')']);
    match text.chars().next() {
        Some('#' | '>' | '+' | '-' | '=') => format!("\\{text}"),
        _ if numbered => {
            let at = text.len() - digits.len();
            format!("{}\\{}", &text[..at], digits)
        }
        _ => text.to_owned(),
    }
}
