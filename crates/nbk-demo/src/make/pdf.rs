//! PDF, with text that can be selected and found.

use super::art::{Picture, zlib};
use super::paper::{Block, Paper, is_number};
use std::fmt::Write;

/// A4, in points.
const WIDE: f32 = 595.0;
const HIGH: f32 = 842.0;
const EDGE: f32 = 64.0;

/// How wide Helvetica is, from the space to `~`, in thousandths of its size.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn wide(text: &str, size: f32) -> f32 {
    let one = |c: char| {
        let at = (c as usize).checked_sub(32);
        let known = at.and_then(|at| WIDTHS.get(at)).copied();
        f32::from(known.unwrap_or(556))
    };
    text.chars().map(one).sum::<f32>() * size / 1000.0
}

/// Text the way a content stream has it, in the encoding of Windows.
fn quoted(text: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in text.chars() {
        match c {
            '(' | ')' | '\\' => out.extend([b'\\', c as u8]),
            '\u{2019}' => out.push(0x92),
            '\u{20ac}' => out.push(0x80),
            c if (c as u32) < 256 => out.push(c as u32 as u8),
            _ => out.push(b'?'),
        }
    }
    out.push(b')');
    out
}

/// Puts things on pages, from the top down.
struct Press {
    pages: Vec<Vec<u8>>,
    /// How far down the page is used, from the bottom.
    y: f32,
}

impl Press {
    fn new() -> Self {
        Self {
            pages: vec![vec![]],
            y: HIGH - EDGE,
        }
    }

    fn page(&mut self) -> &mut Vec<u8> {
        if self.pages.is_empty() {
            self.pages.push(vec![]);
        }
        let last = self.pages.len() - 1;
        &mut self.pages[last]
    }

    fn turn(&mut self) {
        self.pages.push(vec![]);
        self.y = HIGH - EDGE;
    }

    /// Goes down, and to the next page if there is no room.
    fn down(&mut self, by: f32) {
        self.y -= by;
        if self.y < EDGE + 20.0 {
            self.turn();
            self.y -= by;
        }
    }

    fn put(&mut self, x: f32, bold: bool, size: f32, text: &str) {
        let font = if bold { "B" } else { "R" };
        let start = format!("BT /{font} {size} Tf {x:.1} {:.1} Td ", self.y);
        let page = self.page();
        page.extend(start.into_bytes());
        page.extend(quoted(text));
        page.extend(b" Tj ET\n");
    }

    fn line(&mut self, from: f32, to: f32, gray: f32) {
        let y = self.y;
        let line = format!("{gray} G 0.6 w {from:.1} {y:.1} m {to:.1} {y:.1} l S 0 G\n");
        self.page().extend(line.into_bytes());
    }

    fn words(&mut self, bold: bool, size: f32, text: &str) {
        let mut line = String::new();
        for word in text.split_whitespace() {
            let longer = format!("{line}{}{word}", if line.is_empty() { "" } else { " " });
            if wide(&longer, size) > WIDE - 2.0 * EDGE && !line.is_empty() {
                self.down(size * 1.45);
                self.put(EDGE, bold, size, &line);
                line = word.to_owned();
            } else {
                line = longer;
            }
        }
        self.down(size * 1.45);
        self.put(EDGE, bold, size, &line);
    }

    fn table(&mut self, rows: &[Vec<String>]) {
        let count = rows.iter().map(Vec::len).max().unwrap_or(1);
        let widest = |n: usize| {
            let cells = rows.iter().filter_map(|row| row.get(n));
            cells.map(|cell| wide(cell, 10.0)).fold(24.0, f32::max)
        };
        let widths: Vec<_> = (0..count).map(widest).collect();
        let room = WIDE - 2.0 * EDGE;
        let gap = ((room - widths.iter().sum::<f32>()) / count as f32).max(6.0);
        for (n, row) in rows.iter().enumerate() {
            self.down(19.0);
            let mut x = EDGE;
            for (cell, width) in row.iter().zip(&widths) {
                let right = is_number(cell) && x > EDGE;
                let shift = if right { width - wide(cell, 10.0) } else { 0.0 };
                self.put(x + shift, n == 0, 10.0, cell);
                x += width + gap;
            }
            self.y -= 6.0;
            self.line(EDGE, WIDE - EDGE, if n == 0 { 0.3 } else { 0.85 });
        }
        self.y -= 6.0;
    }
}

