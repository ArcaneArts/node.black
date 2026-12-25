//! Values from what started a run and from earlier steps, put into later ones.
//!
//! `{start.subject}` in a text becomes that value. A text that is nothing but one
//! of these becomes the value itself, so a number stays a number and a list a
//! list. `{{` is a brace. After a bar comes what to do with it:
//! `{start.at|day}`.
//!
//! What was put in is never looked at again. So a mail with `{s1.ref}` as its
//! subject gets those letters and nothing else.

use crate::times::Clock;
use nbk_driver::*;

/// What a value can be turned into, after a bar.
pub(crate) const TURNS: &[&str] = &[
    "date", "day", "time", "moment", "short", "line", "count", "first", "last", "link",
];
/// How many letters `short` leaves.
const SHORT: usize = 200;
/// The most a text can be after everything was put in.
const LONGEST: usize = 1 << 20;

/// One part of a text.
#[derive(Debug, Clone, PartialEq)]
enum Piece {
    Text(String),
    Slot(Slot),
}

/// Something in braces.
#[derive(Debug, Clone, PartialEq)]
struct Slot {
    /// `start`, `each`, `run` or a step.
    of: String,
    path: Vec<String>,
    turns: Vec<String>,
}

/// Everything there is to put in, by name.
#[derive(Debug, Clone)]
pub(crate) struct Scope {
    pub values: Fields,
    pub clock: Clock,
    /// Whether what is put in may call or mention somebody.
    pub loud: bool,
}

fn wrong(why: impl Into<String>) -> Error {
    Error::bad_input("value", why)
}

fn read(text: &str) -> Result<Vec<Piece>> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        plain += &rest[..at];
        let brace = &rest[at..=at];
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix(brace) {
            plain += brace;
            rest = after;
            continue;
        }
        let end = rest.find('}').filter(|_| brace == "{");
        let Some(end) = end else {
            let why =
                format!("there is a {brace} without its other half. Write it twice for a brace");
            return Err(wrong(why));
        };
        let mut parts = rest[..end].split('|').map(str::trim);
        let mut path = parts
            .next()
            .unwrap_or_default()
            .split('.')
            .map(str::to_owned);
        let of = path.next().unwrap_or_default();
        let path: Vec<_> = path.collect();
        if of.is_empty() || path.iter().any(String::is_empty) {
            return Err(wrong(format!("{{{}}} is no value", &rest[..end])));
        }
        let turns: Vec<_> = parts.map(str::to_owned).collect();
        if let Some(other) = turns.iter().find(|turn| !TURNS.contains(&turn.as_str())) {
            let why = format!(
                "{other:?} is not something to do with a value. There are {}",
                TURNS.join(", ")
            );
            return Err(wrong(why));
        }
        if !plain.is_empty() {
            out.push(Piece::Text(std::mem::take(&mut plain)));
        }
        out.push(Piece::Slot(Slot { of, path, turns }));
        rest = &rest[end + 1..];
    }
    plain += rest;
    if !plain.is_empty() {
        out.push(Piece::Text(plain));
    }
    Ok(out)
}

/// Goes through every text in a value.
fn texts(value: &Value, each: &mut impl FnMut(&str) -> Result<()>) -> Result<()> {
    match value {
        Value::String(text) => each(text),
        Value::Array(all) => all.iter().try_for_each(|one| texts(one, each)),
        Value::Object(all) => all.values().try_for_each(|one| texts(one, each)),
        _ => Ok(()),
    }
}

/// Whether everything in braces is something that is known at that point.
pub(crate) fn check(value: &Value, names: &[&str]) -> Result<()> {
    texts(value, &mut |text| {
        for piece in read(text)? {
            if let Piece::Slot(slot) = piece
                && !names.contains(&slot.of.as_str())
            {
                let why = format!(
                    "{} is not known here. There is {}",
                    slot.of,
                    names.join(", ")
                );
                return Err(wrong(why));
            }
        }
        Ok(())
    })
}

/// Whether a value mentions something, such as `start.attached`.
pub(crate) fn mentions(value: &Value, of: &str, field: &str) -> bool {
    let mut found = false;
    let _ = texts(value, &mut |text| {
        found |= read(text)?.iter().any(|piece| match piece {
            Piece::Slot(slot) => slot.of == of && slot.path.first().is_some_and(|f| f == field),
            Piece::Text(_) => false,
        });
        Ok(())
    });
    found
}

/// Whether this text has something in braces, and so is not known yet.
pub(crate) fn is_open(text: &str) -> bool {
    read(text).is_ok_and(|all| all.iter().any(|piece| matches!(piece, Piece::Slot(_))))
}

