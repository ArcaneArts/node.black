//! From pieces of text at places on a page to lines, paragraphs, headings,
//! lists and tables. A PDF knows none of these. What follows is a good guess:
//! the order in which a program wrote the pieces is nearly always the order in
//! which people read them, so it is kept, and only what stands where is used to
//! put pieces together.

use super::page::Piece;
use crate::doc::{Block, Span, Table, push};

/// Text on one line, taken apart where there is a wide gap.
#[derive(Debug, Clone, Default)]
pub(super) struct Line {
    pub cells: Vec<Cell>,
    /// How high it stands.
    pub at: f64,
    pub size: f64,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Cell {
    pub from: f64,
    pub to: f64,
    pub text: Vec<Span>,
}

impl Line {
    pub fn text(&self) -> String {
        let cells = self
            .cells
            .iter()
            .map(|c| c.text.iter().map(|s| s.text.as_str()).collect::<String>());
        cells.collect::<Vec<_>>().join(" ")
    }
    fn from(&self) -> f64 {
        self.cells.first().map_or(0.0, |c| c.from)
    }
    fn to(&self) -> f64 {
        self.cells.last().map_or(0.0, |c| c.to)
    }
    fn all(&self, is: impl Fn(&Span) -> bool) -> bool {
        let mut all = self.cells.iter().flat_map(|c| &c.text);
        all.all(|s| s.text.trim().is_empty() || is(s))
    }
    fn spans(self) -> Vec<Span> {
        let mut out = Vec::new();
        for cell in self.cells {
            if !out.is_empty() {
                push(&mut out, Span::new(" "));
            }
            cell.text.into_iter().for_each(|s| push(&mut out, s));
        }
        out
    }
}

/// Puts the pieces of a page into lines.
pub(super) fn lines(pieces: &[Piece]) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for piece in pieces {
        let mut text = clean(&piece.text);
        // Lines from a terminal are filled up with spaces.
        text.truncate(text.trim_end_matches("  ").len());
        if text.is_empty() {
            continue;
        }
        let size = piece.size.max(0.1);
        let span = |text: String| Span {
            text,
            bold: piece.bold,
            italic: piece.italic,
            code: piece.even,
            ..Span::default()
        };
        let same = out.last_mut().filter(|line| {
            let near = (line.at - piece.line).abs() < 0.45 * line.size.max(size);
            near && piece.from > line.to() - 0.6 * size
        });
        let Some(line) = same else {
            out.push(Line {
                cells: vec![Cell {
                    from: piece.from,
                    to: piece.to,
                    text: vec![span(text)],
                }],
                at: piece.line,
                size,
            });
            continue;
        };
        let gap = piece.from - line.to();
        // Small letters beside a line, such as the number of a note, do not
        // change how large the line is.
        line.size = line.size.max(size);
        match line.cells.last_mut() {
            Some(cell) if gap < 1.6 * size => {
                let ends = cell.text.last().is_some_and(|s| s.text.ends_with(' '));
                if gap > 0.16 * size && !ends && !text.starts_with(' ') {
                    push(&mut cell.text, span(" ".into()));
                }
                push(&mut cell.text, span(text));
                cell.to = piece.to.max(cell.to);
            }
            _ => line.cells.push(Cell {
                from: piece.from,
                to: piece.to,
                text: vec![span(text)],
            }),
        }
    }
    out.retain(|line| !line.text().trim().is_empty());
    out
}

/// What stands for two letters in old fonts, and spaces of every width.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{ad}' => out.push('-'),
            c if c.is_whitespace() => out.push(' '),
            c if c.is_control() || c == '\u{fffd}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The size most of the text has, and the larger sizes that headings have, the
/// largest first.
pub(super) struct Sizes {
    body: f64,
    larger: Vec<f64>,
}

impl Sizes {
    pub fn of<'a>(lines: impl Iterator<Item = &'a Line>) -> Self {
        let mut count: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::new();
        for line in lines {
            *count.entry(half(line.size)).or_default() += line.text().len();
        }
        let body = count
            .iter()
            .max_by_key(|(_, n)| **n)
            .map_or(0, |(size, _)| *size);
        let larger = count
            .keys()
            .rev()
            .filter(|s| **s as f64 > body as f64 * 1.12);
        Self {
            body: body as f64 / 2.0,
            larger: larger.map(|s| *s as f64 / 2.0).take(4).collect(),
        }
    }

    fn level(&self, line: &Line) -> Option<u8> {
        if line.size <= self.body * 1.12 || line.text().chars().count() > 200 {
            return None;
        }
        let near = self.larger.iter().position(|s| line.size >= s - 0.3);
        Some(near.unwrap_or(self.larger.len()).min(5) as u8 + 1)
    }
}

