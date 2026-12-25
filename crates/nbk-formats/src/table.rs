//! Tables: `.csv` and `.tsv`, and a page of any sheet for a screen. How the cells are kept apart is found
//! out, since the ending does not say: half of Europe writes `;` in a `.csv`.

use crate::doc::{Block, Document, Span, Table};
use crate::{Error, Result, Source, office, text};
use serde::{Deserialize, Serialize};

/// Some rows of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rows {
    /// What stands between two cells.
    pub separator: char,
    /// The encoding of the file, such as `UTF-8`.
    pub encoding: String,
    /// Whether the first row says what the columns are.
    pub head: bool,
    /// How many columns the widest row has.
    pub columns: usize,
    /// How many rows the file has, the first one included.
    pub total: usize,
    /// The rows that were asked for.
    pub rows: Vec<Vec<String>>,
}

/// Reads some rows: `most` of them, after leaving out the first `from`.
pub fn read(file: &[u8], from: usize, most: usize) -> Result<Rows> {
    let text = text::decode(file);
    let mut rest = text.text.as_str();
    // Excel lets a file say it itself.
    let said = rest.get(..4).filter(|s| s.eq_ignore_ascii_case("sep="));
    let mut said = said.and_then(|_| rest[4..].chars().next());
    if said.is_some() {
        rest = rest.split_once('\n').map_or("", |(_, rest)| rest);
    }
    let separator = said.take().unwrap_or_else(|| guess(rest));
    let mut out = Rows {
        separator,
        encoding: text.encoding,
        ..Rows::default()
    };
    let mut first: Vec<Vec<String>> = Vec::new();
    for row in all(rest, separator) {
        out.columns = out.columns.max(row.len());
        if first.len() < 20 {
            first.push(row.clone());
        }
        if (from..from.saturating_add(most)).contains(&out.total) {
            out.rows.push(row);
        }
        out.total += 1;
    }
    if out.total == 0 {
        return Err(Error::not_that("a table"));
    }
    out.head = has_head(&first);
    Ok(out)
}

/// A page of a table for a screen. Whether it was written as text or by Excel
/// makes no difference.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Grid {
    /// The names of all sheets. A text has none.
    pub sheets: Vec<String>,
    /// Whether the first row of the sheet says what the columns are.
    pub head: bool,
    /// How many columns the widest row has.
    pub columns: usize,
    /// How many rows there are, the first one included.
    pub total: usize,
    /// Rows or columns are missing, because there are too many.
    pub cut: bool,
    /// The rows that were asked for. A very long cell ends with `…`.
    pub rows: Vec<Vec<String>>,
}

/// More columns than this are left out of a [`Grid`].
const COLUMNS: usize = 1000;
/// The rows of a [`Grid`] take at most this many bytes as JSON.
const PAGE: usize = 900_000;

/// Reads some rows of one sheet, counted from 0.
pub fn grid(file: Source, sheet: usize, from: usize, most: usize) -> Result<Grid> {
    let file = file.bytes(u64::MAX)?;
    let mut out = if file.starts_with(b"PK") {
        let (sheets, cut) = office::sheets(std::io::Cursor::new(file))?;
        let table = sheets.get(sheet).map(|(_, table)| table);
        let table = table.ok_or_else(|| Error::missing("such sheet"))?;
        let words = |cell: &Vec<Span>| cell.iter().map(|s| s.text.as_str()).collect();
        let rows = table.rows.iter().skip(from).take(most);
        Grid {
            head: table.head,
            columns: table.rows.iter().map(Vec::len).max().unwrap_or(0),
            total: table.rows.len(),
            cut,
            rows: rows.map(|r| r.iter().map(words).collect()).collect(),
            sheets: sheets.into_iter().map(|(name, _)| name).collect(),
        }
    } else if sheet == 0 {
        let read = read(&file, from, most)?;
        Grid {
            sheets: Vec::new(),
            head: read.head,
            columns: read.columns,
            total: read.total,
            cut: false,
            rows: read.rows,
        }
    } else {
        return Err(Error::missing("such sheet"));
    };
    if out.columns > COLUMNS {
        out.cut = true;
        out.columns = COLUMNS;
        out.rows.iter_mut().for_each(|row| row.truncate(COLUMNS));
    }
    fit(&mut out.rows);
    Ok(out)
}

