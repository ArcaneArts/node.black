//! Excel files, `.xlsx`: the values as people see them, without the formulas.

use super::xml::{Piece, Tag, Xml};
use super::{Package, Places, title};
use crate::Result;
use crate::doc::{Block, Document, Span, Table};
use crate::source::ReadSeek;

/// More than this many rows of a sheet are left out, and the document says so.
const ROWS: usize = 20_000;
const COLUMNS: usize = 200;
/// Over all sheets.
const CELLS: usize = 500_000;

/// What a number stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Shown {
    #[default]
    Number,
    Percent,
    Day,
    Time,
    DayAndTime,
}

struct Book {
    texts: Vec<String>,
    shown: Vec<Shown>,
    /// Some files count days from 1904.
    from_1904: bool,
    cells: usize,
    places: Places,
}

pub(super) fn read<R: ReadSeek>(
    package: &mut Package<R>,
    main: &str,
    text: &str,
    places: Places,
) -> Result<Document> {
    let links = package.linked(main, "")?;
    let folder = main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let beside = |name: &str| format!("{folder}/{name}");
    let mut book = Book {
        texts: texts(
            &package
                .part(&beside("sharedStrings.xml"))?
                .unwrap_or_default(),
        )?,
        shown: looks(&package.part(&beside("styles.xml"))?.unwrap_or_default())?,
        from_1904: false,
        cells: 0,
        places,
    };
    let mut sheets = Vec::new();
    let mut xml = Xml::new(text);
    while let Some(piece) = xml.next()? {
        let Piece::Start(tag) = piece else { continue };
        match tag.name.as_str() {
            "workbookPr" => book.from_1904 = matches!(tag.get("date1904"), Some("1" | "true")),
            "sheet" => sheets.push(tag),
            _ => {}
        }
    }
    let mut out = Document {
        title: title(package),
        ..Document::default()
    };
    for sheet in sheets {
        let id = sheet.get("r:id").or(sheet.get("id")).unwrap_or_default();
        let Some((_, part)) = links.iter().find(|(known, _)| known == id) else {
            continue;
        };
        let Some(text) = package.part(part)? else {
            continue;
        };
        let name = sheet.get("name").unwrap_or_default();
        let hidden = matches!(sheet.get("state"), Some("hidden" | "veryHidden"));
        out.blocks.push(Block::Part(match hidden {
            true => format!("{name} (hidden)"),
            false => name.to_owned(),
        }));
        let table = book.sheet(&text, &mut out.cut)?;
        if !table.rows.is_empty() {
            out.blocks.push(Block::Table(table));
        }
    }
    Ok(out)
}

impl Book {
    fn sheet(&mut self, text: &str, cut: &mut bool) -> Result<Table> {
        let mut table = Table::default();
        let (mut xml, mut row) = (Xml::new(text), 0);
        while let Some(piece) = xml.next()? {
            let Piece::Start(tag) = piece else { continue };
            match tag.name.as_str() {
                "row" => {
                    // Empty rows are not in the file. A few keep the shape, and
                    // a million of them do not.
                    let at = tag.number("r").unwrap_or(row + 1).max(row + 1);
                    let keep = self.places == Places::Kept;
                    let gap = (at - row - 1).min(if keep { ROWS as i64 } else { 3 });
                    row = at;
                    // One that is too far down is left out, and never moves up.
                    let far = keep && at > ROWS as i64;
                    if far || table.rows.len() >= ROWS || self.cells >= CELLS {
                        *cut = true;
                        break;
                    }
                    if keep || !table.rows.is_empty() {
                        table.rows.extend((0..gap).map(|_| Vec::new()));
                        self.cells += gap as usize;
                    }
                    table.rows.push(Vec::new());
                }
                "c" => {
                    let value = self.cell(&mut xml, &tag)?;
                    let Some(line) = table.rows.last_mut().filter(|_| !value.is_empty()) else {
                        continue;
                    };
                    let at = tag.get("r").and_then(column).unwrap_or(line.len());
                    if at >= COLUMNS {
                        *cut = true;
                        continue;
                    }
                    if line.len() <= at {
                        line.resize(at + 1, Vec::new());
                    }
                    line[at] = vec![Span::new(value)];
                    self.cells += 1;
                }
                _ => {}
            }
        }
        while table.rows.last().is_some_and(Vec::is_empty) {
            table.rows.pop();
        }
        if self.places == Places::Free {
            drop_empty_columns(&mut table);
        }
        table.head = head(&table);
        Ok(table)
    }