/// In half points, so that sizes that look the same are the same.
fn half(size: f64) -> i64 {
    (size * 2.0).round().clamp(0.0, 1e6) as i64
}

/// Puts lines together to blocks.
pub(super) fn blocks(lines: Vec<Line>, sizes: &Sizes) -> Vec<Block> {
    let mut out = Vec::new();
    // The gap from one line to the next, where nothing special happens.
    let mut gaps: Vec<f64> = lines
        .windows(2)
        .map(|w| (w[0].at - w[1].at) / w[0].size.max(0.1))
        .collect();
    gaps.retain(|g| (0.9..2.6).contains(g));
    gaps.sort_by(f64::total_cmp);
    let usual = gaps.get(gaps.len() / 3).copied().unwrap_or(1.2);
    let right = lines.iter().map(Line::to).fold(0.0, f64::max);
    let left = lines.iter().map(Line::from).fold(f64::MAX, f64::min);
    let mut lines = Ahead { lines, at: 0 };
    while let Some(line) = lines.next() {
        // Text of a typewriter keeps its lines, and how far in they start.
        if line.all(|s| s.code) {
            let mut text = String::new();
            let mut last = line.at;
            let mut next = Some(line);
            while let Some(line) = next {
                let empty = ((last - line.at) / line.size / 1.7).max(0.0) as usize;
                text.push_str(&"\n".repeat(empty.min(3)));
                let mut wide = 0;
                for cell in &line.cells {
                    let at = (cell.from - left) / (line.size * 0.6);
                    // No page is wider than this.
                    let at = at.round().clamp(0.0, 500.0) as usize;
                    text.push_str(&" ".repeat(at.saturating_sub(wide).min(200)));
                    let words: String = cell.text.iter().map(|s| s.text.as_str()).collect();
                    wide = at.max(wide) + words.chars().count();
                    text.push_str(&words);
                }
                text.push('\n');
                last = line.at;
                next = lines.next_if(|next| next.all(|s| s.code) && next.at < last);
            }
            let text = text.trim_end().trim_start_matches('\n').to_owned();
            out.push(Block::Code {
                language: None,
                text,
            });
            continue;
        }
        if let Some((table, count)) = table(&lines.lines[lines.at - 1..]) {
            out.push(Block::Table(table));
            lines.at += count - 1;
            continue;
        }
        if line.cells.len() > 1 {
            out.push(Block::Paragraph(trimmed(line.spans())));
            continue;
        }
        // A short line, all of it bold, with something else below.
        let bold = |line: &Line| line.cells.len() == 1 && line.all(|s| s.bold);
        let alone = bold(&line)
            && line.text().chars().count() < 80
            && !is_marked(&line.text())
            && lines
                .peek()
                .is_some_and(|next| !bold(next) && next.cells.len() == 1);
        let below = (sizes.larger.len() as u8 + 1).min(6);
        if let Some(level) = sizes.level(&line).or(alone.then_some(below)) {
            let mut text = line.clone().spans();
            let mut last = line;
            // A long heading goes on in the next line.
            while let Some(next) = lines.next_if(|next| {
                let gap = (last.at - next.at) / last.size;
                !alone
                    && next.cells.len() == 1
                    && half(next.size) == half(last.size)
                    && (0.5..1.7).contains(&gap)
            }) {
                join(&mut text, next.clone().spans());
                last = next;
            }
            // A heading is bold by itself.
            text.iter_mut()
                .for_each(|s| (s.bold, s.code) = (false, false));
            let mut plain = Vec::new();
            text.into_iter().for_each(|s| push(&mut plain, s));
            out.push(Block::Heading {
                level,
                text: trimmed(plain),
            });
            continue;
        }
        let (from, mut last) = (line.from(), line.clone());
        let (number, dot, mut text) = marked(line.spans());
        while let Some(next) = lines.next_if(|next| {
            let gap = (last.at - next.at) / last.size;
            // The last line of a paragraph is short, and the next one starts at
            // the left again or further in.
            let ended = last.to() < right - 6.0 * last.size && ends_sentence(&last.text());
            let further_in = next.from() > from + 1.0 * last.size && !dot;
            next.cells.len() == 1
                && sizes.level(next).is_none()
                && (0.5..usual * 1.25 + 0.15).contains(&gap)
                && !ended
                && !further_in
                && !is_marked(&next.text())
        }) {
            join(&mut text, next.clone().spans());
            last = next;
        }
        let text = trimmed(text);
        out.push(match dot {
            true => Block::Item {
                depth: 0,
                number,
                done: None,
                text,
            },
            false => Block::Paragraph(text),
        });
    }
    out
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end()
        .ends_with(['.', ':', '!', '?', ';', '”', '"', ')'])
}

