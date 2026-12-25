//! A web page as a [`Document`]: headings, paragraphs, lists and tables, and
//! only what a person would see.

use super::look::Look;
use super::tree::{Element, Step, TOP, Tree, What};
use super::{clean, css};
use crate::doc::{Block, Document, Span, Table, is_blank, push};
use crate::{Error, Limit, Result};

/// Reads a page, as it looks in a window this many pixels wide.
pub fn document(html: &str, width: u32) -> Result<Document> {
    let clean = clean(html, width)?;
    let tree = Tree::read(&clean.html).ok_or_else(|| Error::too_much(Limit::Time))?;
    let mut out = Reading {
        tree: &tree,
        open: vec![Open::default()],
        parts: vec![Vec::new()],
        line: Vec::new(),
        lists: Vec::new(),
        item: None,
        quotes: 0,
        rows: Vec::new(),
    };
    let mut step = tree.next(Step::Enter(TOP), false);
    while let Some(now) = step {
        match now {
            Step::Enter(at) => out.enter(at),
            Step::Leave(at) => out.leave(at),
        }
        step = tree.next(now, false);
    }
    out.end_line();
    Ok(Document {
        title: title(html),
        blocks: out.parts.into_iter().flatten().collect(),
        hidden: clean.hidden,
        cut: false,
    })
}

fn title(html: &str) -> Option<String> {
    let tree = Tree::read(html)?;
    let mut step = Some(Step::Enter(TOP));
    while let Some(now) = step {
        if let Step::Enter(at) = now
            && tree
                .element(at)
                .is_some_and(|e| e.name == "title" && !e.foreign)
        {
            let text = tree.text(at);
            let words: Vec<_> = text.split_whitespace().collect();
            return (!words.is_empty()).then(|| words.join(" "));
        }
        step = tree.next(now, false);
    }
    None
}

#[derive(Debug, Clone, Default)]
struct Open {
    look: Look,
    span: Span,
    /// The heading we are inside of.
    level: u8,
    pre: bool,
}

struct Reading<'a> {
    tree: &'a Tree,
    open: Vec<Open>,
    /// What was read, in layers: a table reads its cells one layer up.
    parts: Vec<Vec<Block>>,
    line: Vec<Span>,
    lists: Vec<Option<u32>>,
    /// The next line is the first of a thing in a list.
    item: Option<(u8, Option<u32>)>,
    quotes: usize,
    /// For each table around us, its rows, each with its cells.
    rows: Vec<Vec<Vec<Cell>>>,
}

struct Cell {
    head: bool,
    across: usize,
    blocks: Vec<Block>,
}

impl Reading<'_> {
    fn enter(&mut self, at: usize) {
        let mut open = self.open.last().cloned().unwrap_or_default();
        match self.tree.what(at) {
            What::Text(text) => self.text(text, &open),
            What::Element(element) => {
                let mut style = css::declarations(element.get("style").unwrap_or_default());
                open.look = open.look.inside(element, &mut style);
                if ends_line(&element.name) {
                    self.end_line();
                }
                self.element(element, &mut open);
            }
            What::Other => {}
        }
        self.open.push(open);
    }

    fn element(&mut self, element: &Element, open: &mut Open) {
        match element.name.as_str() {
            "b" | "strong" => open.span.bold = true,
            "i" | "em" | "cite" | "var" | "dfn" => open.span.italic = true,
            "s" | "strike" | "del" => open.span.strike = true,
            "code" | "kbd" | "samp" | "tt" => open.span.code = !open.pre,
            "pre" => open.pre = true,
            "a" => open.span.link = element.get("href").map(str::to_owned),
            "h1" => open.level = 1,
            "h2" => open.level = 2,
            "h3" => open.level = 3,
            "h4" => open.level = 4,
            "h5" => open.level = 5,
            "h6" => open.level = 6,
            "br" => push(&mut self.line, Span::new("\n")),
            "ul" => self.lists.push(None),
            "ol" => {
                let start = element.get("start").and_then(|s| s.parse().ok());
                self.lists.push(Some(start.unwrap_or(1)));
            }
            "li" => {
                let depth = self.lists.len().saturating_sub(1).min(9) as u8;
                let number = self.lists.last_mut().and_then(|list| {
                    let number = (*list)?;
                    *list = Some(number.saturating_add(1));
                    Some(number)
                });
                self.item = Some((depth, number));
            }
            "blockquote" => self.quotes += 1,
            "table" => self.rows.push(Vec::new()),
            "tr" => {
                if let Some(rows) = self.rows.last_mut() {
                    rows.push(Vec::new());
                }
            }
            "td" | "th" => self.parts.push(Vec::new()),
            "img" if open.look.shown() => {
                let alt = element.get("alt").unwrap_or_default().trim();
                if !alt.is_empty() {
                    self.end_line();
                    self.add(Block::Picture(alt.to_owned()));
                }
            }
            _ => {}
        }
        let name = element.name.as_str();
        if matches!(name, "td" | "th")
            && let Some(row) = self.rows.last_mut().and_then(|rows| rows.last_mut())
        {
            let across = element.get("colspan").and_then(|n| n.parse().ok());
            row.push(Cell {
                head: name == "th",
                across: across.unwrap_or(1).clamp(1, 100),
                blocks: Vec::new(),
            });
        }
    }

    fn leave(&mut self, at: usize) {
        let open = self.open.pop().unwrap_or_default();
        let Some(element) = self.tree.element(at) else {
            return;
        };
        let name = element.name.as_str();
        if open.level > 0 && name.len() == 2 && name.starts_with('h') && name != "hr" {
            let text = std::mem::take(&mut self.line);
            if !is_blank(&text) {
                self.add(Block::Heading {
                    level: open.level,
                    text: trimmed(text),
                });
            }
            return;
        }
        if name == "pre" {
            let line = std::mem::take(&mut self.line);
            let text: String = line.iter().map(|s| s.text.as_str()).collect();
            if !text.trim().is_empty() {
                self.add(Block::Code {
                    language: None,
                    text: text.trim_end().to_owned(),
                });
            }
            return;
        }
        if ends_line(name) {
            self.end_line();
        }
        match name {
            "ul" | "ol" => drop(self.lists.pop()),
            "li" => self.item = None,
            "blockquote" => self.quotes = self.quotes.saturating_sub(1),
            "td" | "th" => {
                let blocks = self.parts.pop().unwrap_or_default();
                let cell = self.rows.last_mut().and_then(|r| r.last_mut()?.last_mut());
                if let Some(cell) = cell {
                    cell.blocks = blocks;
                }
            }
            "table" => {
                let rows = self.rows.pop().unwrap_or_default();
                for block in table(rows) {
                    self.add(block);
                }
            }
            _ => {}
        }
    }

    fn text(&mut self, text: &str, open: &Open) {
        if !open.look.seen() {
            return;
        }
        let text = match open.pre || open.look.spaces {
            true => text.to_owned(),
            false => {
                let start = self.line.is_empty()
                    || self
                        .line
                        .last()
                        .is_some_and(|s| s.text.ends_with([' ', '\n']));
                let mut out = String::new();
                for c in text.chars() {
                    match c.is_whitespace() {
                        true if out.ends_with(' ') || out.is_empty() && start => {}
                        true => out.push(' '),
                        false => out.push(c),
                    }
                }
                out
            }
        };
        push(
            &mut self.line,
            Span {
                text,
                ..open.span.clone()
            },
        );
    }

    fn add(&mut self, block: Block) {
        if let Some(part) = self.parts.last_mut() {
            part.push(block);
        }
    }

    fn end_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        if is_blank(&line) {
            return;
        }
        let text = trimmed(line);
        let block = match self.item.take() {
            Some((depth, number)) => Block::Item {
                depth,
                number,
                done: None,
                text,
            },
            None if self.quotes > 0 => Block::Quote(text),
            None => Block::Paragraph(text),
        };
        self.add(block);
    }
}

