//! JSON, with comments and a comma after the last item, and JSON5.

use crate::commas::{self, Notes};
use crate::{Broken, Key, Making, New, Put, Style, Value, What};
use std::fmt::Write as _;

struct Reader<'t> {
    text: &'t str,
    at: usize,
    five: bool,
}

/// Something with an end: a text, a number or a word.
struct One {
    what: What,
    text: String,
    style: Style,
}

type Read<T> = Result<T, Broken>;

/// Reads a whole file.
pub fn read(text: &str, five: bool) -> Read<Vec<Value>> {
    let mut it = Reader { text, at: 0, five };
    let mut out = Making::default();
    it.space()?;
    if it.at == text.len() {
        // An empty file has nothing wrong in it yet.
        return Ok(Making::new(What::Group).done(text.len()));
    }
    let mut key = Some((Key::At(0), it.at));
    loop {
        // A value.
        let (name, at) = match key.take() {
            Some(it) => it,
            None => (out.place(), it.at),
        };
        let from = it.at;
        match it.next() {
            Some(sign @ ('{' | '[')) => {
                it.at += 1;
                let what = if sign == '{' { What::Group } else { What::List };
                out.open(name, what, at, from).style = Style::Closed;
                it.space()?;
                if it.next() != Some(if sign == '{' { '}' } else { ']' }) {
                    if sign == '{' {
                        key = Some(it.key()?);
                    }
                    continue;
                }
            }
            _ => {
                let one = it.one()?;
                out.one(name, one.what, at, from..it.at, one.text).style = one.style;
            }
        }
        // What comes after it.
        loop {
            let end = it.at;
            it.space()?;
            let Some(top) = out.top() else {
                return match it.next() {
                    None => Ok(out.values),
                    Some(_) => it.wrong("nothing can come after the end"),
                };
            };
            let is_group = out.values[top].what == What::Group;
            let close = if is_group { '}' } else { ']' };
            let mut comma = false;
            if it.next() == Some(',') {
                comma = true;
                it.at += 1;
                it.space()?;
            }
            match it.next() {
                Some(sign) if sign == close => {
                    it.at += 1;
                    out.close(it.at);
                }
                None => return it.wrong(format!("a {close} is missing at the end")),
                Some(_) if comma => {
                    if is_group {
                        key = Some(it.key()?);
                    }
                    break;
                }
                Some('}' | ']') => return it.wrong(format!("this should be a {close}")),
                Some(_) => {
                    return Err(Broken::new(text, end, "a comma is missing after this"));
                }
            }
        }
    }
}