/// Adds the next line. A word that was cut in two is made whole, and one that
/// has a hyphen of its own, such as `2026-12-25`, keeps it.
fn join(text: &mut Vec<Span>, more: Vec<Span>) {
    let first = more
        .first()
        .and_then(|s| s.text.trim_start().chars().next());
    let hyphen = text.last_mut().filter(|last| {
        let mut end = last.text.trim_end().chars().rev();
        end.next() == Some('-') && end.next().is_some_and(char::is_alphanumeric)
    });
    match hyphen {
        Some(last) => {
            let small = first.is_some_and(char::is_lowercase);
            let end = last.text.trim_end().len();
            last.text.truncate(end - usize::from(small));
        }
        None => push(text, Span::new(" ")),
    }
    more.into_iter().for_each(|s| push(text, s));
}

const DOTS: &[char] = &[
    '•', '◦', '▪', '‣', '●', '○', '■', '–', '·', '\u{f0b7}', '\u{f0a7}',
];

fn is_marked(text: &str) -> bool {
    marked(vec![Span::new(text)]).1
}

/// Takes the dot or the number off the start of a line.
fn marked(mut line: Vec<Span>) -> (Option<u32>, bool, Vec<Span>) {
    let Some(first) = line.first_mut() else {
        return (None, false, line);
    };
    let text = first.text.trim_start();
    if let Some(rest) = text.strip_prefix(DOTS)
        && (rest.is_empty() || rest.starts_with(' '))
    {
        first.text = rest.trim_start().to_owned();
        return (None, true, line);
    }
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &text[digits..];
    let number = text[..digits].parse().ok().filter(|_| digits < 4);
    let after = rest.strip_prefix(['.', ')']);
    if let (Some(number), Some(rest)) =
        (number, after.filter(|r| r.is_empty() || r.starts_with(' ')))
    {
        first.text = rest.trim_start().to_owned();
        return (Some(number), true, line);
    }
    (None, false, line)
}

fn trimmed(mut line: Vec<Span>) -> Vec<Span> {
    line.retain(|s| !s.text.is_empty());
    if let Some(first) = line.first_mut() {
        first.text = first.text.trim_start().to_owned();
    }
    if let Some(last) = line.last_mut() {
        last.text = last.text.trim_end().to_owned();
    }
    line.retain(|s| !s.text.is_empty());
    line
}

/// Lines that can be looked at before they are taken.
struct Ahead {
    lines: Vec<Line>,
    at: usize,
}

impl Ahead {
    fn next(&mut self) -> Option<Line> {
        self.next_if(|_| true)
    }
    fn peek(&self) -> Option<&Line> {
        self.lines.get(self.at)
    }
    fn next_if(&mut self, fits: impl Fn(&Line) -> bool) -> Option<Line> {
        let next = self.lines.get(self.at).filter(|line| fits(line))?.clone();
        self.at += 1;
        Some(next)
    }
}

/// A cell of a table, which may have several lines.
#[derive(Debug, Clone)]
struct Box {
    from: f64,
    to: f64,
    top: f64,
    bottom: f64,
    text: Vec<Span>,
}

/// More lines than this in the first cell are a paragraph.
const TALL: usize = 8;

