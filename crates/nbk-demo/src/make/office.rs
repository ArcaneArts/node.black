//! Word and Excel files, with no more in them than those programs need.

use super::paper::{Block, Paper};
use super::zip::zip;
use jiff::civil::Date;
use std::fmt::Write;

pub(super) const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
pub(super) const LINKS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
pub(super) const OFFICE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const EXCEL: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const FORMAT: &str = "application/vnd.openxmlformats-officedocument";

pub(super) fn safe(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}

/// The two files that say what the others are.
pub(super) fn wrap(main: &str, kind: &str, more: &[(&str, &str)]) -> (String, String) {
    let mut types = format!(
        r#"{HEAD}<Types xmlns="{TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/{main}" ContentType="{FORMAT}.{kind}.main+xml"/>"#
    );
    for (name, kind) in more {
        let _ = write!(
            types,
            r#"<Override PartName="/{name}" ContentType="{FORMAT}.{kind}+xml"/>"#
        );
    }
    types.push_str("</Types>");
    let links = format!(
        r#"{HEAD}<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="{main}"/></Relationships>"#
    );
    (types, links)
}

/// A Word document.
pub fn docx(paper: &Paper, day: Date) -> Vec<u8> {
    let run = |text: &str, look: &str| {
        let text = safe(text);
        format!(r#"<w:r><w:rPr>{look}</w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#)
    };
    let line = |style: &str, text: &str| {
        let run = run(text, "");
        format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr>{run}</w:p>"#)
    };
    let mut body = line("Title", &paper.title);
    for block in &paper.blocks {
        match block {
            Block::Heading(text) => body.push_str(&line("Heading1", text)),
            Block::Text(text) => body.push_str(&line("Normal", text)),
            Block::Page => body.push_str(r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#),
            Block::Sign(names) => {
                for name in names {
                    body.push_str(&line("Normal", ""));
                    body.push_str(&line("Normal", "______________________________"));
                    body.push_str(&line("Normal", name));
                }
            }
            Block::Table(rows) => {
                let borders = ["top", "left", "bottom", "right", "insideH", "insideV"];
                let one = |side: &&str| {
                    format!(r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="BBBBBB"/>"#)
                };
                let borders: String = borders.iter().map(one).collect();
                let _ = write!(
                    body,
                    r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>{borders}</w:tblBorders><w:tblCellMar><w:left w:w="108" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid>"#,
                    "<w:gridCol/>".repeat(rows.first().map_or(0, Vec::len))
                );
                for (n, row) in rows.iter().enumerate() {
                    body.push_str("<w:tr>");
                    for cell in row {
                        let look = if n == 0 { "<w:b/>" } else { "" };
                        let run = run(cell, look);
                        let _ = write!(body, "<w:tc><w:tcPr/><w:p>{run}</w:p></w:tc>");
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
                body.push_str(&line("Normal", ""));
            }
        }
    }
    let document = format!(
        r#"{HEAD}<w:document xmlns:w="{WORD}"><w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1300" w:right="1300" w:bottom="1300" w:left="1300" w:header="700" w:footer="700" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let style = |id: &str, name: &str, before: u32, size: u32, bold: &str| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="{id}"><w:name w:val="{name}"/><w:pPr><w:spacing w:before="{before}" w:after="120"/></w:pPr><w:rPr>{bold}<w:sz w:val="{size}"/></w:rPr></w:style>"#
        )
    };
    let styles = format!(
        r#"{HEAD}<w:styles xmlns:w="{WORD}"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Helvetica" w:hAnsi="Helvetica"/><w:sz w:val="22"/></w:rPr></w:rPrDefault></w:docDefaults>{}{}{}</w:styles>"#,
        style("Normal", "Normal", 0, 22, ""),
        style("Title", "Title", 0, 40, "<w:b/>"),
        style("Heading1", "heading 1", 280, 26, "<w:b/>"),
    );
    let more = [("word/styles.xml", "wordprocessingml.styles")];
    let (types, links) = wrap("word/document.xml", "wordprocessingml.document", &more);
    let to_styles = format!(
        r#"{HEAD}<Relationships xmlns="{LINKS}"><Relationship Id="rId1" Type="{OFFICE}/styles" Target="styles.xml"/></Relationships>"#
    );
    let files: [(&str, &[u8]); 5] = [
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", links.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", to_styles.as_bytes()),
        ("word/styles.xml", styles.as_bytes()),
    ];
    zip(&files, day)
}

/// A cell of a sheet.
#[derive(Debug, Clone)]
pub enum Cell {
    /// Words.
    Text(String),
    /// A number.
    Number(f64),
    /// A formula, with what came out of it.
    Formula(String, f64),
}

impl From<&str> for Cell {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}
impl From<f64> for Cell {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

/// A workbook. Each sheet has a name and rows.
pub fn xlsx(sheets: &[(&str, Vec<Vec<Cell>>)], day: Date) -> Vec<u8> {
    let (mut list, mut links, mut files) = (String::new(), String::new(), Vec::new());
    let mut names = Vec::new();
    for (n, (name, rows)) in sheets.iter().enumerate() {
        let n = n + 1;
        let _ = write!(
            list,
            r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#,
            safe(name)
        );
        let _ = write!(
            links,
            r#"<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>"#
        );
        let mut data = String::new();
        for (r, row) in rows.iter().enumerate() {
            let _ = write!(data, r#"<row r="{}">"#, r + 1);
            for (c, cell) in row.iter().enumerate() {
                let at = format!("{}{}", char::from(b'A' + c as u8), r + 1);
                let _ = match cell {
                    Cell::Text(text) => write!(
                        data,
                        r#"<c r="{at}" t="inlineStr"><is><t>{}</t></is></c>"#,
                        safe(text)
                    ),
                    Cell::Number(n) => write!(data, r#"<c r="{at}"><v>{n}</v></c>"#),
                    Cell::Formula(formula, n) => write!(
                        data,
                        r#"<c r="{at}"><f>{}</f><v>{n}</v></c>"#,
                        safe(formula)
                    ),
                };
            }
            data.push_str("</row>");
        }
        let sheet = format!(
            r#"{HEAD}<worksheet xmlns="{EXCEL}"><sheetData>{data}</sheetData></worksheet>"#
        );
        names.push(format!("xl/worksheets/sheet{n}.xml"));
        files.push(sheet);
    }
    let book = format!(
        r#"{HEAD}<workbook xmlns="{EXCEL}" xmlns:r="{OFFICE}"><sheets>{list}</sheets></workbook>"#
    );
    let links = format!(r#"{HEAD}<Relationships xmlns="{LINKS}">{links}</Relationships>"#);
    let more: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), "spreadsheetml.worksheet"))
        .collect();
    let (types, top) = wrap("xl/workbook.xml", "spreadsheetml.sheet", &more);
    let mut all: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", top.as_bytes()),
        ("xl/workbook.xml", book.as_bytes()),
        ("xl/_rels/workbook.xml.rels", links.as_bytes()),
    ];
    all.extend(
        names
            .iter()
            .zip(&files)
            .map(|(name, sheet)| (name.as_str(), sheet.as_bytes())),
    );
    zip(&all, day)
}
