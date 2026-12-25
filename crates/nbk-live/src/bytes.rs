//! A file as bytes, and the same file as text. What nobody touched comes out
//! exactly as it went in, so whatever the text cannot hold is kept beside it.
//!
//! The editor does the same in `packages/editor/src/bytes.ts`.

use crate::Change;
use serde::{Deserialize, Serialize};

/// How the letters are written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Encoding {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "utf-16le")]
    Utf16Le,
    #[serde(rename = "utf-16be")]
    Utf16Be,
    /// Every byte means something in it, so it holds whatever the others do not.
    #[serde(rename = "windows-1252")]
    Western,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum End {
    #[serde(rename = "\n")]
    Line,
    #[serde(rename = "\r\n")]
    Both,
    #[serde(rename = "\r")]
    Return,
}

impl End {
    fn text(self) -> &'static str {
        match self {
            Self::Line => "\n",
            Self::Both => "\r\n",
            Self::Return => "\r",
        }
    }
}

/// What a file has besides its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Form {
    encoding: Encoding,
    /// Whether it starts with a byte order mark.
    marked: bool,
    /// How most lines end, and new ones will.
    line_end: End,
    /// Lines that end some other way, by the place of their line break.
    odd: Vec<(usize, End)>,
}

/// Takes a file apart. Lines end in `\n` in the text, whatever they end in here.
pub fn open(bytes: &[u8]) -> (String, Form) {
    let (text, encoding, marked) = decode(bytes);
    let (text, line_end, odd) = split_ends(&text);
    let form = Form {
        encoding,
        marked,
        line_end,
        odd,
    };
    (text, form)
}

impl Form {
    /// Puts a file together again.
    pub fn save(&self, text: &str) -> Vec<u8> {
        let mut out = String::with_capacity(text.len());
        let mut odd = self.odd.iter().peekable();
        let mut at = 0;
        for char in text.chars() {
            if char == '\n' {
                while odd.next_if(|(place, _)| *place < at).is_some() {}
                let end = odd.next_if(|(place, _)| *place == at);
                out.push_str(end.map_or(self.line_end, |(_, end)| *end).text());
            } else {
                out.push(char);
            }
            at += char.len_utf16();
        }
        self.encode(&out)
    }

    /// Follows a change of the text.
    pub fn follow(&mut self, change: &Change) {
        self.odd.retain(|(at, _)| !change.touches(*at, at + 1));
        for (at, _) in &mut self.odd {
            *at = change.place(*at, true);
        }
    }

    fn encode(&self, text: &str) -> Vec<u8> {
        if self.encoding == Encoding::Western {
            let bytes: Option<Vec<u8>> = text.chars().map(western_byte).collect();
            // Something was typed that the old encoding has no byte for.
            return bytes.unwrap_or_else(|| text.as_bytes().to_vec());
        }
        let mark = if self.marked { "\u{feff}" } else { "" };
        let units = || mark.encode_utf16().chain(text.encode_utf16());
        match self.encoding {
            Encoding::Utf16Le => units().flat_map(u16::to_le_bytes).collect(),
            Encoding::Utf16Be => units().flat_map(u16::to_be_bytes).collect(),
            Encoding::Utf8 | Encoding::Western => [mark, text].concat().into_bytes(),
        }
    }
}

fn decode(bytes: &[u8]) -> (String, Encoding, bool) {
    let utf8 = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
    if let Some(text) = bytes.strip_prefix(b"\xef\xbb\xbf").and_then(utf8) {
        return (text, Encoding::Utf8, true);
    }
    let wide = |bytes: &[u8], from: fn([u8; 2]) -> u16| {
        let (pairs, rest) = bytes.as_chunks::<2>();
        let text = String::from_utf16(&pairs.iter().map(|pair| from(*pair)).collect::<Vec<_>>());
        text.ok().filter(|_| rest.is_empty())
    };
    let little = bytes.strip_prefix(b"\xff\xfe");
    if let Some(text) = little.and_then(|bytes| wide(bytes, u16::from_le_bytes)) {
        return (text, Encoding::Utf16Le, true);
    }
    let big = bytes.strip_prefix(b"\xfe\xff");
    if let Some(text) = big.and_then(|bytes| wide(bytes, u16::from_be_bytes)) {
        return (text, Encoding::Utf16Be, true);
    }
    match utf8(bytes) {
        Some(text) => (text, Encoding::Utf8, false),
        None => {
            let text = bytes.iter().map(|byte| western_char(*byte)).collect();
            (text, Encoding::Western, false)
        }
    }
}

