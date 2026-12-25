//! TOML. The parser is the one that `cargo` uses. It says what stands where, and
//! this puts the tables together.

use crate::commas::{self, Notes};
use crate::{Broken, Key, New, Put, Style, Value, What, inside};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use toml_parser::decoder::{Encoding, ScalarKind};
use toml_parser::parser::{Event, EventKind, RecursionGuard, parse_document};
use toml_parser::{ParseError, Raw, Source};

/// Deeper than anybody writes lists into each other.
const DEEP: u32 = 200;

/// Who made a table, which decides what may still be added to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Made {
    /// `[a.b]` makes `a`, and `[a]` can still come.
    Passing,
    /// By its own line.
    Itself,
    /// `a.b = 1` makes `a`.
    Dotted,
    /// It is a value, and nothing can be added.
    Value,
    /// `[[a]]`.
    Many,
}

struct Node {
    value: Value,
    made: Made,
    inside: Vec<usize>,
    names: HashMap<String, usize>,
}

struct Tree<'t> {
    text: &'t str,
    all: Vec<Node>,
}

type Read<T> = Result<T, Broken>;

impl Tree<'_> {
    fn add(&mut self, parent: usize, key: Key, what: What, made: Made, at: usize) -> usize {
        let new = self.all.len();
        if new > 0 {
            if let Key::Name(name) = &key {
                self.all[parent].names.insert(name.clone(), new);
            }
            self.all[parent].inside.push(new);
        }
        let value = Value {
            parent,
            key,
            nth: 0,
            what,
            at,
            place: at..at,
            text: String::new(),
            next: 0,
            locked: None,
            shared: false,
            style: Style::Bare,
            flow: false,
        };
        self.all.push(Node {
            value,
            made,
            inside: Vec::new(),
            names: HashMap::new(),
        });
        new
    }

    /// Goes into a table on the way to another.
    fn pass(&mut self, from: usize, (name, at): &(String, usize), made: Made) -> Read<usize> {
        let Some(&found) = self.all[from].names.get(name) else {
            return Ok(self.add(from, Key::Name(name.clone()), What::Group, made, *at));
        };
        let node = &self.all[found];
        let fine = match (node.made, made) {
            (Made::Value, _) | (Made::Many, Made::Dotted) => false,
            // `a.b = 1` cannot reach into a table that has a line of its own.
            (is, Made::Dotted) => is == Made::Dotted,
            _ => true,
        };
        match (fine, node.made) {
            (false, _) => Err(self.twice(*at)),
            (true, Made::Many) => Ok(node.inside.last().copied().unwrap_or(found)),
            (true, _) => Ok(found),
        }
    }

    fn twice(&self, at: usize) -> Broken {
        Broken::new(self.text, at, "this name is there already")
    }

    /// Goes to where a line like `[a.b]` leads.
    fn table(&mut self, names: &[(String, usize)], many: bool, at: usize) -> Read<usize> {
        let Some((last, way)) = names.split_last() else {
            return Err(Broken::new(self.text, at, "a name is missing"));
        };
        let mut now = 0;
        for name in way {
            now = self.pass(now, name, Made::Passing)?;
        }
        let key = Key::Name(last.0.clone());
        let found = self.all[now].names.get(&last.0).copied();
        match (found, many) {
            (None, false) => Ok(self.add(now, key, What::Group, Made::Itself, at)),
            (Some(found), false) if self.all[found].made == Made::Passing => {
                self.all[found].made = Made::Itself;
                self.all[found].value.at = at;
                Ok(found)
            }
            (_, false) => Err(self.twice(last.1)),
            (Some(found), true) if self.all[found].made != Made::Many => Err(self.twice(last.1)),
            (found, true) => {
                let list = match found {
                    Some(found) => found,
                    None => self.add(now, key, What::List, Made::Many, at),
                };
                let place = Key::At(self.all[list].inside.len());
                Ok(self.add(list, place, What::Group, Made::Itself, at))
            }
        }
    }

    /// One after the other, with what is in one right behind it.
    fn flat(self) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::with_capacity(self.all.len());
        let mut to_do = vec![(0, 0, false)];
        while let Some((node, parent, done)) = to_do.pop() {
            if done {
                out[parent].next = out.len();
                continue;
            }
            let at = out.len();
            let mut value = self.all[node].value.clone();
            value.parent = parent;
            out.push(value);
            to_do.push((node, at, true));
            to_do.extend(
                self.all[node]
                    .inside
                    .iter()
                    .rev()
                    .map(|one| (*one, at, false)),
            );
        }
        out
    }
}

