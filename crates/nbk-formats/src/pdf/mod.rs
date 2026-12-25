//! The text of a PDF. Not what it looks like: a browser shows that already.
//!
//! Most PDFs say which letters they draw. Some only have pictures of text, from
//! a scanner, and those have nothing to read. The document says `cut` when
//! something could not be read.

mod font;
mod layout;
mod object;
mod page;

use crate::doc::{Block, Document};
use crate::{Result, text};
use layout::{Line, Sizes};
use object::{Dict, File, Object};
use page::{Page, Piece};
use std::collections::{HashMap, HashSet};

/// Pages after this are left out, and the document says so.
const PAGES: usize = 2_000;

/// Reads the text of a PDF, with each page as a part of its own.
pub fn read(bytes: &[u8]) -> Result<Document> {
    let file = File::open(bytes)?;
    let mut out = Document {
        title: title(&file),
        ..Document::default()
    };
    let (pages, cut) = pages(&file);
    out.cut = cut;
    let mut reader = Page::new(&file);
    let mut read: Vec<Vec<Line>> = Vec::new();
    for page in &pages {
        reader.start();
        if let Some(one) = contents(&file, page)? {
            reader.read(&one, &page.resources, page.turn)?;
        }
        let pieces = upright(&reader.pieces, reader.picture, &mut out.hidden);
        out.cut |= reader.unknown > 20 && reader.unknown > pieces.len();
        out.cut |= pieces.is_empty() && reader.picture;
        read.push(layout::lines(&pieces));
    }
    drop_edges(&mut read);
    let sizes = Sizes::of(read.iter().flatten());
    let many = read.len() > 1;
    for (number, lines) in read.into_iter().enumerate() {
        if many {
            out.blocks.push(Block::Part(format!("Page {}", number + 1)));
        }
        out.blocks.extend(layout::blocks(lines, &sizes));
    }
    out.hidden = out.hidden.trim().to_owned();
    Ok(out)
}

struct Sheet {
    dict: Dict,
    resources: Dict,
    turn: i64,
}

/// All pages, in order. What a page does not say itself, the group it is in
/// says for it.
fn pages(file: &File<'_>) -> (Vec<Sheet>, bool) {
    let root = file.about.get("Root").and_then(|r| file.dict(r));
    let root = root.or_else(|| file.dict(&Object::Ref(file.of_type("Catalog")?)));
    let top = root
        .and_then(|r| r.get("Pages").cloned())
        .unwrap_or_default();
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    let mut left = vec![(top, Dict::new(), 0_i64)];
    while let Some((object, resources, turn)) = left.pop() {
        // A page that holds itself would go on forever.
        if let Object::Ref(number) = object
            && !seen.insert(number)
        {
            continue;
        }
        let Some(dict) = file.dict(&object) else {
            continue;
        };
        let own = dict.get("Resources").and_then(|r| file.dict(r));
        let resources = own.unwrap_or(resources);
        let turn = file.number(dict.get("Rotate")).map_or(turn, |n| n as i64);
        if dict.contains_key("Kids") {
            let kids = file.list(dict.get("Kids"));
            left.extend(kids.into_iter().rev().map(|k| (k, resources.clone(), turn)));
            continue;
        }
        if out.len() == PAGES {
            return (out, true);
        }
        out.push(Sheet {
            dict,
            resources,
            turn,
        });
    }
    (out, false)
}

/// A page may be in several streams, cut anywhere between two words.
fn contents(file: &File<'_>, page: &Sheet) -> Result<Option<Vec<u8>>> {
    let all = match page.dict.get("Contents") {
        Some(one @ Object::Ref(_)) => match file.get(one) {
            Object::List(all) => all,
            _ => vec![one.clone()],
        },
        Some(Object::List(all)) => all.clone(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for one in all {
        if let Object::Ref(number) = one
            && let Some(bytes) = file.stream(number)?
        {
            out.extend(bytes);
            out.push(b'\n');
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// The text that stands the way the page is read, and then the rest. Text
/// without color is what a scanner found in a picture, and otherwise a trick.
fn upright(all: &[Piece], picture: bool, hidden: &mut String) -> Vec<Piece> {
    let unseen: usize = all.iter().filter(|p| p.unseen).map(|p| p.text.len()).sum();
    let seen: usize = all.iter().filter(|p| !p.unseen).map(|p| p.text.len()).sum();
    let scanned = picture && unseen > seen;
    let (mut kept, mut count) = (Vec::new(), HashMap::new());
    for piece in all {
        if piece.unseen && !scanned || piece.size < 1.0 {
            hidden.push_str(&piece.text);
            hidden.push(' ');
            continue;
        }
        *count.entry(piece.turned).or_insert(0) += piece.text.len();
        kept.push(piece.clone());
    }
    let most = count
        .into_iter()
        .max_by_key(|(turn, n)| (*n, 4 - turn))
        .map_or(0, |(turn, _)| turn);
    // The sort keeps the order of what stands the same way.
    kept.sort_by_key(|p| (p.turned + 4 - most) % 4);
    kept
}

/// Leaves out what stands at the top or the bottom of nearly every page: the
/// name of the document, and "Page 3 of 10".
fn drop_edges(pages: &mut [Vec<Line>]) {
    if pages.len() < 4 {
        return;
    }
    let same = |line: &Line| -> String {
        let text = line.text();
        text.chars()
            .filter(|c| !c.is_ascii_digit() && !c.is_whitespace())
            .collect()
    };
    let edge = |lines: &[Line], at: usize| {
        let (high, low) = lines
            .iter()
            .fold((f64::MIN, f64::MAX), |(h, l), x| (h.max(x.at), l.min(x.at)));
        let tall = (high - low).max(1.0);
        lines[at].at > high - tall * 0.08 || lines[at].at < low + tall * 0.08
    };
    let mut count: HashMap<String, usize> = HashMap::new();
    for lines in pages.iter() {
        let own: HashSet<String> = (0..lines.len())
            .filter(|at| edge(lines, *at))
            .map(|at| same(&lines[at]))
            .collect();
        own.into_iter()
            .for_each(|text| *count.entry(text).or_default() += 1);
    }
    let most = pages.len() * 6 / 10;
    for lines in pages.iter_mut() {
        let keep: Vec<bool> = (0..lines.len())
            .map(|at| !edge(lines, at) || count.get(&same(&lines[at])).is_none_or(|n| *n <= most))
            .collect();
        let mut keep = keep.into_iter();
        lines.retain(|_| keep.next().unwrap_or(true));
    }
}

fn title(file: &File<'_>) -> Option<String> {
    let about = file.about.get("Info").and_then(|i| file.dict(i))?;
    let Object::Text(title) = file.get(about.get("Title")?) else {
        return None;
    };
    let title = text::decode(&title).text.trim().to_owned();
    (!title.is_empty()).then_some(title)
}
