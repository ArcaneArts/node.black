//! Lists with brackets and commas. JSON, YAML and TOML all have them, and they
//! only differ in how a comment looks.

use crate::{Put, Value, inside};

/// How comments look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notes {
    /// `// to the end of the line`, and `/* from here to there */`.
    Slashes,
    /// `# to the end of the line`.
    Hash,
}

impl Notes {
    /// Goes past space and comments. An error is where a comment without an end
    /// begins.
    pub fn skip(self, text: &str, mut at: usize) -> Result<usize, usize> {
        loop {
            let rest = &text[at..];
            let more = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            at += rest.len() - more.len();
            let line = match self {
                Self::Slashes => more.starts_with("//"),
                Self::Hash => more.starts_with('#'),
            };
            if line {
                at += more.find('\n').unwrap_or(more.len());
            } else if self == Self::Slashes && more.starts_with("/*") {
                at += more[2..].find("*/").ok_or(at)? + 4;
            } else {
                return Ok(at);
            }
        }
    }

    fn is_blank(self, text: &str) -> bool {
        self.skip(text, 0) == Ok(text.len())
    }
}

/// Where the line of a place ends, before its line break.
pub fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |more| at + more)
}

/// Where the line of a place begins.
pub fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |before| before + 1)
}

/// What is before something on its line, if that is only space.
pub fn indent(text: &str, at: usize) -> Option<&str> {
    let before = &text[line_start(text, at)..at];
    before
        .chars()
        .all(|c| c == ' ' || c == '\t')
        .then_some(before)
}

/// The comma after an item, if there is one.
fn comma(text: &str, after: usize, end: usize, notes: Notes) -> Option<usize> {
    let at = notes.skip(text, after).ok()?;
    (at < end && text[at..].starts_with(',')).then_some(at)
}

/// How a value could be added at the end of a list.
pub fn add(text: &str, values: &[Value], list: usize, code: &str, notes: Notes) -> Vec<Vec<Put>> {
    let place = &values[list].place;
    let end = place.end - 1;
    let items: Vec<&Value> = inside(values, list).map(|at| &values[at]).collect();
    let Some(last) = items.last() else {
        let from = place.start + 1;
        let space = &text[from..end];
        let gone = if space.trim().is_empty() {
            from..end
        } else {
            from..from
        };
        return vec![vec![Put::new(gone, code)]];
    };
    let to = last.place.end;
    let after = comma(text, to, end, notes);
    let rest = after.map_or(to, |at| at + 1);
    let own_line =
        indent(text, last.place.start).filter(|_| last.place.start > line_start(text, place.start));
    let own_line = own_line.filter(|_| line_start(text, last.place.start) > place.start);
    let Some(indent) = own_line else {
        let before = items.len().checked_sub(2).map(|at| items[at].place.end);
        let space = match before {
            Some(before) => {
                let gap = &text[before..last.place.start];
                gap.rsplit(',')
                    .next()
                    .filter(|gap| gap.chars().all(|c| c == ' '))
                    .unwrap_or(" ")
            }
            // A file without any space after a comma was packed by a program.
            None if text.contains(", ") || text.contains(": ") || !text.contains(',') => " ",
            None => "",
        };
        return vec![vec![match after {
            Some(at) => Put::new(at + 1..at + 1, format!("{space}{code},")),
            None => Put::new(to..to, format!(",{space}{code}")),
        }]];
    };
    // Below a comment that is about the last one.
    let below = line_end(text, rest);
    let is_note = below <= end && notes.is_blank(&text[rest..below]);
    let at = if is_note { below } else { rest };
    vec![vec![match after {
        Some(_) => Put::new(at..at, format!("\n{indent}{code},")),
        None if at == to => Put::new(to..to, format!(",\n{indent}{code}")),
        None => {
            return vec![vec![
                Put::new(to..to, ","),
                Put::new(at..at, format!("\n{indent}{code}")),
            ]];
        }
    }]]
}

/// How a value could be taken out of its list.
pub fn take(text: &str, values: &[Value], value: usize, notes: Notes) -> Vec<Vec<Put>> {
    let list = values[value].parent;
    let end = values[list].place.end - 1;
    let items: Vec<usize> = inside(values, list).collect();
    let Some(spot) = items.iter().position(|at| *at == value) else {
        return Vec::new();
    };
    let place = &values[value].place;
    let after = comma(text, place.end, end, notes);
    let rest = after.map_or(place.end, |at| at + 1);
    if items.len() == 1 {
        let from = values[list].place.start + 1;
        let empty = text[from..place.start].trim().is_empty() && text[rest..end].trim().is_empty();
        return vec![vec![if empty {
            Put::new(from..end, "")
        } else {
            Put::new(place.start..rest, "")
        }]];
    }
    let before = spot.checked_sub(1).map(|at| values[items[at]].place.end);
    // The comma of the one before, if this was the last and has none.
    let theirs = before
        .filter(|_| after.is_none())
        .and_then(|at| comma(text, at, end, notes));
    let theirs = theirs.map(|at| Put::new(at..at + 1, ""));
    let below = line_end(text, rest);
    let alone = line_start(text, place.start) > values[list].place.start
        && indent(text, place.start).is_some()
        && below < end
        && notes.is_blank(&text[rest..below]);
    if alone {
        // With what is said about it behind it.
        let line = Put::new(line_start(text, place.start)..below + 1, "");
        return vec![theirs.into_iter().chain([line]).collect()];
    }
    let next = items.get(spot + 1).map(|at| values[*at].place.start);
    let blank = |from: usize, to: usize| text[from..to].chars().all(|c| c == ' ' || c == '\t');
    vec![match (next, before) {
        (Some(next), _) if blank(rest, next) => vec![Put::new(place.start..next, "")],
        (Some(_), _) => vec![Put::new(place.start..rest, "")],
        (None, Some(before)) => {
            // `1, 2` without the 2 has no comma, and `1, 2,` keeps one.
            let from = comma(text, before, end, notes).unwrap_or(before);
            let from = if after.is_some() { from + 1 } else { from };
            if text[from..place.start]
                .trim_start_matches(',')
                .trim()
                .is_empty()
            {
                vec![Put::new(from..rest, "")]
            } else {
                theirs
                    .into_iter()
                    .chain([Put::new(place.start..rest, "")])
                    .collect()
            }
        }
        (None, None) => Vec::new(),
    }]
}