/// Shortens the longest cells until a page is small enough.
fn fit(rows: &mut [Vec<String>]) {
    let mut most = 4000;
    loop {
        for cell in rows.iter_mut().flatten() {
            if let Some((end, _)) = cell.char_indices().nth(most) {
                cell.truncate(end);
                cell.push('…');
            }
        }
        let size = serde_json::to_vec(rows).map_or(0, |json| json.len());
        if size <= PAGE || most == 1 {
            return;
        }
        most /= 2;
    }
}

/// The start of a table as a document.
pub fn document(file: &[u8], most: usize) -> Result<Document> {
    let read = read(file, 0, most)?;
    let cell = |text: String| match text.is_empty() {
        true => Vec::new(),
        false => vec![Span::new(text)],
    };
    let rows = read.rows.into_iter();
    Ok(Document {
        blocks: vec![Block::Table(Table {
            head: read.head,
            rows: rows.map(|r| r.into_iter().map(cell).collect()).collect(),
        })],
        cut: read.total > most,
        ..Document::default()
    })
}

/// Every row of a text that is known to be a table.
pub(crate) fn lines(text: &str, separator: char) -> impl Iterator<Item = Vec<String>> {
    all(text, separator)
}

/// Every row. A quote inside a quoted cell is written twice. A quote that never
/// ends goes to the end of its line only, or one mistake would swallow the rest.
fn all(text: &str, separator: char) -> impl Iterator<Item = Vec<String>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            if rest.is_empty() {
                return None;
            }
            let (row, after) = one(rest, separator);
            rest = after;
            // Empty lines are no rows.
            if row.len() > 1 || !row[0].is_empty() {
                return Some(row);
            }
        }
    })
}

fn one(text: &str, separator: char) -> (Vec<String>, &str) {
    let mut row = Vec::new();
    let mut rest = text;
    loop {
        let (cell, after) = cell(rest, separator);
        row.push(cell);
        let mut chars = after.chars();
        match chars.next() {
            Some(c) if c == separator => rest = chars.as_str(),
            Some('\r') => {
                let after = chars.as_str();
                return (row, after.strip_prefix('\n').unwrap_or(after));
            }
            Some(_) => return (row, chars.as_str()),
            None => return (row, ""),
        }
    }
}

fn cell(text: &str, separator: char) -> (String, &str) {
    let stop = |c: char| c == separator || c == '\n' || c == '\r';
    if let Some(inside) = text.strip_prefix('"') {
        let (mut out, mut rest) = (String::new(), inside);
        while let Some((before, after)) = rest.split_once('"') {
            out.push_str(before);
            if let Some(more) = after.strip_prefix('"') {
                out.push('"');
                rest = more;
                continue;
            }
            // Whatever follows the quote belongs to it, even if it should not.
            let end = after.find(stop).unwrap_or(after.len());
            out.push_str(&after[..end]);
            return (out, &after[end..]);
        }
    }
    let end = text.find(stop).unwrap_or(text.len());
    (text[..end].to_owned(), &text[end..])
}

/// The separator that gives the most rows of the same length.
fn guess(text: &str) -> char {
    let end = text
        .char_indices()
        .nth(64 * 1024)
        .map_or(text.len(), |(i, _)| i);
    let sample = &text[..end];
    let score = |separator: &char| {
        let rows: Vec<usize> = all(sample, *separator).take(50).map(|r| r.len()).collect();
        let wide = rows.first().copied().unwrap_or(0);
        let same = rows.iter().filter(|n| **n == wide).count();
        match wide {
            0 | 1 => 0,
            wide => same * 1000 / rows.len() * 10 + wide.min(9),
        }
    };
    let known = [',', ';', '\t', '|'];
    let mut best = (',', 0);
    for separator in known {
        let score = score(&separator);
        if score > best.1 {
            best = (separator, score);
        }
    }
    best.0
}

/// Names in the first row, and further down something that is no name.
fn has_head(rows: &[Vec<String>]) -> bool {
    let Some((first, rest)) = rows.split_first().filter(|(_, rest)| !rest.is_empty()) else {
        return false;
    };
    let number = |text: &String| {
        let bare = text
            .trim()
            .replace([',', '.', ' ', '%', '-', ':', '/', '€', '$'], "");
        !bare.is_empty() && bare.chars().all(|c| c.is_ascii_digit())
    };
    let named = first.iter().all(|c| !c.trim().is_empty() && !number(c));
    let mut names = first.clone();
    names.sort();
    names.dedup();
    let numbers = rest.iter().flatten().any(number);
    named && names.len() == first.len() && (numbers || rest.len() > 2)
}
