//! The words of an IMAP command.

/// One word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Word {
    /// `UID`, `1:*`, `BODY.PEEK[HEADER.FIELDS (FROM)]`.
    Atom(String),
    /// Something in quotes, or sent with its length first.
    Text(Vec<u8>),
    /// Something in parentheses.
    List(Vec<Word>),
}

impl Word {
    pub fn text(&self) -> String {
        match self {
            Self::Atom(text) => text.clone(),
            Self::Text(bytes) => String::from_utf8_lossy(bytes).into_owned(),
            Self::List(_) => String::new(),
        }
    }
    pub fn upper(&self) -> String {
        self.text().to_uppercase()
    }
    pub fn list(&self) -> &[Word] {
        match self {
            Self::List(all) => all,
            _ => std::slice::from_ref(self),
        }
    }
}

/// What a client sent: lines, with literals between them.
pub(crate) enum Piece {
    Line(Vec<u8>),
    Literal(Vec<u8>),
}

/// Puts the words together. `None` if the parentheses do not match.
pub(crate) fn words(pieces: Vec<Piece>) -> Option<Vec<Word>> {
    let mut open: Vec<Vec<Word>> = vec![Vec::new()];
    for piece in pieces {
        let line = match piece {
            Piece::Literal(bytes) => {
                open.last_mut()?.push(Word::Text(bytes));
                continue;
            }
            Piece::Line(line) => line,
        };
        let mut at = 0;
        while at < line.len() {
            match line[at] {
                b' ' => at += 1,
                b'(' => {
                    open.push(Vec::new());
                    at += 1;
                }
                b')' => {
                    let done = open.pop()?;
                    open.last_mut()?.push(Word::List(done));
                    at += 1;
                }
                b'"' => {
                    let mut text = Vec::new();
                    at += 1;
                    while *line.get(at)? != b'"' {
                        at += usize::from(line[at] == b'\\');
                        text.push(*line.get(at)?);
                        at += 1;
                    }
                    at += 1;
                    open.last_mut()?.push(Word::Text(text));
                }
                _ => {
                    let start = at;
                    let mut deep = 0;
                    while let Some(b) = line.get(at) {
                        match b {
                            b'[' => deep += 1,
                            b']' => deep -= 1,
                            b' ' | b'(' | b')' if deep <= 0 => break,
                            _ => {}
                        }
                        at += 1;
                    }
                    let atom = String::from_utf8_lossy(&line[start..at]).into_owned();
                    open.last_mut()?.push(Word::Atom(atom));
                }
            }
        }
    }
    let all = open.pop()?;
    open.is_empty().then_some(all)
}

/// Whether a number is in a set such as `1:5,9,20:*`. `last` is what `*` means.
pub(crate) fn in_set(set: &str, n: u32, last: u32) -> bool {
    let number = |text: &str| match text {
        "*" => Some(last),
        text => text.parse::<u32>().ok(),
    };
    set.split(',').any(|part| {
        let (a, b) = part.split_once(':').unwrap_or((part, part));
        let (Some(a), Some(b)) = (number(a), number(b)) else {
            return false;
        };
        (a.min(b)..=a.max(b)).contains(&n)
    })
}

/// `1:3,7` for 1, 2, 3 and 7.
pub(crate) fn short(numbers: &[u32]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut from = 0;
    for i in 0..numbers.len() {
        if numbers.get(i + 1) == Some(&(numbers[i] + 1)) {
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