    fn cell(&self, xml: &mut Xml<'_>, tag: &Tag) -> Result<String> {
        let (mut value, mut inline) = (None, String::new());
        while let Some(piece) = xml.next()? {
            match piece {
                Piece::Start(inside) => match inside.name.as_str() {
                    "v" => value = Some(xml.text()?),
                    "t" => inline.push_str(&xml.text()?),
                    "f" | "rPh" => xml.skip()?,
                    _ => {}
                },
                Piece::End(name) if name == "c" => break,
                _ => {}
            }
        }
        let value = value.unwrap_or_default();
        Ok(match tag.get("t").unwrap_or("n") {
            "s" => {
                let at: Option<usize> = value.trim().parse().ok();
                at.and_then(|at| self.texts.get(at))
                    .cloned()
                    .unwrap_or_default()
            }
            "inlineStr" => inline,
            "b" => if value.trim() == "1" { "TRUE" } else { "FALSE" }.into(),
            "n" => {
                let look = tag.number("s").and_then(|s| usize::try_from(s).ok());
                let look = look.and_then(|s| self.shown.get(s)).copied();
                self.number(value.trim(), look.unwrap_or_default())
            }
            // Text from a formula, a day as text, or an error such as `#REF!`.
            _ => value,
        })
    }

    fn number(&self, value: &str, shown: Shown) -> String {
        let Ok(number) = value.parse::<f64>() else {
            return value.to_owned();
        };
        let moment = || self.moment(number);
        match shown {
            Shown::Number => plain(number),
            Shown::Percent => format!("{}%", plain(number * 100.0)),
            Shown::Day => moment()
                .map(|m| m.date().to_string())
                .unwrap_or_else(|| plain(number)),
            Shown::Time => moment()
                .map(|m| clock(m.time()))
                .unwrap_or_else(|| plain(number)),
            Shown::DayAndTime => {
                let both = moment().map(|m| format!("{} {}", m.date(), clock(m.time())));
                both.unwrap_or_else(|| plain(number))
            }
        }
    }

    /// Excel counts days since the end of 1899, and thinks 1900 had a 29th of
    /// February.
    fn moment(&self, number: f64) -> Option<jiff::civil::DateTime> {
        if !(0.0..3_000_000.0).contains(&number) {
            return None;
        }
        let start = match self.from_1904 {
            true => jiff::civil::date(1904, 1, 1),
            false if number < 60.0 => jiff::civil::date(1899, 12, 31),
            false => jiff::civil::date(1899, 12, 30),
        };
        let seconds = (number * 86_400.0).round() as i64;
        let since = jiff::SignedDuration::from_secs(seconds);
        start.at(0, 0, 0, 0).checked_add(since).ok()
    }
}

fn clock(time: jiff::civil::Time) -> String {
    match time.second() {
        0 => time.strftime("%H:%M").to_string(),
        _ => time.strftime("%H:%M:%S").to_string(),
    }
}

/// `0.1 + 0.2` is stored as `0.30000000000000004`. Excel shows 15 digits.
fn plain(number: f64) -> String {
    let short: f64 = format!("{number:.14e}").parse().unwrap_or(number);
    match short.abs() {
        0.0 => "0".into(),
        size if !(1e-9..1e21).contains(&size) => format!("{short:e}"),
        _ => short.to_string(),
    }
}

/// `AB12` is column 27, counted from 0.
fn column(place: &str) -> Option<usize> {
    let letters = place.bytes().take_while(u8::is_ascii_alphabetic);
    let mut at = 0_usize;
    for letter in letters {
        at = at.checked_mul(26)?;
        at += usize::from(letter.to_ascii_uppercase() - b'A') + 1;
    }
    at.checked_sub(1)
}