/// One row, and how many lines it took. Cells are written one after the other,
/// each to the right of the one before, and each may go on below itself.
fn row(lines: &[Line]) -> Option<(Vec<Box>, usize)> {
    let boxes = |line: &Line| {
        let one = |cell: &Cell| Box {
            from: cell.from,
            to: cell.to,
            top: line.at,
            bottom: line.at,
            text: trimmed(cell.text.clone()),
        };
        line.cells.iter().map(one).collect::<Vec<_>>()
    };
    let size = lines.first()?.size;
    let mut out = boxes(lines.first()?);
    let mut count = 1;
    for line in &lines[1..] {
        let many = out.len();
        let last = out.last_mut()?;
        let below = (last.bottom - line.at) / size;
        let beside = line.from() > last.to + 0.3 * size;
        let under =
            line.from() < last.to && line.to() > last.from && line.from() > last.from - size;
        if under
            && line.cells.len() == 1
            && (0.5..1.7).contains(&below)
            && (many > 1 || count < TALL)
        {
            join(&mut last.text, line.clone().spans());
            (last.bottom, last.to) = (line.at, last.to.max(line.to()));
        } else {
            let (top, bottom) = out.iter().fold((f64::MIN, f64::MAX), |(t, b), x| {
                (t.max(x.top), b.min(x.bottom))
            });
            let near = line.at < top + 2.5 * size && line.at > bottom - 2.5 * size;
            if !(beside && near) {
                break;
            }
            out.extend(boxes(line));
        }
        count += 1;
    }
    (out.len() > 1).then_some((out, count))
}

/// The table that starts here, and how many lines it has.
fn table(lines: &[Line]) -> Option<(Table, usize)> {
    let mut rows: Vec<Vec<Box>> = Vec::new();
    let mut count = 0;
    while let Some((next, more)) = lines.get(count..).and_then(row) {
        if let Some(last) = rows.last() {
            let bottom = last.iter().map(|b| b.bottom).fold(f64::MAX, f64::min);
            let top = next.iter().map(|b| b.top).fold(f64::MIN, f64::max);
            let size = lines[count].size.max(0.1);
            let under = |one: &&Box| {
                rows.iter()
                    .flatten()
                    .any(|b| one.from < b.to && b.from < one.to)
            };
            // A head often stands in the middle of its column, over nothing.
            let same = next.len() == last.len();
            let fits = if same {
                next.len()
            } else {
                next.iter().filter(under).count()
            };
            if !(0.2..5.0).contains(&((bottom - top) / size)) || fits * 3 < next.len() * 2 {
                break;
            }
        }
        rows.push(next);
        count += more;
    }
    let wide = rows.iter().map(Vec::len).max()?;
    if rows.len() < 2 || rows.len() == 2 && wide == 2 {
        return None;
    }
    // Columns are the places along the line that cells share.
    let mut places: Vec<(f64, f64)> = rows.iter().flatten().map(|b| (b.from, b.to)).collect();
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut columns: Vec<(f64, f64)> = Vec::new();
    for (from, to) in places {
        match columns.last_mut() {
            Some(last) if from < last.1 => last.1 = last.1.max(to),
            _ => columns.push((from, to)),
        }
    }
    // Where every row has as many cells, their order says it all.
    let even = rows.iter().all(|row| row.len() == wide);
    let mut out = Table {
        head: true,
        rows: Vec::new(),
    };
    for row in rows {
        let mut line = vec![Vec::new(); if even { wide } else { columns.len() }];
        for (n, one) in row.into_iter().enumerate() {
            let place = columns
                .iter()
                .rposition(|(from, _)| *from <= one.from + 0.01);
            let at = if even { n } else { place.unwrap_or(0) };
            if !line[at].is_empty() {
                push(&mut line[at], Span::new(" "));
            }
            one.text.into_iter().for_each(|s| push(&mut line[at], s));
        }
        out.rows.push(line);
    }
    head_over_its_column(&mut out);
    Some((out, count))
}

/// A head that stands beside its column got a column of its own.
fn head_over_its_column(table: &mut Table) {
    let mut at = 1;
    while table.rows.first().is_some_and(|row| at < row.len()) {
        let alone = |c: usize| {
            !table.rows[0][c].is_empty() && table.rows[1..].iter().all(|r| r[c].is_empty())
        };
        let free = |c: usize| table.rows[0][c].is_empty();
        if alone(at) && free(at - 1) || free(at) && alone(at - 1) {
            for row in &mut table.rows {
                let more = row.remove(at);
                row[at - 1].extend(more);
            }
        } else {
            at += 1;
        }
    }
}
