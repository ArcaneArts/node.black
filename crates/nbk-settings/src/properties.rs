//! `.properties`, as Java reads them.

use crate::{Key, Making, New, Style, Value, What, words};
use std::fmt::Write as _;

/// A line with everything that goes on below it.
fn whole_line(text: &str, from: usize) -> usize {
    let mut at = from;
    loop {
        let end = text[at..].find('\n').map_or(text.len(), |more| at + more);
        let slashes = text[at..end]
            .bytes()
            .rev()
            .take_while(|b| *b == b'\\')
            .count();
        if slashes % 2 == 0 || end == text.len() {
            return end;
        }
        at = end + 1;
    }
}

/// What the letters stand for.
fn said(code: &str) -> String {
    let mut out = String::new();
    let mut rest = code.chars();
    let mut half = None;
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match rest.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            // The line goes on, without the space it begins with.
            Some('\n') => {
                rest = rest
                    .as_str()
                    .trim_start_matches([' ', '\t', '\u{c}'])
                    .chars()
            }
            Some('u') => {
                let four = rest
                    .as_str()
                    .get(..4)
                    .and_then(|four| u32::from_str_radix(four, 16).ok());
                let Some(unit) = four else {
                    out.push('u');
                    continue;
                };
                rest = rest.as_str()[4..].chars();
                // An emoji is two of these.
                match (half.take(), unit) {
                    (_, 0xd800..0xdc00) => {
                        half = Some(unit);
                        continue;
                    }
                    (Some(high), 0xdc00..0xe000) => {
                        let whole = 0x10000 + ((high - 0xd800) << 10) + (unit - 0xdc00);
                        out.push(char::from_u32(whole).unwrap_or('\u{fffd}'));
                    }
                    _ => out.push(char::from_u32(unit).unwrap_or('\u{fffd}')),
                }
            }
            Some(c) => out.push(c),
            None => {}
        }
        half = None;
    }
    out
}

/// Reads a whole file. Nothing in one can be wrong.
pub fn read(text: &str) -> Vec<Value> {
    let mut out = Making::new(What::Group);
    let mut line = 0;
    while line < text.len() {
        let end = whole_line(text, line);
        let space = |c: char| matches!(c, ' ' | '\t' | '\u{c}');
        let at = end - text[line..end].trim_start_matches(space).len();
        let code = &text[at..end];
        line = end + 1;
        if code.is_empty() {
            continue;
        }
        if code.starts_with(['#', '!']) {
            // A comment never goes on below.
            line = text[at..]
                .find('\n')
                .map_or(text.len(), |more| at + more + 1);
            continue;
        }
        // The name goes to the first sign that has no \ before it.
        let mut after_slash = false;
        let ends = |(_, c): &(usize, char)| {
            let is = !after_slash && (matches!(c, '=' | ':') || space(*c));
            after_slash = *c == '\\' && !after_slash;
            is
        };
        let name = code
            .char_indices()
            .find(ends)
            .map_or(code.len(), |(at, _)| at);
        let rest = code[name..].trim_start_matches(space);
        let has_sign = rest.starts_with(['=', ':']);
        let rest = rest.strip_prefix(['=', ':']).unwrap_or(rest);
        // The value can begin on the next line.
        let mut value = rest.trim_start_matches(space);
        while let Some(below) = value.strip_prefix("\\\n") {
            value = below.trim_start_matches(space);
        }
        let place = end - value.len()..end;
        let text = said(value);
        let key = Key::Name(said(&code[..name]));
        let one = out.one(key, words::loose(&text), at, place, text);
        if !has_sign && value.is_empty() {
            one.style = Style::Missing("=");
        }
    }
    out.done(text.len())
}

/// How a new value could be written in the place of one.
pub fn ways(text: &str, old: &Value, new: &New) -> Vec<String> {
    let New::Text(new) = new else {
        return Vec::new();
    };
    // Older programs read these files as Latin letters only, so whatever is not
    // plain is written with its number, unless the file does otherwise.
    let raw = !text.is_ascii();
    // Java writes a \ before these, and does not need one to read them.
    let careful = text.contains("\\:") || text.contains("\\=");
    let mut out = String::new();
    if let Style::Missing(before) = old.style {
        out.push_str(before);
    }
    for (at, c) in new.char_indices() {
        match c {
            ' ' if at == 0 => out.push_str("\\ "),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{c}' => out.push_str("\\f"),
            ':' | '=' | '#' | '!' if careful => out.extend(['\\', c]),
            c if c < ' ' || c == '\u{7f}' || !(raw || c.is_ascii()) => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{unit:04X}");
                }
            }
            c => out.push(c),
        }
    }
    vec![out]
}