impl Scope {
    /// Puts everything in.
    pub fn fill(&self, value: &Value) -> Result<Value> {
        Ok(match value {
            Value::String(text) => self.fill_text(text)?,
            Value::Array(all) => {
                let filled: Vec<_> = all
                    .iter()
                    .map(|one| self.fill(one))
                    .collect::<Result<_>>()?;
                match <[Value; 1]>::try_from(filled) {
                    // A list with nothing in it but a list is that list.
                    Ok([Value::Array(inner)]) if !all[0].is_array() => Value::Array(inner),
                    Ok(one) => Value::from(one.to_vec()),
                    Err(filled) => Value::Array(filled),
                }
            }
            Value::Object(all) => {
                let one = |(key, value): (&String, &Value)| Ok((key.clone(), self.fill(value)?));
                Value::Object(all.iter().map(one).collect::<Result<_>>()?)
            }
            other => other.clone(),
        })
    }

    fn fill_text(&self, text: &str) -> Result<Value> {
        let pieces = read(text)?;
        if let [Piece::Slot(slot)] = pieces.as_slice() {
            return Ok(self.find(slot));
        }
        let mut out = String::new();
        for piece in &pieces {
            match piece {
                Piece::Text(text) => out += text,
                Piece::Slot(slot) => out += &plain(&self.find(slot)),
            }
            if out.len() > LONGEST {
                return Err(wrong("is longer than 1 MB with everything in it"));
            }
        }
        Ok(out.into())
    }

    /// As a text, with nothing for what is not there.
    pub fn text(&self, text: &str) -> Result<String> {
        self.fill_text(text).map(|value| plain(&value))
    }

    fn find(&self, slot: &Slot) -> Value {
        let mut at = self.values.get(&slot.of).cloned().unwrap_or_default();
        for name in &slot.path {
            at = inside(at, name);
        }
        for turn in &slot.turns {
            at = self.turn(at, turn);
        }
        match self.loud {
            true => at,
            false => all_quiet(at),
        }
    }

    fn turn(&self, value: Value, turn: &str) -> Value {
        match (turn, value) {
            ("count", Value::Array(all)) => all.len().into(),
            ("count", Value::Null) => 0.into(),
            ("count", _) => 1.into(),
            ("first", Value::Array(all)) => all.into_iter().next().unwrap_or_default(),
            ("last", Value::Array(all)) => all.into_iter().next_back().unwrap_or_default(),
            ("date" | "day" | "time" | "moment", Value::Number(at)) => {
                let at = at.as_i64().and_then(|at| self.clock.said(at, turn));
                at.map_or(Value::Null, Value::from)
            }
            ("short", value) => cut(&plain(&value), SHORT).into(),
            ("line", value) => {
                let text = plain(&value);
                text.split_whitespace().collect::<Vec<_>>().join(" ").into()
            }
            // As a link that a note, a message and a comment show with its name.
            ("link", value) => match &value {
                Value::Object(it) => {
                    let of = |name: &str| it.get(name).map(plain).filter(|text| !text.is_empty());
                    match of("ref") {
                        None => plain(&value).into(),
                        Some(to) => {
                            let name = NAMES.iter().find_map(|name| of(name));
                            let name = name.unwrap_or_else(|| "this".into());
                            format!("[{}]({to})", in_a_link(&name)).into()
                        }
                    }
                }
                Value::String(to) if to.starts_with("node:") => format!("[this]({to})").into(),
                _ => value,
            },
            (_, value) => value,
        }
    }
}

/// Something nobody sees, to put where a name would begin.
const BETWEEN: char = '\u{2060}';

/// A text that came from somewhere, in which nobody is called or mentioned. Anybody
/// in the world can send a letter with `@everyone` in it. It reads the same. An `@`
/// can also be written as `&#64;`, where Markdown is read.
fn quiet(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = None;
    for (at, c) in text.char_indices() {
        out.push(c);
        let rest = &text[at + c.len_utf8()..];
        let inside = before.is_some_and(|c: char| c.is_alphanumeric() || c == '_');
        let begins = match c {
            // Not in the middle of an address.
            '@' => !inside && rest.starts_with(|c: char| !c.is_whitespace() && c != BETWEEN),
            '&' => rest.starts_with('#') || rest.starts_with("commat"),
            _ => false,
        };
        if begins {
            out.push(BETWEEN);
        }
        before = Some(c);
    }
    out
}

