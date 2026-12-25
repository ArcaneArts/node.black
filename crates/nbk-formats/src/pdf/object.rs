//! What a PDF is made of: numbers, names, texts, lists, and streams of bytes.
//!
//! The list of places at the end of a file is often wrong, and programs repair
//! it without a word. So it is not used at all: the whole file is searched for
//! objects, and the last one with a number counts.

use crate::{Error, Limit, Result};
use flate2::read::{DeflateDecoder, ZlibDecoder};
use std::collections::HashMap;
use std::io::Read;

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) enum Object {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    Text(Vec<u8>),
    Name(String),
    List(Vec<Object>),
    Dict(Dict),
    /// Points at another object.
    Ref(u32),
    /// Something to do, in the contents of a page.
    Do(String),
}

pub(super) type Dict = HashMap<String, Object>;

/// Lists in lists. Real files stay below ten.
const DEEPEST: usize = 60;
/// How large one stream may become.
const STREAM: u64 = 100 << 20;
/// How much all of them together.
const STREAMS: u64 = 400 << 20;

/// Reads objects from bytes, one after the other.
pub(super) struct Objects<'a> {
    pub from: &'a [u8],
    pub at: usize,
}

fn is_space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_edge(b: u8) -> bool {
    is_space(b) || b"()<>[]{}/%".contains(&b)
}