/// Many people leave the first columns free, to look nicer.
fn drop_empty_columns(table: &mut Table) {
    let empty = |row: &Vec<Vec<Span>>| row.iter().take_while(|c| c.is_empty()).count();
    let used = table.rows.iter().filter(|r| !r.is_empty());
    let free = used.map(empty).min().unwrap_or(0);
    for row in &mut table.rows {
        row.drain(..free.min(row.len()));
    }
}

/// The first row is a head if every column has a name that is no number.
fn head(table: &Table) -> bool {
    let wide = table.rows.iter().map(Vec::len).max().unwrap_or(0);
    let name = |cell: &Vec<Span>| {
        let text = cell.first().map(|s| s.text.trim()).unwrap_or_default();
        !text.is_empty() && text.parse::<f64>().is_err()
    };
    let first = table.rows.first();
    table.rows.len() > 1 && first.is_some_and(|r| r.len() == wide && r.iter().all(name))
}

/// Texts are kept once, and cells point at them.
fn texts(text: &str) -> Result<Vec<String>> {
    let (mut out, mut xml) = (Vec::new(), Xml::new(text));
    while let Some(piece) = xml.next()? {
        let Piece::Start(tag) = piece else { continue };
        match tag.name.as_str() {
            "si" => out.push(String::new()),
            "t" => {
                let more = xml.text()?;
                if let Some(last) = out.last_mut() {
                    last.push_str(&more);
                }
            }
            // How to pronounce it, in Japanese files.
            "rPh" => xml.skip()?,
            _ => {}
        }
    }
    Ok(out)
}

/// What each look of a cell does to a number.
fn looks(text: &str) -> Result<Vec<Shown>> {
    let (mut own, mut out) = (Vec::new(), Vec::new());
    let (mut xml, mut in_cells) = (Xml::new(text), false);
    while let Some(piece) = xml.next()? {
        match piece {
            Piece::Start(tag) => match tag.name.as_str() {
                "numFmt" => {
                    let id = tag.number("numFmtId").unwrap_or(-1);
                    own.push((id, pattern(tag.get("formatCode").unwrap_or_default())));
                }
                "cellXfs" => in_cells = true,
                "xf" if in_cells => {
                    let id = tag.number("numFmtId").unwrap_or(0);
                    let known = own.iter().find(|(known, _)| *known == id);
                    out.push(known.map_or_else(|| built_in(id), |(_, shown)| *shown));
                }
                _ => {}
            },
            Piece::End(name) if name == "cellXfs" => in_cells = false,
            _ => {}
        }
    }
    Ok(out)
}

fn built_in(id: i64) -> Shown {
    match id {
        9 | 10 => Shown::Percent,
        14..=17 | 27..=31 | 36 | 50..=54 | 57 | 58 => Shown::Day,
        18..=21 | 32..=35 | 45..=47 | 55 | 56 => Shown::Time,
        22 => Shown::DayAndTime,
        _ => Shown::Number,
    }
}

/// `d/m/yyyy hh:mm` is a day and a time. Words in quotes and brackets are not
/// part of that.
fn pattern(code: &str) -> Shown {
    let (mut bare, mut chars) = (String::new(), code.chars());
    while let Some(c) = chars.next() {
        match c {
            '"' => drop(chars.by_ref().find(|c| *c == '"')),
            '[' => {
                let inside: String = chars.by_ref().take_while(|c| *c != ']').collect();
                // `[h]:mm` counts hours past a day.
                if inside.chars().all(|c| matches!(c, 'h' | 'm' | 's' | 'H')) {
                    bare.push_str(&inside);
                }
            }
            '\\' | '_' | '*' => drop(chars.next()),
            ';' => break,
            c => bare.push(c.to_ascii_lowercase()),
        }
    }
    let has = |all: &[char]| bare.contains(all);
    match (has(&['d', 'y']), has(&['h', 's'])) {
        (true, true) => Shown::DayAndTime,
        (true, false) => Shown::Day,
        (false, true) => Shown::Time,
        _ if bare.contains('%') => Shown::Percent,
        _ if bare.contains("mmm") => Shown::Day,
        _ => Shown::Number,
    }
}
