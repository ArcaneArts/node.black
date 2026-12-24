use super::{Component, Components, Param, Problem, Property, clean_name};
use crate::{Error, Limit, Result, text};

/// Real files go three deep.
const DEEPEST: usize = 50;
/// After this many we stop counting what is wrong.
const PROBLEMS: usize = 100;

/// Reads every component in a file. `what` is what to call it when it is
/// something else.
pub(crate) fn read(file: &[u8], what: &str) -> Result<Components> {
    let whole = unfold(file);
    let mut out = Components::default();
    let mut open: Vec<Component> = Vec::new();
    for line in &whole {
        let text = line.text.as_str();
        let mut problem = |why: &str| {
            if out.problems.len() < PROBLEMS {
                out.problems.push(Problem {
                    line: line.number,
                    why: why.into(),
                });
            }
        };
        if text.trim().is_empty() {
            continue;
        }
        match (property(text), open.last_mut()) {
            (Some(p), _) if p.name == "BEGIN" => {
                if open.len() == DEEPEST {
                    return Err(Error::too_much(Limit::Nesting));
                }
                open.push(Component::new(p.value.trim()));
            }
            (Some(p), _) if p.name == "END" => {
                let name = p.value.trim();
                let Some(at) = open.iter().rposition(|c| c.name.eq_ignore_ascii_case(name)) else {
                    problem("ends something that never began");
                    continue;
                };
                if at + 1 != open.len() {
                    problem("ends something while there is more open inside it");
                }
                while open.len() > at {
                    close(&mut open, &mut out.components);
                }
            }
            (Some(p), Some(inside)) => inside.properties.push(p),
            (None, Some(inside)) => match inside.properties.last_mut() {
                // Some programs forget to mark the later lines of a long text.
                Some(before) => {
                    problem("has no name, so it was added to the line before it");
                    if before.param("ENCODING").is_none() {
                        before.value.push_str("\\n");
                    }
                    before.value.push_str(text);
                }
                None => problem("has no name"),
            },
            (_, None) => problem("stands outside everything"),
        }
    }
    out.cut = !open.is_empty();
    while !open.is_empty() {
        close(&mut open, &mut out.components);
    }
    match out.components.is_empty() {
        true => Err(Error::not_that(what)),
        false => Ok(out),
    }
}

fn close(open: &mut Vec<Component>, top: &mut Vec<Component>) {
    if let Some(done) = open.pop() {
        match open.last_mut() {
            Some(outer) => outer.components.push(done),
            None => top.push(done),
        }
    }
}

struct Line {
    number: usize,
    text: String,
}

/// Puts folded lines back together. This happens before the bytes become text,
/// because a line may be folded in the middle of a letter.
fn unfold(file: &[u8]) -> Vec<Line> {
    let wide = matches!(
        file,
        [0xff, 0xfe, ..] | [0xfe, 0xff, ..] | [0, _, ..] | [_, 0, ..]
    );
    let decoded = wide.then(|| text::decode(file).text.into_bytes());
    let file = decoded.as_deref().unwrap_or(file);
    let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file);

    let (mut joined, mut starts) = (Vec::with_capacity(file.len()), Vec::new());
    let (mut soft, mut line_start, mut quoted) = (false, 0, None);
    for (number, line) in physical(file).enumerate() {
        let folded = line.first().is_some_and(|b| matches!(b, b' ' | b'\t'));
        if number > 0 && (folded || soft) {
            joined.extend_from_slice(&line[usize::from(folded)..]);
        } else {
            if number > 0 {
                joined.push(b'\n');
            }
            (line_start, quoted) = (joined.len(), None);
            starts.push(number + 1);
            joined.extend_from_slice(line);
        }
        // `=` at the end of a line joins the next one, in old contact files.
        soft = joined.ends_with(b"=")
            && *quoted.get_or_insert_with(|| says_quoted(&joined[line_start..]));
        if soft {
            joined.pop();
        }
    }
    let text = text::decode(&joined).text;
    let lines = text.split('\n').zip(starts);
    lines
        .map(|(text, number)| Line {
            number,
            text: text.to_owned(),
        })
        .collect()
}

/// Lines as they stand in the file, whichever way they end.
fn physical(file: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = Some(file);
    std::iter::from_fn(move || {
        let now = rest?;
        let Some(end) = now.iter().position(|b| matches!(b, b'\n' | b'\r')) else {
            rest = None;
            return Some(now);
        };
        let two = now[end..].starts_with(b"\r\n");
        rest = Some(&now[end + 1 + usize::from(two)..]);
        Some(&now[..end])
    })
}

fn says_quoted(line: &[u8]) -> bool {
    let start = line.split(|b| *b == b':').next().unwrap_or_default();
    let word = b"QUOTED-PRINTABLE";
    start
        .windows(word.len())
        .any(|w| w.eq_ignore_ascii_case(word))
}

/// `group.NAME;PARAM=value;OTHER="quoted":the value`
fn property(line: &str) -> Option<Property> {
    // A quote that is never closed is an ordinary character.
    let head = head(line, true).or_else(|| head(line, false))?;
    let mut pieces = head.into_iter();
    let (value_at, name) = pieces.next()?;
    let (group, name) = match name.rsplit_once('.') {
        Some((group, name)) => (Some(clean_name(group)), name),
        None => (None, name),
    };
    if name.is_empty() || clean_name(name) != name {
        return None;
    }
    Some(Property {
        group: group.filter(|g| !g.is_empty()),
        name: name.to_ascii_uppercase(),
        params: pieces.filter_map(|(_, p)| param(p)).collect(),
        value: line[value_at..].to_owned(),
    })
}

/// The name and the parameters, each with the place where the value starts.
fn head(line: &str, quotes: bool) -> Option<Vec<(usize, &str)>> {
    let (mut pieces, mut from, mut quoted) = (Vec::new(), 0, false);
    for (i, b) in line.bytes().enumerate() {
        match b {
            b'"' if quotes => quoted = !quoted,
            b';' if !quoted => {
                pieces.push(&line[from..i]);
                from = i + 1;
            }
            b':' if !quoted => {
                pieces.push(&line[from..i]);
                return Some(pieces.into_iter().map(|p| (i + 1, p)).collect());
            }
            _ => {}
        }
    }
    None
}

fn param(text: &str) -> Option<Param> {
    let Some((name, value)) = text.split_once('=') else {
        // Old contact files write `TEL;HOME;VOICE:`.
        let word = text.trim().to_ascii_uppercase();
        let name = match word.as_str() {
            "" => return None,
            "QUOTED-PRINTABLE" | "BASE64" | "8BIT" | "7BIT" => "ENCODING",
            "URL" | "INLINE" | "CONTENT-ID" | "CID" => "VALUE",
            _ => "TYPE",
        };
        return Some(Param {
            name: name.into(),
            values: vec![word],
        });
    };
    let name = clean_name(name).to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let (mut values, mut now, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('"', _) => quoted = !quoted,
            (',', _) if !quoted => values.push(std::mem::take(&mut now)),
            ('^', Some(code @ ('n' | '\'' | '^'))) => {
                now.push(match code {
                    'n' => '\n',
                    '\'' => '"',
                    _ => '^',
                });
                chars.next();
            }
            (c, _) => now.push(c),
        }
    }
    values.push(now);
    Some(Param { name, values })
}
