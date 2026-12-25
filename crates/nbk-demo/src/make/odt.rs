//! An OpenDocument text, as LibreOffice writes it.

use super::office::{HEAD, safe};
use super::paper::{Block, Paper};
use super::zip::zip;
use jiff::civil::Date;
use std::fmt::Write;

const KIND: &str = "application/vnd.oasis.opendocument.text";
const NAMES: &str = concat!(
    r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" "#,
    r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" "#,
    r#"xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" "#,
    r#"xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" "#,
    r#"xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" "#,
    r#"xmlns:dc="http://purl.org/dc/elements/1.1/" office:version="1.3""#
);

/// A text.
pub fn odt(paper: &Paper, day: Date) -> Vec<u8> {
    let line = |style: &str, text: &str| {
        let text = safe(text);
        format!(r#"<text:p text:style-name="{style}">{text}</text:p>"#)
    };
    let mut body = line("Title", &paper.title);
    for block in &paper.blocks {
        match block {
            Block::Heading(text) => {
                let text = safe(text);
                let _ = write!(
                    body,
                    r#"<text:h text:style-name="Heading_20_1" text:outline-level="1">{text}</text:h>"#
                );
            }
            Block::Text(text) => body += &line("Standard", text),
            Block::Page => body += &line("Next", ""),
            Block::Sign(names) => {
                for name in names {
                    body += &line("Standard", "______________________________");
                    body += &line("Standard", name);
                }
            }
            Block::Table(rows) => body += &table(rows, |cell| line("Standard", cell)),
        }
    }
    let content = format!(
        r#"{HEAD}<office:document-content {NAMES}><office:automatic-styles><style:style style:name="Next" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-before="page"/></style:style></office:automatic-styles><office:body><office:text>{body}</office:text></office:body></office:document-content>"#
    );
    let look = |id: &str, name: &str, size: u32, bold: &str| {
        format!(
            r#"<style:style style:name="{id}" style:display-name="{name}" style:family="paragraph"><style:paragraph-properties fo:margin-bottom="0.25cm"/><style:text-properties fo:font-family="Helvetica" fo:font-size="{size}pt"{bold}/></style:style>"#
        )
    };
    let bold = r#" fo:font-weight="bold""#;
    let styles = format!(
        r#"{HEAD}<office:document-styles {NAMES}><office:styles>{}{}{}</office:styles></office:document-styles>"#,
        look("Standard", "Standard", 11, ""),
        look("Title", "Title", 20, bold),
        look("Heading_20_1", "Heading 1", 14, bold),
    );
    let about = format!(
        r#"{HEAD}<office:document-meta {NAMES}><office:meta><dc:title>{}</dc:title><dc:creator>{}</dc:creator></office:meta></office:document-meta>"#,
        safe(&paper.title),
        safe(&paper.author)
    );
    let inside = ["content.xml", "styles.xml", "meta.xml"].map(|name| (name, "text/xml"));
    let list: String = [("/", KIND)]
        .into_iter()
        .chain(inside)
        .map(|(path, kind)| {
            format!(
                r#"<manifest:file-entry manifest:full-path="{path}" manifest:media-type="{kind}"/>"#
            )
        })
        .collect();
    let list = format!(
        r#"{HEAD}<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">{list}</manifest:manifest>"#
    );
    let files: [(&str, &[u8]); 5] = [
        ("mimetype", KIND.as_bytes()),
        ("content.xml", content.as_bytes()),
        ("styles.xml", styles.as_bytes()),
        ("meta.xml", about.as_bytes()),
        ("META-INF/manifest.xml", list.as_bytes()),
    ];
    zip(&files, day)
}

fn table(rows: &[Vec<String>], line: impl Fn(&str) -> String) -> String {
    let wide = rows.first().map_or(0, Vec::len);
    let mut out = format!(
        r#"<table:table table:name="Table"><table:table-column table:number-columns-repeated="{wide}"/>"#
    );
    for row in rows {
        out += "<table:table-row>";
        for cell in row {
            let text = line(cell);
            let _ = write!(
                out,
                r#"<table:table-cell office:value-type="string">{text}</table:table-cell>"#
            );
        }
        out += "</table:table-row>";
    }
    out + "</table:table>"
}
