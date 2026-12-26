//! What Notion gives as "Markdown & CSV": a page is a Markdown file, what is in a
//! page is in a folder with its name, and a database is a CSV file next to a
//! folder with a page for each row.
//!
//! Notion does not describe the names, so this knows what people see in their
//! exports: 32 digits at the end of a name are the ID of a page, folders come
//! with and without them, a database is there twice, and all of it can be packed
//! once more as `Export-…-Part-1.zip`.

pub use super::cells::{Dates, Leading, Table};
pub use super::words::LED;
use super::words::{Leads, linked};
use super::{cells, one_line, plain, unpointed};
use crate::archive::{safe_path, zip::Zip};
use crate::source::ReadSeek;
use crate::{Error, Result, text};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};

/// The largest page and the largest table that are read.
const LARGEST: u64 = 64 << 20;
/// How much text is enough for one answer, however many pages were asked for.
const ENOUGH: usize = 16 << 20;

/// A page to read.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Wanted {
    /// Its number in the zip.
    pub entry: usize,
    /// Its path in the export, which its links count from.
    pub path: String,
    /// The columns, if it is the page of a row. What it says about them at its top
    /// is in the table already.
    pub columns: Vec<String>,
}

/// A page.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Page {
    /// What it is called on the page itself, where it is not cut off.
    pub title: String,
    /// The same, to find its row by. Not cut off at all.
    pub called: String,
    /// Its text, as Markdown. For the page of a row without the title and the
    /// values at the top.
    pub text: String,
    /// Where its links lead that do not lead to the web, by number. In the text
    /// they lead to [`LED`], the mark and that number: `led-mark-7`.
    pub links: Vec<Lead>,
    /// For the page of a row, the values that stand at its top by the name of the
    /// column, written like those in a [`Table`].
    pub values: Vec<(String, String)>,
}

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lead {
    /// Another file in the export, by its path.
    File(String),
    /// A page at Notion. It may be in the export as well, by its ID.
    Page {
        /// The ID.
        id: String,
        /// The address, for when it is not.
        address: String,
    },
}

/// A value the way it stands in a [`Table`], if that is not how it is written.
pub fn normal(value: &str) -> String {
    cells::normal(value)
}

