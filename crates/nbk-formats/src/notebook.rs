//! Jupyter notebooks, `.ipynb`: the words, the code and what it printed, as
//! Markdown. A notebook is made of Markdown already, so nothing is lost on the
//! way there but the pictures.

use crate::{Error, Result};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;
use std::fmt::Write;

/// The most that is shown of what one cell printed.
const PRINTED: usize = 20_000;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Notebook {
    cells: Vec<Cell>,
    /// Where cells were before 2014.
    worksheets: Vec<Notebook>,
    metadata: Value,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cell {
    cell_type: String,
    source: Lines,
    /// What `source` was called for code before 2014.
    input: Lines,
    outputs: Vec<Output>,
    /// Of a heading, which was a kind of cell once.
    level: Option<usize>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Output {
    text: Lines,
    data: Shown,
    ename: String,
    evalue: String,
}

/// The same thing in several forms, for whoever shows it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Shown {
    #[serde(rename = "text/markdown")]
    markdown: Lines,
    #[serde(rename = "text/plain")]
    plain: Lines,
    #[serde(rename = "image/png")]
    png: Lines,
    #[serde(rename = "image/jpeg")]
    jpeg: Lines,
    #[serde(rename = "image/svg+xml")]
    svg: Lines,
}

/// Text, or a list of its lines. Both are allowed everywhere.
#[derive(Deserialize)]
#[serde(untagged)]
enum Lines {
    One(String),
    Many(Vec<String>),
    /// Something else, which says nothing to people.
    Other(IgnoredAny),
}

impl Default for Lines {
    fn default() -> Self {
        Self::Many(Vec::new())
    }
}

impl Lines {
    fn text(&self) -> String {
        match self {
            Self::One(text) => text.clone(),
            Self::Many(lines) => lines.concat(),
            Self::Other(_) => String::new(),
        }
    }
}

/// Reads a notebook as Markdown.
pub fn markdown(file: &[u8]) -> Result<String> {
    let book: Notebook = serde_json::from_slice(file).map_err(|e| match e.is_data() {
        true => Error::not_that("a notebook"),
        false => Error::damaged(e.to_string()),
    })?;
    let named = ["/language_info/name", "/kernelspec/language"];
    let language = named
        .iter()
        .find_map(|at| book.metadata.pointer(at)?.as_str());
    let language = language.unwrap_or("python").to_lowercase();
    let mut out = String::new();
    for cell in book
        .cells
        .iter()
        .chain(book.worksheets.iter().flat_map(|s| &s.cells))
    {
        let source = cell.source.text() + &cell.input.text();
        match cell.cell_type.as_str() {
            "code" => {
                fenced(&mut out, &language, &source);
                cell.outputs.iter().for_each(|one| printed(&mut out, one));
            }
            "heading" => {
                let level = cell.level.unwrap_or(1).clamp(1, 6);
                part(
                    &mut out,
                    &format!("{} {}", "#".repeat(level), source.trim()),
                );
            }
            "raw" => fenced(&mut out, "", &source),
            _ => part(&mut out, source.trim_matches('\n')),
        }
    }
    Ok(out)
}

fn printed(out: &mut String, one: &Output) {
    let data = &one.data;
    let markdown = data.markdown.text();
    if !markdown.trim().is_empty() {
        return part(out, markdown.trim_matches('\n'));
    }
    let picture = [&data.png, &data.jpeg, &data.svg]
        .iter()
        .any(|p| !p.text().is_empty());
    let mut text = one.text.text() + &data.plain.text();
    if !one.ename.is_empty() {
        text = format!("{}: {}", one.ename, one.evalue);
    }
    // `<Figure size 640x480 with 1 Axes>` says less than that.
    if picture {
        return part(out, "*A picture*");
    }
    if let Some((end, _)) = text.char_indices().nth(PRINTED) {
        text.truncate(end);
        text.push_str("\n…");
    }
    fenced(out, "", &text);
}

fn part(out: &mut String, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(text);
    out.push('\n');
}

/// Code between fences that are longer than any inside it.
fn fenced(out: &mut String, language: &str, text: &str) {
    let text = text.trim_matches('\n');
    if text.trim().is_empty() {
        return;
    }
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    let mut code = String::new();
    let _ = write!(code, "{fence}{language}\n{text}\n{fence}");
    part(out, &code);
}