impl<'a> Objects<'a> {
    pub fn new(from: &'a [u8]) -> Self {
        Self { from, at: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.from.get(self.at).copied()
    }

    fn spaces(&mut self) {
        while let Some(b) = self.peek() {
            if b == b'%' {
                while self.peek().is_some_and(|b| b != b'\n' && b != b'\r') {
                    self.at += 1;
                }
            } else if is_space(b) {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    /// The next object, or `None` at the end.
    pub fn next(&mut self) -> Option<Object> {
        self.object(0)
    }

    fn object(&mut self, deep: usize) -> Option<Object> {
        loop {
            self.spaces();
            let first = self.peek()?;
            if deep > DEEPEST {
                // Leave it, and whatever it holds.
                self.at = self.from.len();
                return None;
            }
            return Some(match first {
                b'/' => {
                    self.at += 1;
                    Object::Name(self.name())
                }
                b'(' => Object::Text(self.text()),
                b'<' if self.from.get(self.at + 1) == Some(&b'<') => {
                    self.at += 2;
                    Object::Dict(self.dict(deep))
                }
                b'<' => Object::Text(self.hex()),
                b'[' => {
                    self.at += 1;
                    let mut all = Vec::new();
                    loop {
                        self.spaces();
                        match self.peek() {
                            None => break,
                            Some(b']') => {
                                self.at += 1;
                                break;
                            }
                            _ => {}
                        }
                        let Some(one) = self.object(deep + 1) else {
                            break;
                        };
                        all.push(one);
                        refs(&mut all);
                    }
                    Object::List(all)
                }
                b']' | b'>' | b')' | b'{' | b'}' => {
                    self.at += 1;
                    continue;
                }
                _ => self.word(),
            });
        }
    }

    fn word(&mut self) -> Object {
        let start = self.at;
        while self.peek().is_some_and(|b| !is_edge(b)) {
            self.at += 1;
        }
        let word = String::from_utf8_lossy(&self.from[start..self.at]);
        if word.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.')) {
            // Some programs write `--5` or `1.2.3`.
            let number = word.trim_start_matches("--");
            return Object::Number(
                number
                    .parse()
                    .ok()
                    .filter(|n: &f64| n.is_finite())
                    .unwrap_or(0.0),
            );
        }
        match &*word {
            "true" => Object::Bool(true),
            "false" => Object::Bool(false),
            "null" => Object::Null,
            other => Object::Do(other.to_owned()),
        }
    }

    fn name(&mut self) -> String {
        let mut out = Vec::new();
        while let Some(b) = self.peek().filter(|b| !is_edge(*b)) {
            self.at += 1;
            let hex = self.from.get(self.at..self.at + 2).filter(|_| b == b'#');
            let hex = hex.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
            out.push(hex.unwrap_or(b));
            self.at += if hex.is_some() { 2 } else { 0 };
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn text(&mut self) -> Vec<u8> {
        self.at += 1;
        let (mut out, mut open) = (Vec::new(), 1);
        while let Some(b) = self.peek() {
            self.at += 1;
            match b {
                b'(' => open += 1,
                b')' => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(next) = self.peek() else { break };
                    self.at += 1;
                    match next {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'\r' => self.at += usize::from(self.peek() == Some(b'\n')),
                        b'\n' => {}
                        b'0'..=b'7' => {
                            let mut number = u32::from(next - b'0');
                            for _ in 0..2 {
                                let Some(d @ b'0'..=b'7') = self.peek() else {
                                    break;
                                };
                                number = number * 8 + u32::from(d - b'0');
                                self.at += 1;
                            }
                            out.push(number as u8);
                        }
                        other => out.push(other),
                    }
                    continue;
                }
                _ => {}
            }
            out.push(b);
        }
        out
    }

    fn hex(&mut self) -> Vec<u8> {
        self.at += 1;
        let mut digits = Vec::new();
        while let Some(b) = self.peek() {
            self.at += 1;
            match (b as char).to_digit(16) {
                _ if b == b'>' => break,
                Some(digit) => digits.push(digit as u8),
                None => {}
            }
        }
        digits
            .chunks(2)
            .map(|p| p[0] * 16 + p.get(1).copied().unwrap_or(0))
            .collect()
    }

    fn dict(&mut self, deep: usize) -> Dict {
        let mut all = Vec::new();
        loop {
            self.spaces();
            if self.from[self.at.min(self.from.len())..].starts_with(b">>") {
                self.at += 2;
                break;
            }
            // Something is missing. What comes next is not part of this.
            let rest = &self.from[self.at.min(self.from.len())..];
            if rest.starts_with(b"endobj") || rest.starts_with(b"stream") {
                break;
            }
            let Some(one) = self.object(deep + 1) else {
                break;
            };
            all.push(one);
            refs(&mut all);
        }
        let mut out = Dict::new();
        let mut all = all.into_iter().peekable();
        while let Some(key) = all.next() {
            if let Object::Name(key) = key {
                out.insert(key, all.next().unwrap_or_default());
            }
        }
        out
    }
}

/// `12 0 R` is three words and one thing.
fn refs(all: &mut Vec<Object>) {
    if let [
        ..,
        Object::Number(number),
        Object::Number(_),
        Object::Do(word),
    ] = all.as_slice()
        && word == "R"
    {
        let number = *number as u32;
        all.truncate(all.len() - 3);
        all.push(Object::Ref(number));
    }
}

/// An open file.
pub(super) struct File<'a> {
    bytes: &'a [u8],
    objects: HashMap<u32, Object>,
    /// Where the bytes of a stream are.
    streams: HashMap<u32, (usize, usize)>,
    /// What the ends of the file say about it.
    pub about: Dict,
    unpacked: std::cell::Cell<u64>,
}

impl<'a> File<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let start = &bytes[..bytes.len().min(1024)];
        if !start.windows(5).any(|w| w == b"%PDF-") {
            return Err(Error::not_that("a PDF"));
        }
        let mut file = Self {
            bytes,
            objects: HashMap::new(),
            streams: HashMap::new(),
            about: Dict::new(),
            unpacked: std::cell::Cell::new(0),
        };
        file.search();
        if file.about.contains_key("Encrypt") {
            return Err(Error::unsupported("a PDF with a password"));
        }
        file.packed()?;
        match file.objects.is_empty() {
            true => Err(Error::damaged("there is nothing in it")),
            false => Ok(file),
        }
    }

    /// Finds everything that says `12 0 obj`.
    fn search(&mut self) {
        let mut at = 0;
        while let Some(next) = find(&self.bytes[at..], b"obj") {
            let word = at + next;
            at = word + 3;
            let before = &self.bytes[..word];
            if before.ends_with(b"end") {
                continue;
            }
            let Some(number) = number_before(before) else {
                continue;
            };
            let mut objects = Objects {
                from: self.bytes,
                at,
            };
            let Some(object) = objects.next() else {
                continue;
            };
            objects.spaces();
            at = objects.at.max(at);
            let rest = &self.bytes[at..];
            if let (Object::Dict(dict), true) = (&object, rest.starts_with(b"stream")) {
                at += 6;
                at += usize::from(self.bytes.get(at) == Some(&b'\r'));
                at += usize::from(self.bytes.get(at) == Some(&b'\n'));
                let said = match dict.get("Length") {
                    Some(Object::Number(n)) => Some(*n as usize),
                    _ => None,
                };
                // Believed only if the end is where it says.
                let real = said.and_then(|n| at.checked_add(n)).filter(|end| {
                    let near = self.bytes.get(*end..).unwrap_or_default();
                    let near = &near[..near.len().min(20)];
                    find(near, b"endstream").is_some()
                });
                let end = real.or_else(|| Some(at + find(&self.bytes[at..], b"endstream")?));
                let end = end.unwrap_or(self.bytes.len());
                self.streams.insert(number, (at, end));
                at = end;
                if is(dict, "Type", "XRef") {
                    self.about.extend(dict.clone());
                }
            } else {
                self.streams.remove(&number);
            }
            self.objects.insert(number, object);
        }
        let mut at = 0;
        while let Some(next) = find(&self.bytes[at..], b"trailer") {
            at += next + 7;
            if let Some(Object::Dict(dict)) = (Objects {
                from: self.bytes,
                at,
            })
            .next()
            {
                self.about.extend(dict);
            }
        }
    }

    /// Newer files pack many small objects into one stream.
    fn packed(&mut self) -> Result<()> {
        let is_packed = |o: &&Object| matches!(o, Object::Dict(d) if is(d, "Type", "ObjStm"));
        let mut all: Vec<u32> = self
            .objects
            .iter()
            .filter(|(_, o)| is_packed(o))
            .map(|(n, _)| *n)
            .collect();
        // Later ones are newer.
        all.sort_by_key(|n| self.streams.get(n).map(|(at, _)| *at));
        for number in all {
            let Some(bytes) = self.stream(number)? else {
                continue;
            };
            let dict = self.dict(&Object::Ref(number)).unwrap_or_default();
            let first = self.number(dict.get("First")).unwrap_or(0.0) as usize;
            let mut heads = Objects::new(bytes.get(..first).unwrap_or_default());
            while let (Some(Object::Number(n)), Some(Object::Number(at))) =
                (heads.next(), heads.next())
            {
                let mut one = Objects {
                    from: &bytes,
                    at: first.saturating_add(at as usize),
                };
                if one.at < bytes.len()
                    && let Some(object) = one.next()
                {
                    self.objects.insert(n as u32, object);
                }
            }
        }
        Ok(())
    }

    /// What something points at.
    pub fn get(&self, object: &Object) -> Object {
        let mut now = object;
        for _ in 0..20 {
            match now {
                Object::Ref(number) => match self.objects.get(number) {
                    Some(next) => now = next,
                    None => return Object::Null,
                },
                other => return other.clone(),
            }
        }
        Object::Null
    }
    pub fn dict(&self, object: &Object) -> Option<Dict> {
        match self.get(object) {
            Object::Dict(dict) => Some(dict),
            _ => None,
        }
    }
    pub fn list(&self, object: Option<&Object>) -> Vec<Object> {
        match object.map(|o| self.get(o)) {
            Some(Object::List(all)) => all,
            _ => Vec::new(),
        }
    }
    pub fn number(&self, object: Option<&Object>) -> Option<f64> {
        match self.get(object?) {
            Object::Number(n) => Some(n),
            _ => None,
        }
    }
    pub fn name(&self, object: Option<&Object>) -> Option<String> {
        match self.get(object?) {
            Object::Name(name) => Some(name),
            _ => None,
        }
    }
    /// The first object of a type.
    pub fn of_type(&self, kind: &str) -> Option<u32> {
        let mut all = self.objects.iter();
        let found = all.find(|(_, o)| matches!(o, Object::Dict(d) if is(d, "Type", kind)));
        found.map(|(number, _)| *number)
    }

    /// The bytes of a stream, unpacked. `None` if it is packed in a way that is
    /// only for pictures.
    pub fn stream(&self, number: u32) -> Result<Option<Vec<u8>>> {
        let Some((from, to)) = self.streams.get(&number) else {
            return Ok(None);
        };
        let Some(dict) = self.dict(&Object::Ref(number)) else {
            return Ok(None);
        };
        let mut bytes = self.bytes[*from..*to].to_vec();
        let filters = dict.get("Filter").or(dict.get("F"));
        let filters = match filters.map(|f| self.get(f)) {
            Some(Object::Name(one)) => vec![one],
            Some(Object::List(all)) => all.iter().filter_map(|f| self.name(Some(f))).collect(),
            _ => Vec::new(),
        };
        for filter in filters {
            bytes = match filter.as_str() {
                "FlateDecode" | "Fl" => inflate(&bytes),
                "LZWDecode" | "LZW" => lzw(&bytes),
                "ASCIIHexDecode" | "AHx" => Objects {
                    from: &[b"<", bytes.as_slice()].concat(),
                    at: 0,
                }
                .hex(),
                "ASCII85Decode" | "A85" => ascii85(&bytes),
                "Crypt" => bytes,
                _ => return Ok(None),
            };
            self.unpacked.set(self.unpacked.get() + bytes.len() as u64);
            if self.unpacked.get() > STREAMS || bytes.len() as u64 > STREAM {
                return Err(Error::too_much(Limit::Memory));
            }
        }
        Ok(Some(bytes))
    }
}

pub(super) fn is(dict: &Dict, key: &str, name: &str) -> bool {
    matches!(dict.get(key), Some(Object::Name(n)) if n == name)
}

fn find(text: &[u8], what: &[u8]) -> Option<usize> {
    // Looking for the first byte alone is many times faster.
    let mut from = 0;
    while let Some(at) = text[from..].iter().position(|b| *b == what[0]) {
        if text[from + at..].starts_with(what) {
            return Some(from + at);
        }
        from += at + 1;
    }
    None
}

/// The 12 of `12 0 `, right before a place.
fn number_before(before: &[u8]) -> Option<u32> {
    let before = before.trim_ascii_end();
    let digits = |text: &[u8]| text.iter().rev().take_while(|b| b.is_ascii_digit()).count();
    let second = digits(before);
    let rest = before[..before.len() - second].trim_ascii_end();
    let first = digits(rest);
    if second == 0 || first == 0 || first > 9 || rest.len() + second == before.len() {
        return None;
    }
    std::str::from_utf8(&rest[rest.len() - first..])
        .ok()?
        .parse()
        .ok()
}

/// A damaged stream gives what can be read before the damage.
fn inflate(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = ZlibDecoder::new(bytes)
        .take(STREAM + 1)
        .read_to_end(&mut out);
    if out.is_empty() && bytes.len() > 2 {
        let _ = DeflateDecoder::new(&bytes[2..])
            .take(STREAM + 1)
            .read_to_end(&mut out);
    }
    out
}

fn lzw(bytes: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    // Each code stands for a piece of what came out before: where, and how long.
    let mut table: Vec<(usize, usize)> = Vec::new();
    let (mut bits, mut held, mut wide) = (0_u32, 0, 9);
    let mut last: Option<(usize, usize)> = None;
    for byte in bytes {
        bits = bits << 8 | u32::from(*byte);
        held += 8;
        if held < wide {
            continue;
        }
        held -= wide;
        let code = (bits >> held & ((1 << wide) - 1)) as usize;
        let start = out.len();
        match code {
            256 => {
                table.clear();
                (wide, last) = (9, None);
                continue;
            }
            257 => break,
            0..=255 => out.push(code as u8),
            _ => {
                // The newest code may be used before it is complete.
                let piece = table.get(code - 258).copied();
                let Some((from, long)) = piece.or(last.map(|(from, long)| (from, long + 1))) else {
                    break;
                };
                for i in 0..long {
                    let b = out[from + i];
                    out.push(b);
                }
            }
        }
        if let Some((from, long)) = last {
            table.push((from, long + 1));
        }
        last = Some((start, out.len() - start));
        wide = match table.len() + 259 {
            0..=511 => 9,
            512..=1023 => 10,
            1024..=2047 => 11,
            _ => 12,
        };
        if out.len() as u64 > STREAM {
            break;
        }
    }
    out
}

fn ascii85(bytes: &[u8]) -> Vec<u8> {
    let (mut out, mut group) = (Vec::new(), Vec::new());
    for b in bytes {
        match b {
            b'z' if group.is_empty() => out.extend([0; 4]),
            b'!'..=b'u' => group.push(u32::from(b - b'!')),
            b'~' => break,
            _ => {}
        }
        if group.len() == 5 {
            four(&group, 4, &mut out);
            group.clear();
        }
    }
    if group.len() > 1 {
        let keep = group.len() - 1;
        group.resize(5, 84);
        four(&group, keep, &mut out);
    }
    out
}

fn four(group: &[u32], keep: usize, out: &mut Vec<u8>) {
    let number = group
        .iter()
        .fold(0_u32, |n, d| n.wrapping_mul(85).wrapping_add(*d));
    out.extend(&number.to_be_bytes()[..keep]);
}