/// Whether something is one of Notion's IDs.
fn is_id(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// `Boat plans 0123….md` is `Boat plans` with an ID. The ending has to be gone
/// already.
pub fn name_and_id(name: &str) -> (&str, Option<&str>) {
    let name = name.strip_suffix("_all").unwrap_or(name);
    match name.rsplit_once(' ') {
        Some((name, id)) if is_id(id) => (name, Some(id)),
        _ if is_id(name) => ("", Some(name)),
        _ => (name, None),
    }
}

/// Whether a file in a zip is another zip with a part of the export.
pub fn is_part(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    let part = name
        .strip_suffix(".zip")
        .and_then(|n| n.rsplit_once("-Part-"));
    part.is_some_and(|(before, number)| {
        before.starts_with("Export")
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Whether a zip looks like one of these.
pub(super) fn is_one<R: ReadSeek>(zip: &Zip<R>) -> bool {
    zip.listing().entries.iter().any(|entry| {
        let name = entry.path.rsplit('/').next().unwrap_or_default();
        let known = [".md", ".csv", ".html"].iter();
        let stem = known.filter_map(|ending| name.strip_suffix(ending)).next();
        is_part(&entry.path) || stem.is_some_and(|stem| name_and_id(stem).1.is_some())
    })
}

/// Reads some pages, in the order they were asked for. There can be fewer than
/// that: then ask for the rest. One that cannot be read has an error in its place.
pub fn pages(
    file: impl ReadSeek,
    wanted: &[Wanted],
    mark: &str,
) -> Result<Vec<std::result::Result<Page, Error>>> {
    let mut zip = Zip::open_large(file, super::FILES)?;
    let (mut out, mut size) = (Vec::new(), 0);
    for one in wanted {
        if size > ENOUGH {
            break;
        }
        let read = zip.read(one.entry, LARGEST);
        let page = read.map(|bytes| page(&text::decode(&bytes).text, one, mark));
        size += page.as_ref().map_or(0, |page| page.text.len());
        out.push(page);
    }
    Ok(out)
}

fn page(raw: &str, wanted: &Wanted, mark: &str) -> Page {
    let raw = plain(raw.trim_start_matches('\u{feff}'));
    let (first, rest) = raw.split_once('\n').unwrap_or((&raw, ""));
    let called = first.strip_prefix("# ").map(cells::called);
    let title = first.strip_prefix("# ").map(one_line);
    let row = !wanted.columns.is_empty();
    let (body, values) = match row && title.is_some() {
        true => without_values(rest, &wanted.columns),
        false => (raw.as_str(), Vec::new()),
    };
    let folder = wanted
        .path
        .rsplit_once('/')
        .map_or("", |(folder, _)| folder);
    let mut links = Vec::new();
    let text = linked(&boxes(body), |to| match lead(to, folder) {
        None => Leads::Nowhere,
        Some(found) => {
            links.push(found);
            Leads::To(format!("{LED}{mark}-{}", links.len() - 1))
        }
    });
    Page {
        title: title.unwrap_or_default(),
        called: called.unwrap_or_default(),
        text,
        links,
        values,
    }
}

/// `Status: Doing` and the like, right below the title, as long as there is such a
/// column. Gives what comes after them, and them.
fn without_values<'a>(text: &'a str, columns: &[String]) -> (&'a str, Vec<(String, String)>) {
    let mut rest = text.trim_start_matches('\n');
    let mut values = Vec::new();
    while let Some((name, after)) = rest.split_once(':') {
        let name = one_line(name);
        if !columns.contains(&name) {
            break;
        }
        let (value, after) = after.split_once('\n').unwrap_or((after, ""));
        values.push((name, cells::normal(&unpointed(value))));
        rest = after;
    }
    (rest, values)
}

/// Notion writes a callout as HTML, which is shown as text here. A quote says the
/// same.
fn boxes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for (n, line) in text.split('\n').enumerate() {
        let bare = line.trim();
        let (starts, ends) = (bare.starts_with("<aside>"), bare.ends_with("</aside>"));
        let was = inside;
        inside = (inside || starts) && !ends;
        let words = bare
            .trim_start_matches("<aside>")
            .trim_end_matches("</aside>");
        // One of Notion's own icons is a picture that only they have.
        let words = match (was || starts, words.trim().strip_prefix("<img ")) {
            (true, Some(icon)) => icon.split_once('>').map_or("", |(_, words)| words),
            _ => words,
        };
        if (starts || ends || (was && bare.starts_with("<img "))) && words.trim().is_empty() {
            continue;
        }
        if n > 0 && !out.is_empty() {
            out.push('\n');
        }
        match was || starts {
            true => out += format!("> {}", words.trim()).trim_end(),
            false => out += line,
        }
    }
    out
}

/// Where a link leads that is not simply one to the web. `folder` is where the
/// page is.
pub(super) fn lead(to: &str, folder: &str) -> Option<Lead> {
    if let Some(rest) = to.strip_prefix("https://") {
        let (host, path) = rest.split_once('/')?;
        let ours = ["notion.so", "notion.site", "notion.com"];
        let notion = ours
            .iter()
            .any(|it| host == *it || host.ends_with(&format!(".{it}")));
        let last = path.split(['?', '#']).next()?.rsplit('/').next()?;
        // `Boat-plans-0123…`
        let id = last.len().checked_sub(32).and_then(|at| last.get(at..))?;
        return (notion && is_id(id)).then(|| Lead::Page {
            id: id.to_owned(),
            address: to.to_owned(),
        });
    }
    // Something with a scheme is no file. A drive of Windows is none either.
    let path = to.split(['?', '#']).next().unwrap_or_default();
    let scheme = path
        .split('/')
        .next()
        .is_some_and(|first| first.contains(':'));
    if path.is_empty() || path.starts_with('/') || scheme {
        return None;
    }
    let path = percent_decode_str(path).decode_utf8().ok()?;
    let mut at: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                at.pop()?;
            }
            part => at.push(part),
        }
    }
    // The same names as in the list of files, which are made safe too.
    Some(Lead::File(safe_path(&at.join("/"))))
}

/// A database, with nothing in it that points at something here. `path` is where
/// its file is in the export.
pub fn table(file: impl ReadSeek, entry: usize, path: &str) -> Result<Table> {
    let mut zip = Zip::open_large(file, super::FILES)?;
    let text = text::decode(&zip.read(entry, LARGEST)?).text;
    let text = unpointed(&plain(text.trim_start_matches('\u{feff}')));
    let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
    Ok(cells::table(crate::table::lines(&text, ','), folder))
}