/// Puts numbered objects one after another, with the table of where they are.
fn file(objects: &[Vec<u8>], info: usize) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut places = String::new();
    for (n, object) in objects.iter().enumerate() {
        // Exactly 20 bytes, with the end of the line.
        let _ = writeln!(places, "{:010} 00000 n ", out.len());
        out.extend(format!("{} 0 obj\n", n + 1).into_bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let (start, count) = (out.len(), objects.len() + 1);
    let end = format!(
        "xref\n0 {count}\n0000000000 65535 f \n{places}trailer\n\
         << /Size {count} /Root 1 0 R /Info {info} 0 R >>\nstartxref\n{start}\n%%EOF\n"
    );
    out.extend(end.into_bytes());
    out
}

fn stream(about: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {about} /Length {} >>\nstream\n", bytes.len()).into_bytes();
    out.extend(bytes);
    out.extend(b"\nendstream");
    out
}

fn info(title: &str, author: &str) -> Vec<u8> {
    let mut out = b"<< /Title ".to_vec();
    out.extend(quoted(title));
    out.extend(b" /Author ");
    out.extend(quoted(author));
    out.extend(b" >>");
    out
}

/// A document with text.
pub fn pdf(paper: &Paper) -> Vec<u8> {
    let mut press = Press::new();
    press.words(true, 20.0, &paper.title);
    press.y -= 8.0;
    for block in &paper.blocks {
        match block {
            Block::Heading(text) => {
                press.y -= 10.0;
                press.words(true, 12.5, text);
            }
            Block::Text(text) => {
                press.words(false, 10.5, text);
                press.y -= 7.0;
            }
            Block::Table(rows) => press.table(rows),
            Block::Page => press.turn(),
            Block::Sign(names) => {
                press.down(56.0);
                for (n, name) in names.iter().enumerate() {
                    let x = EDGE + n as f32 * 240.0;
                    press.line(x, x + 200.0, 0.4);
                    press.y -= 14.0;
                    press.put(x, false, 9.0, name);
                    press.y += 14.0;
                }
                press.y -= 20.0;
            }
        }
    }
    let count = press.pages.len();
    // The catalog, the list of pages, two fonts, what it is, then every page
    // with its contents.
    let kids: String = (0..count).map(|n| format!("{} 0 R ", 6 + n * 2)).collect();
    let font = |name: &str| {
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>")
            .into_bytes()
    };
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count {count} /Kids [ {kids}] >>").into_bytes(),
        font("Helvetica"),
        font("Helvetica-Bold"),
        info(&paper.title, &paper.author),
    ];
    for (n, mut page) in press.pages.into_iter().enumerate() {
        let foot = format!("{} of {count}", n + 1);
        let x = WIDE - EDGE - wide(&foot, 8.0);
        page.extend(format!("0.5 g BT /R 8 Tf {x:.1} 36 Td ({foot}) Tj ET\n").into_bytes());
        let about = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDE} {HIGH}] /Contents {} 0 R \
             /Resources << /Font << /R 3 0 R /B 4 0 R >> >> >>",
            7 + n * 2
        );
        objects.push(about.into_bytes());
        objects.push(stream("/Filter /FlateDecode", &zlib(&page)));
    }
    file(&objects, 5)
}

/// Pictures, one on each page, as a scanner or a contact sheet gives them.
pub fn pictures(title: &str, author: &str, all: &[Picture]) -> Vec<u8> {
    let count = all.len();
    let kids: String = (0..count).map(|n| format!("{} 0 R ", 4 + n * 3)).collect();
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count {count} /Kids [ {kids}] >>").into_bytes(),
        info(title, author),
    ];
    for (n, picture) in all.iter().enumerate() {
        let (width, height) = picture.size();
        let high = WIDE * f32::from(height) / f32::from(width);
        let about = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDE} {high:.1}] /Contents {} 0 R \
             /Resources << /XObject << /P {} 0 R >> >> >>",
            5 + n * 3,
            6 + n * 3
        );
        objects.push(about.into_bytes());
        let draw = format!("q {WIDE} 0 0 {high:.1} 0 0 cm /P Do Q");
        objects.push(stream("", draw.as_bytes()));
        let about = format!(
            "/Type /XObject /Subtype /Image /Width {width} /Height {height} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode"
        );
        objects.push(stream(&about, &picture.jpeg()));
    }
    file(&objects, 3)
}