/// Whether an element starts a line of its own.
fn ends_line(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "blockquote"
            | "caption"
            | "center"
            | "dd"
            | "div"
            | "dl"
            | "dt"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "li"
            | "ol"
            | "p"
            | "pre"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

fn trimmed(mut line: Vec<Span>) -> Vec<Span> {
    if let Some(first) = line.first_mut() {
        first.text = first.text.trim_start().to_owned();
    }
    if let Some(last) = line.last_mut() {
        last.text = last.text.trim_end().to_owned();
    }
    line.retain(|span| !span.text.is_empty());
    line
}

/// Half of all tables, and nearly all in a mail, only put things beside each
/// other. Such a table is read cell by cell. A real one has at least two rows
/// and two columns, and short words in its cells.
fn table(mut rows: Vec<Vec<Cell>>) -> Vec<Block> {
    rows.retain(|row| !row.is_empty());
    let head = rows.first().is_some_and(|r| r.iter().all(|c| c.head));
    let wide = |row: &Vec<Cell>| row.iter().map(|c| c.across).sum::<usize>();
    let same = rows.iter().filter(|r| wide(r) == wide(&rows[0])).count();
    let simple = |cell: &Cell| match cell.blocks.as_slice() {
        [] => true,
        [Block::Paragraph(text)] => text.iter().map(|s| s.text.len()).sum::<usize>() < 300,
        _ => false,
    };
    let count = rows.iter().map(Vec::len).sum::<usize>();
    let plain = rows.iter().flatten().filter(|c| simple(c)).count();
    let filled = rows
        .iter()
        .flatten()
        .filter(|c| !c.blocks.is_empty())
        .count();
    let real = rows.len() > 1
        && wide(&rows[0]) > 1
        && same * 10 >= rows.len() * 8
        && plain * 10 >= count * 9
        && filled * 3 >= count;
    let real = real || head && rows.len() > 1;
    if !real {
        return rows.into_iter().flatten().flat_map(|c| c.blocks).collect();
    }
    let cells = |row: Vec<Cell>| {
        let one = |cell: Cell| {
            let mut out = Vec::new();
            for block in cell.blocks {
                if !out.is_empty() {
                    push(&mut out, Span::new("\n"));
                }
                crate::doc::flat(block)
                    .into_iter()
                    .for_each(|s| push(&mut out, s));
            }
            std::iter::once(out).chain((1..cell.across).map(|_| Vec::new()))
        };
        row.into_iter().flat_map(one).collect()
    };
    vec![Block::Table(Table {
        head,
        rows: rows.into_iter().map(cells).collect(),
    })]
}
