//! Word, Excel, PowerPoint and OpenDocument files, read-only.
//!
//! All of them are zip files with XML inside. We read the few kinds of element
//! that hold text, headings, lists and tables, and leave the rest. The old
//! formats from before 2007 are something else entirely and are not read.

mod docx;
mod odf;
mod pptx;
mod xlsx;
mod xml;

use crate::archive::zip::Zip;
use crate::doc::{Block, Document, Table};
use crate::source::ReadSeek;
use crate::{Error, Result};
use std::collections::HashMap;
use xml::{Piece, Xml};

/// One file inside may be this large once it is unpacked.
const PART: u64 = 200 << 20;

/// An open office file.
struct Package<R>(Zip<R>);

/// Whether the cells of a sheet stay where they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Places {
    /// Long gaps and empty first columns go, which reads better.
    Free,
    /// `B12` stays `B12`.
    Kept,
}

/// The sheets of a spreadsheet, by name, with every cell where it is in the
/// file. And whether something was left out because there is too much.
pub fn sheets(file: impl ReadSeek) -> Result<(Vec<(String, Table)>, bool)> {
    let found = any(file, Places::Kept)?;
    let mut out: Vec<(String, Table)> = Vec::new();
    for block in found.blocks {
        match (block, out.last_mut()) {
            (Block::Part(name), _) => out.push((name, Table::default())),
            (Block::Table(table), Some((_, last))) => *last = table,
            _ => {}
        }
    }
    Ok((out, found.cut))
}

/// Reads any of these files into a [`Document`]. What it is comes from what is
/// inside, and not from its name.
pub fn read(file: impl ReadSeek) -> Result<Document> {
    let mut found = any(file, Places::Free)?;
    found.blocks = tidy(found.blocks);
    Ok(found)
}

/// Boxes to tick are only letters in these files, and each line of code is a
/// paragraph of its own.
pub(crate) fn tidy(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    for mut block in blocks {
        if let Block::Item { text, .. } | Block::Paragraph(text) = &mut block
            && let Some(first) = text.first_mut()
            && let Some(ticked) = first.text.chars().next().and_then(tick)
        {
            let rest = first.text.trim_start_matches(|c| tick(c).is_some());
            first.text = rest.trim_start().to_owned();
            text.retain(|span| !span.text.is_empty());
            let text = std::mem::take(text);
            let (depth, number) = match block {
                Block::Item { depth, number, .. } => (depth, number),
                _ => (0, None),
            };
            block = Block::Item {
                depth,
                number,
                done: Some(ticked),
                text,
            };
        }
        match (out.last_mut(), block) {
            (Some(Block::Code { text, .. }), Block::Code { text: more, .. }) => {
                text.push('\n');
                text.push_str(&more);
            }
            (_, block) => out.push(block),
        }
    }
    out
}

/// Whether a letter is a box, and whether it is ticked.
fn tick(letter: char) -> Option<bool> {
    match letter {
        '\u{2610}' => Some(false),
        '\u{2611}' | '\u{2612}' => Some(true),
        _ => None,
    }
}

fn any(file: impl ReadSeek, places: Places) -> Result<Document> {
    let mut package = Package(Zip::open(file)?);
    if package.0.find("mimetype").is_some() && package.0.find("content.xml").is_some() {
        return odf::read(&mut package, places);
    }
    let main = package.linked("", "officeDocument")?.into_iter().next();
    let main = main.or_else(|| {
        let known = [
            "word/document.xml",
            "xl/workbook.xml",
            "ppt/presentation.xml",
        ];
        let found = known.into_iter().find(|n| package.0.find(n).is_some());
        found.map(|n| (String::new(), n.to_owned()))
    });
    let (_, main) = main.ok_or_else(|| Error::not_that("an office file"))?;
    let text = package
        .part(&main)?
        .ok_or_else(|| Error::damaged("its main part is missing"))?;
    let mut xml = Xml::new(&text);
    while let Some(piece) = xml.next()? {
        if let Piece::Start(tag) = piece {
            return match tag.name.as_str() {
                "document" => docx::read(&mut package, &main, &text),
                "workbook" => xlsx::read(&mut package, &main, &text, places),
                "presentation" => pptx::read(&mut package, &main, &text),
                _ => Err(Error::unsupported("this kind of office file")),
            };
        }
    }
    Err(Error::damaged("its main part is empty"))
}

impl<R: ReadSeek> Package<R> {
    /// The text of one part, if it is there.
    fn part(&mut self, name: &str) -> Result<Option<String>> {
        match self.0.find(name.trim_start_matches('/')) {
            Some(index) => Ok(Some(xml::decode(&self.0.read(index, PART)?))),
            None => Ok(None),
        }
    }

    /// Where the links of a part lead: their ID and the part or address. With a
    /// `kind`, only those. The links of the whole file are under an empty name.
    fn linked(&mut self, of: &str, kind: &str) -> Result<Vec<(String, String)>> {
        let (folder, name) = of.rsplit_once('/').unwrap_or(("", of));
        let list = match folder.is_empty() {
            true => format!("_rels/{name}.rels"),
            false => format!("{folder}/_rels/{name}.rels"),
        };
        let Some(text) = self.part(&list)? else {
            return Ok(Vec::new());
        };
        let (mut out, mut xml) = (Vec::new(), Xml::new(&text));
        while let Some(piece) = xml.next()? {
            let Piece::Start(tag) = piece else { continue };
            let (Some(id), Some(target)) = (tag.get("Id"), tag.get("Target")) else {
                continue;
            };
            let its_kind = tag.get("Type").unwrap_or_default();
            if !kind.is_empty() && its_kind.rsplit('/').next() != Some(kind) {
                continue;
            }
            let target = match tag.get("TargetMode") {
                Some("External") => target.to_owned(),
                _ => resolve(folder, target),
            };
            out.push((id.to_owned(), target));
        }
        Ok(out)
    }

    /// The same, by ID.
    fn links(&mut self, of: &str) -> Result<HashMap<String, String>> {
        Ok(self.linked(of, "")?.into_iter().collect())
    }
}

/// `../media/a.png` as seen from a folder.
fn resolve(folder: &str, target: &str) -> String {
    if let Some(from_top) = target.strip_prefix('/') {
        return from_top.to_owned();
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    for part in target.split('/') {
        match part {
            "." | "" => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The title from `docProps/core.xml`.
fn title<R: ReadSeek>(package: &mut Package<R>) -> Option<String> {
    let text = package.part("docProps/core.xml").ok()??;
    let mut xml = Xml::new(&text);
    while let Ok(Some(piece)) = xml.next() {
        if matches!(&piece, Piece::Start(tag) if tag.name == "title") {
            let title = xml.text().ok()?.trim().to_owned();
            return (!title.is_empty()).then_some(title);
        }
    }
    None
}
