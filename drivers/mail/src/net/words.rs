//! The words of an IMAP answer.

use super::{Heard, Trouble};

/// One word.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Word {
    /// `FETCH`, `12`, `BODY[HEADER.FIELDS (FROM)]`. Also `NIL`.
    Atom(String),
    /// Something in quotes or sent with its length.
    Text(Vec<u8>),
    /// Something in parentheses.
    List(Vec<Word>),
}

/// A line, or something sent with its length.
pub(super) enum Piece {
    Line(Vec<u8>),
    Literal(Vec<u8>),
}

impl Word {
    pub fn text(&self) -> String {
        match self {
            Self::Atom(text) if text == "NIL" => String::new(),
            Self::Atom(text) => text.clone(),
            Self::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Self::List(_) => String::new(),
        }
    }
    pub fn number(&self) -> Option<u64> {
        match self {
            Self::Atom(text) => text.parse().ok(),
            _ => None,
        }
    }
    pub fn list(&self) -> &[Word] {
        match self {
            Self::List(all) => all,
            _ => &[],
        }
    }
    pub fn bytes(self) -> Vec<u8> {
        match self {
            Self::Text(bytes) => bytes,
            other => other.text().into_bytes(),
        }
    }
    /// What it takes up besides its letters, with everything in it.
    pub fn room(&self) -> usize {
        let inside: usize = self.list().iter().map(Self::room).sum();
        inside + size_of::<Self>() + 16
    }
    pub fn is(&self, name: &str) -> bool {
        matches!(self, Self::Atom(text) if text.eq_ignore_ascii_case(name))
    }
}

const DEEP: usize = 32;

/// Puts the words of one answer together.
pub(super) fn words(pieces: Vec<Piece>) -> Heard<Vec<Word>> {
    let odd = || Trouble::Nonsense("words in the wrong order".into());
    let mut open: Vec<Vec<Word>> = vec![Vec::new()];
    // Inside `BODY[...]`, which can hold spaces and parentheses.
    let mut section: Option<String> = None;
    for piece in pieces {
        let line = match piece {
            Piece::Literal(bytes) => {
                match &mut section {
                    Some(name) => name.push_str(&String::from_utf8_lossy(&bytes)),
                    None => open.last_mut().ok_or_else(odd)?.push(Word::Text(bytes)),
                }
                continue;
            }
            Piece::Line(line) => line,
        };
        let mut at = 0;
        while at < line.len() {
            if let Some(mut name) = section.take() {
                let end = line[at..].iter().position(|b| *b == b']');
                let Some(end) = end else {
                    name.push_str(&String::from_utf8_lossy(&line[at..]));
                    section = Some(name);
                    break;
                };
                name.push_str(&String::from_utf8_lossy(&line[at..=at + end]));
                at += end + 1;
                // What may follow is where a part starts: `<0>`.
                let rest = &line[at..];
                let rest = rest.iter().take_while(|b| !b" ()\"".contains(b)).count();
                name.push_str(&String::from_utf8_lossy(&line[at..at + rest]));
                at += rest;
                open.last_mut().ok_or_else(odd)?.push(Word::Atom(name));
                continue;
            }
            match line[at] {
                b' ' => at += 1,
                b'(' if open.len() >= DEEP => return Err(odd()),
                b'(' => {
                    open.push(Vec::new());
                    at += 1;
                }
                b')' => {
                    let done = open.pop().ok_or_else(odd)?;
                    open.last_mut().ok_or_else(odd)?.push(Word::List(done));
                    at += 1;
                }
                b'"' => {
                    let mut text = Vec::new();
                    at += 1;
                    loop {
                        match line.get(at) {
                            None => return Err(odd()),
                            Some(b'"') => break,
                            Some(b'\\') => {
                                at += 1;
                                text.push(*line.get(at).ok_or_else(odd)?);
                            }
                            Some(b) => text.push(*b),
                        }
                        at += 1;
                    }
                    at += 1;
                    open.last_mut().ok_or_else(odd)?.push(Word::Text(text));
                }
                _ => {
                    let rest = &line[at..];
                    let end = rest.iter().position(|b| b" ()\"[".contains(b));
                    let end = end.unwrap_or(rest.len());
                    let atom = String::from_utf8_lossy(&rest[..end]).into_owned();
                    at += end;
                    if line.get(at) == Some(&b'[') {
                        section = Some(atom);
                        continue;
                    }
                    open.last_mut().ok_or_else(odd)?.push(Word::Atom(atom));
                }
            }
        }
    }
    let all = open.pop().filter(|_| open.is_empty() && section.is_none());
    all.ok_or_else(odd)
}

/// The numbers in `1:3,7`, in order. At most this many.
pub(super) fn numbers(text: &str, most: usize) -> Vec<u32> {
    let mut out = Vec::new();
    for part in text.split(',') {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) else {
            continue;
        };
        let room = most.saturating_sub(out.len());
        out.extend((a.min(b)..=a.max(b)).take(room));
    }
    out
}

/// `1:3,7` for 1, 2, 3 and 7. They have to be in order.
pub(crate) fn short(numbers: &[u32]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    for i in 0..numbers.len() {
        if numbers.get(i + 1) == Some(&numbers[i].wrapping_add(1)) {
            continue;
        }
        out.push(match from == i {
            true => numbers[i].to_string(),
            false => format!("{}:{}", numbers[from], numbers[i]),
        });
        from = i + 1;
    }
    out.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Heard<Vec<Word>> {
        words(vec![Piece::Line(line.into())])
    }

    #[test]
    fn reads_what_servers_say() {
        let pieces = vec![
            Piece::Line(
                b"3 FETCH (UID 7 FLAGS (\\Seen $x) BODY[HEADER.FIELDS (\"FROM\" TO)]<0> ".into(),
            ),
            Piece::Literal(b"To: a (b\r\n".into()),
            Piece::Line(b" INTERNALDATE \"24-Dec-2026 \\\"\")".into()),
        ];
        let all = words(pieces).unwrap();
        let inside = all[2].list();
        assert_eq!(inside[1].number(), Some(7));
        assert_eq!(inside[3].list()[1].text(), "$x");
        assert_eq!(inside[4].text(), "BODY[HEADER.FIELDS (\"FROM\" TO)]<0>");
        assert_eq!(inside[5], Word::Text(b"To: a (b\r\n".into()));
        assert_eq!(inside[7].text(), "24-Dec-2026 \"");
    }

    #[test]
    fn odd_ones_are_errors() {
        for line in [
            "(",
            ")",
            "a)",
            "\"a",
            "\"a\\",
            "BODY[",
            &"(".repeat(100_000),
        ] {
            assert!(read(line).is_err(), "{line:.10}");
        }
        assert_eq!(read("").unwrap(), []);
    }

    #[test]
    fn short_sets() {
        assert_eq!(short(&[1, 2, 3, 7, 9, 10]), "1:3,7,9:10");
        assert_eq!(numbers("1:3,7,x,9:10", 99), [1, 2, 3, 7, 9, 10]);
        assert_eq!(numbers("1:4294967295", 5).len(), 5);
        assert_eq!(short(&[u32::MAX]), "4294967295");
    }
}