impl Reader<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn next(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn wrong<T>(&self, why: impl Into<String>) -> Read<T> {
        Err(Broken::new(self.text, self.at, why))
    }

    /// Goes past space and comments.
    fn space(&mut self) -> Read<()> {
        match Notes::Slashes.skip(self.text, self.at) {
            Ok(at) => {
                self.at = at;
                Ok(())
            }
            Err(at) => Err(Broken::new(self.text, at, "this comment has no end")),
        }
    }

    /// A key, and the colon after it. Also gives where it begins.
    fn key(&mut self) -> Read<(Key, usize)> {
        let at = self.at;
        let name = match self.next() {
            Some('"') => self.quoted('"')?,
            Some('\'') if self.five => self.quoted('\'')?,
            Some(c) if is_name(c) && !c.is_ascii_digit() => {
                let rest = self.rest();
                let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
                if !self.five {
                    return self.wrong("this name needs quotes");
                }
                let name = rest[..end].to_owned();
                self.at += end;
                name
            }
            None => return self.wrong("a } is missing at the end"),
            Some(_) => return self.wrong("a name in quotes should be here"),
        };
        self.space()?;
        if self.next() != Some(':') {
            return self.wrong("a : is missing after the name");
        }
        self.at += 1;
        self.space()?;
        Ok((Key::Name(name), at))
    }

    /// A text, a number or a word.
    fn one(&mut self) -> Read<One> {
        let quote = match self.next() {
            Some('"') => Some('"'),
            Some('\'') if self.five => Some('\''),
            Some('\'') => return self.wrong("text needs double quotes"),
            None => return self.wrong("something is missing at the end"),
            Some(_) => None,
        };
        if let Some(quote) = quote {
            let text = self.quoted(quote)?;
            let style = Style::Quoted(quote);
            return Ok(One {
                what: What::Text,
                text,
                style,
            });
        }
        let rest = self.rest();
        let ends = |c: char| c.is_whitespace() || ",:]}[{\"'/".contains(c);
        let word = rest[..rest.find(ends).unwrap_or(rest.len())].to_owned();
        let Some(what) = kind(&word, self.five) else {
            return self.wrong(if word.is_empty() {
                "a value is missing here"
            } else if word.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c)) {
                "this is not a number"
            } else {
                "text needs quotes"
            });
        };
        self.at += word.len();
        Ok(One {
            what,
            text: word,
            style: Style::Bare,
        })
    }

    fn quoted(&mut self, quote: char) -> Read<String> {
        let from = self.at;
        let mut out = String::new();
        let mut rest = self.text[from + 1..].char_indices().peekable();
        let code = |rest: &mut std::iter::Peekable<std::str::CharIndices>, many: usize| {
            let mut sum = 0;
            for _ in 0..many {
                let digit = rest.next_if(|(_, c)| c.is_ascii_hexdigit())?.1;
                sum = sum * 16 + digit.to_digit(16)?;
            }
            Some(sum)
        };
        while let Some((at, c)) = rest.next() {
            let here = from + 1 + at;
            let wrong = |why: &str| Err(Broken::new(self.text, here, why));
            match c {
                _ if c == quote => {
                    self.at = here + 1;
                    return Ok(out);
                }
                '\n' => return wrong("the quote at the end of this line is missing"),
                '\\' => match rest.next().map(|(_, c)| c) {
                    Some(c @ ('"' | '\\' | '/')) => out.push(c),
                    Some('b') => out.push('\u{8}'),
                    Some('f') => out.push('\u{c}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let Some(mut unit) = code(&mut rest, 4) else {
                            return wrong("four digits should follow \\u");
                        };
                        // An emoji is two of these.
                        if (0xd800..0xdc00).contains(&unit) {
                            let mut ahead = rest.clone();
                            let two = ahead.next().is_some_and(|(_, c)| c == '\\')
                                && ahead.next().is_some_and(|(_, c)| c == 'u');
                            if let Some(low) = two.then(|| code(&mut ahead, 4)).flatten()
                                && (0xdc00..0xe000).contains(&low)
                            {
                                unit = 0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00);
                                rest = ahead;
                            }
                        }
                        out.push(char::from_u32(unit).unwrap_or('\u{fffd}'));
                    }
                    Some('x') if self.five => match code(&mut rest, 2).and_then(char::from_u32) {
                        Some(c) => out.push(c),
                        None => return wrong("two digits should follow \\x"),
                    },
                    Some('v') if self.five => out.push('\u{b}'),
                    Some('0') if self.five => out.push('\0'),
                    Some('\n') if self.five => {}
                    Some(c) if self.five && !c.is_ascii_digit() => out.push(c),
                    _ => return wrong("this \\ means nothing here"),
                },
                c if c < ' ' && !self.five => {
                    return wrong("a sign in this text has to be written with a \\");
                }
                c => out.push(c),
            }
        }
        Err(Broken::new(
            self.text,
            from,
            "the quote at the end of this text is missing",
        ))
    }
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '\u{200c}' | '\u{200d}')
}

/// What a word without quotes is, if it is anything.
pub fn kind(word: &str, five: bool) -> Option<What> {
    match word {
        "true" | "false" => return Some(What::Bool),
        "null" => return Some(What::Nothing),
        _ => {}
    }
    let number = word
        .strip_prefix('-')
        .or_else(|| word.strip_prefix('+').filter(|_| five));
    let number = number.unwrap_or(word);
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if five {
        let hex = number
            .strip_prefix("0x")
            .or_else(|| number.strip_prefix("0X"));
        let is_hex = |hex: &str| !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit());
        if matches!(number, "Infinity" | "NaN") || hex.is_some_and(is_hex) {
            return Some(What::Number);
        }
    }
    let (start, power) = match number.split_once(['e', 'E']) {
        Some((start, power)) => (start, power.strip_prefix(['-', '+']).unwrap_or(power)),
        None => (number, "0"),
    };
    let (whole, part) = match start.split_once('.') {
        Some((whole, "")) if five && !whole.is_empty() => (whole, "0"),
        Some(("", part)) if five => ("0", part),
        Some(parts) => parts,
        None => (start, "0"),
    };
    let fine = digits(whole) && (whole == "0" || !whole.starts_with('0'));
    (fine && digits(part) && digits(power)).then_some(What::Number)
}

/// A text in quotes.
fn quote(text: &str, quote: char) -> String {
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            // Two that end a line for some programs.
            c if c < ' ' || matches!(c, '\u{7f}' | '\u{2028}' | '\u{2029}') => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c if c == quote || c == '\\' => out.extend(['\\', c]),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

fn code(new: &New, like: Style, five: bool) -> String {
    match new {
        New::Text(text) => match like {
            Style::Quoted(sign) if five => quote(text, sign),
            _ => quote(text, '"'),
        },
        New::Written(text) => text.clone(),
        _ => "null".into(),
    }
}

/// How a new value could be written in the place of one.
pub fn ways(old: &Value, new: &New, five: bool) -> Vec<String> {
    vec![code(new, old.style, five)]
}

/// How a new value could be added to a list.
pub fn add(text: &str, values: &[Value], list: usize, new: &New, five: bool) -> Vec<Vec<Put>> {
    let last = crate::inside(values, list).last();
    let like = last.map_or(Style::Bare, |last| values[last].style);
    commas::add(text, values, list, &code(new, like, five), Notes::Slashes)
}