/// Reads a whole file.
pub fn read(text: &str) -> Read<Vec<Value>> {
    let source = Source::new(text);
    let tokens = source.lex().into_vec();
    let mut events: Vec<Event> = Vec::new();
    let mut errors: Vec<ParseError> = Vec::new();
    {
        let mut take = |event: Event| events.push(event);
        parse_document(
            &tokens,
            &mut RecursionGuard::new(&mut take, DEEP),
            &mut errors,
        );
    }
    let mut tree = Tree {
        text,
        all: Vec::new(),
    };
    let root = tree.add(0, Key::At(0), What::Group, Made::Itself, 0);
    // The table that lines go into, and the lists and tables open in a value.
    let mut table = root;
    let mut open: Vec<usize> = Vec::new();
    let mut names: Vec<(String, usize)> = Vec::new();
    let mut head = 0;
    // What is wrong in the letters comes before what is wrong with a table.
    let mut wrong: Option<Broken> = None;
    for event in &events {
        let place = event.span().start()..event.span().end();
        let raw = source
            .get(event.span())
            .map(|raw| Raw::new_unchecked(raw.as_str(), event.encoding(), event.span()));
        let step = (|| -> Read<()> {
            match event.kind() {
                EventKind::StdTableOpen | EventKind::ArrayTableOpen => {
                    names.clear();
                    head = place.start;
                }
                EventKind::StdTableClose | EventKind::ArrayTableClose => {
                    let many = event.kind() == EventKind::ArrayTableClose;
                    table = tree.table(&std::mem::take(&mut names), many, head)?;
                }
                EventKind::SimpleKey => {
                    let mut name = Cow::Borrowed("");
                    if let Some(raw) = raw {
                        raw.decode_key(&mut name, &mut errors);
                    }
                    names.push((name.into_owned(), place.start));
                }
                EventKind::InlineTableOpen | EventKind::ArrayOpen | EventKind::Scalar => {
                    let into = open.last().copied().unwrap_or(table);
                    let (into, key, at) = match std::mem::take(&mut names).split_last() {
                        Some((last, way)) => {
                            let mut now = into;
                            for name in way {
                                now = tree.pass(now, name, Made::Dotted)?;
                            }
                            if tree.all[now].names.contains_key(&last.0) {
                                return Err(tree.twice(last.1));
                            }
                            let at = way.first().map_or(last.1, |first| first.1);
                            (now, Key::Name(last.0.clone()), at)
                        }
                        None => (into, Key::At(tree.all[into].inside.len()), place.start),
                    };
                    let what = match event.kind() {
                        EventKind::InlineTableOpen => What::Group,
                        EventKind::ArrayOpen => What::List,
                        _ => What::Text,
                    };
                    let new = tree.add(into, key, what, Made::Value, at);
                    tree.all[new].value.place = place.clone();
                    if event.kind() != EventKind::Scalar {
                        tree.all[new].value.style = Style::Closed;
                        open.push(new);
                        return Ok(());
                    }
                    let mut said = Cow::Borrowed("");
                    let kind = raw.map(|raw| raw.decode_scalar(&mut said, &mut errors));
                    let value = &mut tree.all[new].value;
                    value.what = kind.map_or(What::Text, what_of);
                    value.style = style_of(event.encoding());
                    value.text = match value.what {
                        What::Text => said.into_owned(),
                        _ => text[place.clone()].to_owned(),
                    };
                }
                EventKind::InlineTableClose | EventKind::ArrayClose => {
                    if let Some(closed) = open.pop() {
                        tree.all[closed].value.place.end = place.end;
                    }
                }
                _ => {}
            }
            Ok(())
        })();
        if let Err(e) = step {
            wrong = Some(e);
            break;
        }
    }
    let first = |error: &ParseError| {
        let spot = error.unexpected().or(error.context());
        spot.map_or(0, |span| span.start())
    };
    let error = errors.iter().min_by_key(|error| first(error));
    let error = error.map(|error| Broken::new(text, first(error), plain(error)));
    match (error, wrong) {
        (Some(a), Some(b)) => Err(if a.at <= b.at { a } else { b }),
        (Some(one), None) | (None, Some(one)) => Err(one),
        (None, None) => Ok(tree.flat()),
    }
}