/// What the bytes from 0x80 to 0x9f mean on old Windows computers. The rest are
/// the letters with the same number.
const WESTERN: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn western_char(byte: u8) -> char {
    match byte {
        0x80..=0x9f => WESTERN[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

fn western_byte(char: char) -> Option<u8> {
    if let Some(at) = WESTERN.iter().position(|one| *one == char) {
        return u8::try_from(0x80 + at).ok();
    }
    let byte = u8::try_from(u32::from(char)).ok()?;
    (!(0x80..=0x9f).contains(&byte)).then_some(byte)
}

fn split_ends(source: &str) -> (String, End, Vec<(usize, End)>) {
    let mut text = String::with_capacity(source.len());
    let mut all = Vec::new();
    let mut at = 0;
    let mut chars = source.chars().peekable();
    while let Some(char) = chars.next() {
        let end = match char {
            '\r' if chars.next_if_eq(&'\n').is_some() => Some(End::Both),
            '\r' => Some(End::Return),
            '\n' => Some(End::Line),
            _ => None,
        };
        text.push(if end.is_some() { '\n' } else { char });
        all.extend(end.map(|end| (at, end)));
        at += char.len_utf16();
    }
    let many = |end| all.iter().filter(|(_, one)| *one == end).count();
    let (line, both, back) = (many(End::Line), many(End::Both), many(End::Return));
    let most = if both + back == 0 {
        End::Line
    } else if both >= line && both >= back {
        End::Both
    } else if line >= back {
        End::Line
    } else {
        End::Return
    };
    all.retain(|(_, end)| *end != most);
    (text, most, all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(bytes: &[u8]) -> (String, Form) {
        let (text, form) = open(bytes);
        assert_eq!(form.save(&text), bytes, "{text:?} {form:?}");
        (text, form)
    }

    #[test]
    fn every_kind_of_file_comes_out_as_it_went_in() {
        assert_eq!(same(b"a\nb").1.line_end, End::Line);
        assert_eq!(same(b"a\r\nb\r\nc\n").1.line_end, End::Both);
        assert_eq!(same(b"a\rb\r").1.line_end, End::Return);
        assert!(same("\u{feff}a\n".as_bytes()).1.marked);
        assert_eq!(same(b"\xff\xfea\0\r\0\n\0").0, "a\n");
        assert_eq!(same(b"\xfe\xff\0a").0, "a");
        assert_eq!(same(b"caf\xe9 \x80").0, "café €");
        same(b"");
        same(b"\xff\xfea");
        // Every byte, on its own and after each of the marks.
        for byte in 0..=255 {
            for start in [
                &b""[..],
                b"\xef\xbb\xbf",
                b"\xff\xfe",
                b"\xfe\xff",
                b"\r",
                b"a\r\n",
            ] {
                same(&[start, &[byte]].concat());
                same(&[start, &[byte, b'\n', byte]].concat());
            }
        }
    }

    #[test]
    fn odd_line_ends_move_with_the_text() {
        let (text, mut form) = open("one\r\ntwo\r\n👍\nfour\r\n".as_bytes());
        let change = Change::replace(crate::length(&text), 0, 3, "zero\n1");
        form.follow(&change);
        let text = change.apply(&text).unwrap();
        assert_eq!(
            form.save(&text),
            "zero\r\n1\r\ntwo\r\n👍\nfour\r\n".as_bytes()
        );
        let at = text.encode_utf16().count() - 6;
        let gone = Change::replace(crate::length(&text), at, at + 1, "");
        form.follow(&gone);
        assert_eq!(form.odd, []);
    }

    #[test]
    fn an_old_encoding_is_given_up_only_when_a_new_letter_needs_it() {
        let (_, form) = open(b"\xe9");
        assert_eq!(form.save("éx"), b"\xe9x");
        assert_eq!(form.save("é😀"), "é😀".as_bytes());
    }
}