/// The same for every text in a value.
fn all_quiet(value: Value) -> Value {
    match value {
        Value::String(text) => quiet(&text).into(),
        Value::Array(all) => all.into_iter().map(all_quiet).collect(),
        Value::Object(all) => {
            let quiet = |(name, one)| (name, all_quiet(one));
            Value::Object(all.into_iter().map(quiet).collect())
        }
        other => other,
    }
}

/// The fields that say what something is called, the best first.
pub(crate) const NAMES: &[&str] = &["title", "subject", "name", "text", "id"];

/// Letters that would end the name of a link, or begin something else in it.
fn in_a_link(name: &str) -> String {
    let line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for c in cut(&line, 80).chars() {
        if matches!(c, '[' | ']' | '\\' | '`' | '*' | '_' | '<' | '>' | '@') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        None => text.to_owned(),
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
    }
}

/// What has a name in something. In a list, that of each thing in it.
fn inside(value: Value, name: &str) -> Value {
    match value {
        Value::Object(mut all) => all.remove(name).unwrap_or_default(),
        Value::Array(mut all) => match name.parse::<usize>() {
            Ok(n) if n < all.len() => all.swap_remove(n),
            Ok(_) => Value::Null,
            Err(_) => {
                let each = all.into_iter().map(|one| inside(one, name));
                Value::Array(each.filter(|one| !one.is_null()).collect())
            }
        },
        _ => Value::Null,
    }
}

/// How a value is written in the middle of a text.
pub(crate) fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        Value::Number(n) => n.to_string(),
        Value::Array(all) => {
            let all: Vec<_> = all
                .iter()
                .map(plain)
                .filter(|text| !text.is_empty())
                .collect();
            all.join(", ")
        }
        Value::Object(all) => {
            let name = NAMES.iter().find_map(|name| all.get(*name));
            name.or(all.get("ref")).map(plain).unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        let values = json!({
            "start": {
                "subject": "Boat {s1.ref} leaks", "at": 1_798_128_000_000_i64, "to": ["a", "b"],
                "files": [{ "name": "x.pdf" }, { "name": "y.png" }], "unread": true,
                "ref": "node:mail#message/m1",
            },
            "s1": { "ref": "node:bugs#row/r1", "title": "Leaks [badly] @everyone" },
        });
        Scope {
            values: values.as_object().cloned().unwrap_or_default(),
            clock: Clock::new("Europe/Berlin").unwrap_or_else(|e| panic!("{e}")),
            loud: true,
        }
    }

    fn filled(value: Value) -> Value {
        scope()
            .fill(&value)
            .unwrap_or_else(|e| panic!("{value}: {e}"))
    }

    #[test]
    fn values_go_where_they_are_named() {
        for (from, to) in [
            (json!("{start.subject}"), json!("Boat {s1.ref} leaks")),
            (
                json!("New: {start.subject}!"),
                json!("New: Boat {s1.ref} leaks!"),
            ),
            (json!("{start.at}"), json!(1_798_128_000_000_i64)),
            (json!("{start.at|day}"), json!("24 Dec 2026")),
            (json!("{start.at|date}"), json!("2026-12-24")),
            (json!("at {start.at|time}"), json!("at 17:00")),
            (json!("{start.files.name}"), json!(["x.pdf", "y.png"])),
            (json!("{start.files.1.name}"), json!("y.png")),
            (json!("{start.files|count} files"), json!("2 files")),
            (json!(["{start.to}"]), json!(["a", "b"])),
            (
                json!({ "a": ["{start.to|first}", 3] }),
                json!({ "a": ["a", 3] }),
            ),
            (json!("to {start.to}"), json!("to a, b")),
            (json!("{start.nothing}"), json!(null)),
            (json!("[{start.nothing}]"), json!("[]")),
            (json!("{{start.subject}}"), json!("{start.subject}")),
            (json!("{start.unread}"), json!(true)),
            (
                json!("{s1|link}"),
                json!("[Leaks \\[badly\\] \\@everyone](node:bugs#row/r1)"),
            ),
        ] {
            assert_eq!(filled(from.clone()), to, "{from}");
        }
    }

    #[test]
    fn what_is_not_known_is_refused_before_it_runs() {
        let ok = |text: &str| check(&json!({ "a": [text] }), &["start", "s1"]).is_ok();
        assert!(ok("{start.a} and {s1.b|short}") && ok("no braces") && ok("{{x}}"));
        for bad in [
            "{s2.a}",
            "{start.a",
            "}",
            "{}",
            "{start..a}",
            "{start.a|shout}",
        ] {
            assert!(!ok(bad), "{bad}");
        }
    }
}