/// What the parser says, with what it wanted to see.
fn plain(error: &ParseError) -> String {
    use toml_parser::Expected;
    let wanted: Vec<String> = error
        .expected()
        .unwrap_or_default()
        .iter()
        .map(|one| match one {
            Expected::Literal("\n") => "a new line".to_owned(),
            Expected::Literal(sign) => (*sign).to_owned(),
            Expected::Description(what) => (*what).to_owned(),
            _ => "something else".to_owned(),
        })
        .collect();
    match wanted.as_slice() {
        [] => error.description().to_owned(),
        all => format!("{}. It should be {}", error.description(), all.join(" or ")),
    }
}

fn what_of(kind: ScalarKind) -> What {
    match kind {
        ScalarKind::String => What::Text,
        ScalarKind::Boolean(_) => What::Bool,
        ScalarKind::DateTime => What::Date,
        ScalarKind::Float | ScalarKind::Integer(_) => What::Number,
    }
}

fn style_of(encoding: Option<Encoding>) -> Style {
    match encoding {
        None => Style::Bare,
        Some(Encoding::LiteralString) => Style::Quoted('\''),
        Some(Encoding::BasicString) => Style::Quoted('"'),
        Some(Encoding::MlLiteralString) => Style::Long('\''),
        Some(Encoding::MlBasicString) => Style::Long('"'),
    }
}

/// What a word without quotes is, if it is anything.
pub fn kind(word: &str) -> Option<What> {
    let line = format!("a = {word}\n");
    let values = read(&line).ok()?;
    let one = values
        .get(1)
        .filter(|one| values.len() == 2 && one.text == word)?;
    Some(one.what).filter(|what| *what != What::Text)
}

/// A text in double quotes. `long` is over several lines.
fn double(text: &str, long: bool) -> String {
    let mut out = String::new();
    let mut quotes = 0;
    for c in text.chars() {
        quotes = if c == '"' { quotes + 1 } else { 0 };
        match c {
            '"' if long && quotes < 3 => out.push('"'),
            '"' | '\\' => {
                out.extend(['\\', c]);
                quotes = 0;
            }
            '\n' if long => out.push('\n'),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    // One at the end would belong to the three that close it.
    if long && quotes > 0 {
        out.truncate(out.len() - 1);
        out.push_str("\\\"");
    }
    out
}

fn codes(text: &str, new: &New, old: Option<&Value>) -> Vec<String> {
    let new = match new {
        New::Written(code) => return vec![code.clone()],
        New::Text(new) => new,
        _ => return Vec::new(),
    };
    let literal = !new.chars().any(|c| c.is_control() && c != '\t');
    let style = old.map_or(Style::Bare, |old| old.style);
    // A line break right after the quotes does not count, and looks nicer.
    let begins = match old {
        Some(old) if text[old.place.clone()].get(3..4) == Some("\n") || new.starts_with('\n') => {
            "\n"
        }
        _ => "",
    };
    let mut out = Vec::new();
    match style {
        Style::Quoted('\'') if literal && !new.contains('\'') => out.push(format!("'{new}'")),
        Style::Long('\'') if !new.contains("'''") && !new.ends_with('\'') => {
            out.push(format!("'''{begins}{new}'''"));
        }
        Style::Long(_) => {}
        _ => out.push(format!("\"{}\"", double(new, false))),
    }
    if matches!(style, Style::Long(_)) {
        out.push(format!("\"\"\"{begins}{}\"\"\"", double(new, true)));
    }
    out.push(format!("\"{}\"", double(new, false)));
    out
}

/// How a new value could be written in the place of one.
pub fn ways(text: &str, old: &Value, new: &New) -> Vec<String> {
    codes(text, new, Some(old))
}

/// How a new value could be added to a list.
pub fn add(text: &str, values: &[Value], list: usize, new: &New) -> Vec<Vec<Put>> {
    let last = inside(values, list).last().map(|last| &values[last]);
    let codes = codes(text, new, last);
    codes
        .iter()
        .flat_map(|code| commas::add(text, values, list, code, Notes::Hash))
        .collect()
}
