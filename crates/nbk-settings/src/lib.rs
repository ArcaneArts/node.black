//! Files with settings in them: JSON, YAML, TOML, `.properties`, INI and XML.
//!
//! [`File::read`] lists every value with its place in the text. [`File::set`],
//! [`File::add`] and [`File::take`] answer with the few letters to put somewhere
//! else, and never with a new file. So comments, order, blank lines, quotes and
//! whatever this does not know stay as somebody wrote them.
//!
//! **Before a change is given out, the file with it is read again and compared.**
//! If any other value would become something else, or the new one would not be
//! read as what was asked for, it is [`Refused`] and nothing happens.
//!
//! The text has `\n` at the end of its lines and no mark at its start. Whoever
//! has the bytes puts the rest back, as the editor and `nbk-live` do.
//!
//! The server and the browser both run this code. In the browser it is
//! WebAssembly, see `packages/settings`.

mod commas;
mod ini;
mod json;
mod path;
mod properties;
mod toml;
mod words;
mod xml;
mod yaml;

use std::fmt;
use std::ops::Range;

/// How a file is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// JSON. Comments and a comma after the last item are fine, because many
    /// programs write `.json` files with them.
    Json,
    /// JSON for people, with keys and texts in single quotes or in none.
    Json5,
    /// YAML 1.2, with an eye on what older readers make of a word.
    Yaml,
    /// TOML 1.0, and what 1.1 adds.
    Toml,
    /// What Java programs read.
    Properties,
    /// Sections and keys. Every program reads these a little differently.
    Ini,
    /// XML 1.0.
    Xml,
}

impl Format {
    /// By the ending of a file's name.
    pub fn of(name: &str) -> Option<Self> {
        let (start, ending) = name.rsplit_once('.')?;
        match ending.to_ascii_lowercase().as_str() {
            _ if start.is_empty() => None,
            "json" | "jsonc" => Some(Self::Json),
            "json5" => Some(Self::Json5),
            "yaml" | "yml" => Some(Self::Yaml),
            "toml" => Some(Self::Toml),
            "properties" => Some(Self::Properties),
            "ini" => Some(Self::Ini),
            "xml" => Some(Self::Xml),
            _ => None,
        }
    }

    /// Whether everything in it is only text, and each program decides for
    /// itself what is a number.
    pub fn is_loose(self) -> bool {
        matches!(self, Self::Properties | Self::Ini | Self::Xml)
    }
}

/// What a value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// Values with names.
    Group,
    /// Values in a row.
    List,
    /// Text.
    Text,
    /// A number, as it is written.
    Number,
    /// Yes or no, as it is written.
    Bool,
    /// Null, or no value at all.
    Nothing,
    /// A day, a time, or both, as it is written.
    Date,
    /// Something only the code can say.
    Code,
}

impl What {
    /// Whether it is one value and has no others in it.
    pub fn is_one(self) -> bool {
        !matches!(self, Self::Group | Self::List)
    }
}

/// What a value is called in the one it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// By a name.
    Name(String),
    /// By its place in a list, from 0. The whole file is 0 as well.
    At(usize),
}

/// How a value is written down, so that the next one is written the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Style {
    #[default]
    Bare,
    /// In these quotes.
    Quoted(char),
    /// In three of them, over several lines.
    Long(char),
    /// YAML's `|` and `>`.
    Block(char),
    /// There is nothing yet, and this has to come before it.
    Missing(&'static str),
    /// `<![CDATA[`.
    Raw,
    /// In an attribute, in these quotes.
    Attribute(char),
    /// A list or a group with a sign at both ends.
    Closed,
}

/// One value, or a group of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    /// The one it is in. The file itself is in itself.
    pub parent: usize,
    /// What it is called there.
    pub key: Key,
    /// Which one with that name this is, from 1. 0 if there is only one.
    pub nth: usize,
    /// What it is.
    pub what: What,
    /// Where its line begins to be about it: its key, or itself in a list.
    pub at: usize,
    /// Its letters.
    pub place: Range<usize>,
    /// What it says. Empty for a group or a list.
    pub text: String,
    /// The first value that is not in it.
    pub next: usize,
    /// Why it cannot be changed here.
    pub locked: Option<Locked>,
    /// Whether other places in the file mean this one as well, as with an
    /// anchor in YAML.
    pub shared: bool,
    pub(crate) style: Style,
    /// In YAML: inside brackets, where a comma means something.
    pub(crate) flow: bool,
}

/// Why only the code can change something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Locked {
    /// It stands for a value somewhere else in the file.
    Alias,
    /// It says how it wants to be read.
    Tag,
    /// Text and elements between each other.
    Mixed,
    /// Its name is more than a word.
    Key,
    /// It uses an abbreviation from the start of the file.
    Entity,
    /// There is nothing in it, and no safe place to put something.
    Empty,
    /// Its text goes on over several lines.
    Lines,
}

impl fmt::Display for Locked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Alias => "It repeats another place in this file.",
            Self::Tag => "A tag says how to read it.",
            Self::Mixed => "It has text and elements in it.",
            Self::Key => "Its name is more than a word.",
            Self::Entity => "It uses an abbreviation from the start of the file.",
            Self::Empty => "It is empty.",
            Self::Lines => "It goes on over several lines.",
        })
    }
}

/// A file that makes no sense, and where that begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    /// The place in the text.
    pub at: usize,
    /// Its line, from 1.
    pub line: usize,
    /// What is wrong, for people. It never has a value from the file in it.
    pub why: String,
}

impl Broken {
    pub(crate) fn new(text: &str, at: usize, why: impl Into<String>) -> Self {
        let mut at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        // At the very end there is often only an empty line.
        let seen = text[..at].trim_end_matches([' ', '\t', '\n']).len();
        let shown = if at == text.len() { seen } else { at };
        Self {
            at,
            line: 1 + text[..shown].matches('\n').count(),
            why: why.into(),
        }
    }
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {} cannot be read: {}", self.line, self.why)
    }
}

impl std::error::Error for Broken {}

/// What a value should become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum New {
    /// This text, whatever it looks like. `no` stays a word.
    Text(String),
    /// A number, a day or a yes, spelled exactly like this.
    Written(String),
    /// Yes or no, in the words the file uses.
    Bool(bool),
    /// Null.
    Nothing,
    /// What somebody typed where nobody knows what it should be. A number is a
    /// number, and everything that is not something else is a text.
    Typed(String),
}

/// Letters to put in the place of others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Put {
    /// What goes. It can be nothing.
    pub place: Range<usize>,
    /// What comes.
    pub text: String,
}

impl Put {
    pub(crate) fn new(place: Range<usize>, text: impl Into<String>) -> Self {
        let text = text.into();
        Self { place, text }
    }
}

/// Why something was not changed. The file is as it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// There is no value there.
    NotThere(String),
    /// Only the code can.
    Locked(Locked),
    /// It has values in it, and is not one itself.
    NotOne,
    /// It is not in a list, or in one with more than single values.
    NotSimple,
    /// It has to be a number, a day or a yes in this format.
    NotThat(What),
    /// This format has no way to say nothing.
    NoNothing,
    /// The file would mean something else.
    Unsafe,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotThere(why) => f.write_str(why),
            Self::Locked(why) => write!(f, "{why} Change it in the code."),
            Self::NotOne => f.write_str("This has values in it. Change one of them."),
            Self::NotSimple => f.write_str("Only a list of single values can grow or shrink here."),
            Self::NotThat(What::Number) => f.write_str("This has to be a number."),
            Self::NotThat(What::Date) => {
                f.write_str("This has to be a date, written like the one before.")
            }
            Self::NotThat(_) => f.write_str("This cannot be written here."),
            Self::NoNothing => f.write_str("This kind of file has no empty value."),
            Self::Unsafe => f.write_str("This cannot be written safely here. Use the code."),
        }
    }
}

impl std::error::Error for Refused {}

/// A file that was read.
#[derive(Debug, Clone)]
pub struct File<'t> {
    text: &'t str,
    format: Format,
    values: Vec<Value>,
}

impl<'t> File<'t> {
    /// Reads all of it. The first value is the whole file, and what is in one
    /// comes right after it.
    pub fn read(text: &'t str, format: Format) -> Result<Self, Broken> {
        let mut values = match format {
            Format::Json => json::read(text, false)?,
            Format::Json5 => json::read(text, true)?,
            Format::Yaml => yaml::read(text)?,
            Format::Toml => toml::read(text)?,
            Format::Properties => properties::read(text),
            Format::Ini => ini::read(text)?,
            Format::Xml => xml::read(text)?,
        };
        path::count(&mut values);
        Ok(Self {
            text,
            format,
            values,
        })
    }

    /// Everything in it.
    pub fn values(&self) -> &[Value] {
        &self.values
    }

    /// The line a value is on, from 1.
    pub fn line(&self, value: usize) -> usize {
        1 + self.text[..self.values[value].at].matches('\n').count()
    }

    /// What is right in it.
    pub fn inside(&self, value: usize) -> impl Iterator<Item = usize> + '_ {
        inside(&self.values, value)
    }

    /// Whether something can be added to this list, or taken from it.
    pub fn is_simple(&self, list: usize) -> bool {
        let it = &self.values[list];
        let one = |at: usize| self.values[at].what.is_one() && self.values[at].locked.is_none();
        it.what == What::List && it.locked.is_none() && self.inside(list).all(one)
    }

    /// Changes one value.
    pub fn set(&self, value: usize, new: &New) -> Result<Vec<Put>, Refused> {
        let it = self.one(value)?;
        if let Some(why) = it.locked {
            return Err(Refused::Locked(why));
        }
        if !it.what.is_one() {
            return Err(Refused::NotOne);
        }
        let kept = kept(new, Some(it));
        let new = self.meant(new, Some(it))?;
        let ways = match self.format {
            Format::Json | Format::Json5 => json::ways(it, &new, self.format == Format::Json5),
            Format::Yaml => yaml::ways(self.text, &self.values, value, &new),
            Format::Toml => toml::ways(self.text, it, &new),
            Format::Properties => properties::ways(self.text, it, &new),
            Format::Ini => ini::ways(self.text, it, &new),
            Format::Xml => xml::ways(it, &new),
        };
        let place = |code: String| vec![Put::new(it.place.clone(), code)];
        let ways = ways.into_iter().map(place).collect();
        self.first_safe(ways, kept, |after| {
            let same = after.len() == self.values.len();
            let others = |at: usize| {
                at == value || alike(&self.values[at], &after[at], self.values[at].parent)
            };
            same && (0..after.len()).all(others) && self.is(&after[value], &new, kept)
        })
    }

    /// Adds a value at the end of a list.
    pub fn add(&self, list: usize, new: &New) -> Result<Vec<Put>, Refused> {
        self.one(list)?;
        if !self.is_simple(list) {
            return Err(Refused::NotSimple);
        }
        let last = self.inside(list).last().map(|at| &self.values[at]);
        let kept = kept(new, last);
        let new = self.meant(new, last)?;
        let ways = match self.format {
            Format::Json | Format::Json5 => json::add(
                self.text,
                &self.values,
                list,
                &new,
                self.format == Format::Json5,
            ),
            Format::Yaml => yaml::add(self.text, &self.values, list, &new),
            Format::Toml => toml::add(self.text, &self.values, list, &new),
            Format::Xml => xml::add(self.text, &self.values, list, &new),
            Format::Properties | Format::Ini => Vec::new(),
        };
        let there = self.values[list].next;
        self.first_safe(ways, kept, |after| {
            let same = after.len() == self.values.len() + 1;
            let moved = |at: usize| at + usize::from(at >= there);
            let others = |at: usize| {
                alike(
                    &self.values[at],
                    &after[moved(at)],
                    moved(self.values[at].parent),
                )
            };
            same && (0..self.values.len()).all(others)
                && after[there].parent == list
                && self.is(&after[there], &new, kept)
        })
    }

    /// Takes a value out of its list.
    pub fn take(&self, value: usize) -> Result<Vec<Put>, Refused> {
        let list = self.one(value)?.parent;
        if value == 0 || !self.is_simple(list) {
            return Err(Refused::NotSimple);
        }
        let ways = match self.format {
            Format::Json | Format::Json5 => {
                commas::take(self.text, &self.values, value, commas::Notes::Slashes)
            }
            Format::Yaml => yaml::take(self.text, &self.values, value),
            Format::Toml => commas::take(self.text, &self.values, value, commas::Notes::Hash),
            Format::Xml => xml::take(self.text, &self.values, value),
            Format::Properties | Format::Ini => Vec::new(),
        };
        // An element that is left alone does not look like a list any more.
        let single = self.format == Format::Xml && self.inside(list).count() == 2;
        self.first_safe(ways, None, |after| {
            let same = after.len() + 1 == self.values.len();
            let moved = |at: usize| at - usize::from(at > value);
            let others = |at: usize| {
                if at == value {
                    return true;
                }
                let (before, after) = (&self.values[at], &after[moved(at)]);
                let mut before = before.clone();
                // The ones behind it move up.
                if let (Key::At(place), true) =
                    (&mut before.key, before.parent == list && at > value)
                {
                    *place -= 1;
                }
                if single && at == list {
                    before.what = after.what;
                }
                alike(&before, after, moved(before.parent))
            };
            same && (0..self.values.len()).all(others)
        })
    }

    fn one(&self, value: usize) -> Result<&Value, Refused> {
        let missing = || Refused::NotThere("There is no such value.".into());
        self.values.get(value).ok_or_else(missing)
    }

    /// What was asked for, as this format can say it. `near` is what it takes the
    /// place of, or what it stands beside.
    fn meant(&self, new: &New, near: Option<&Value>) -> Result<New, Refused> {
        let loose = self.format.is_loose();
        Ok(match new {
            New::Nothing if loose || self.format == Format::Toml => {
                return Err(Refused::NoNothing);
            }
            New::Written(text) if loose => New::Text(text.clone()),
            New::Bool(on) if loose => {
                New::Text(words::yes_or_no(*on, near.map_or("true", |one| &one.text)))
            }
            New::Bool(on) if self.format == Format::Yaml => {
                New::Written(words::yes_or_no(*on, near.map_or("true", |one| &one.text)))
            }
            New::Bool(on) => New::Written(on.to_string()),
            New::Typed(text) if loose => New::Text(text.clone()),
            New::Typed(text) => {
                let is = match self.format {
                    Format::Json => json::kind(text, false),
                    Format::Json5 => json::kind(text, true),
                    Format::Yaml => Some(words::yaml(text)).filter(|_| !text.is_empty()),
                    _ => toml::kind(text),
                };
                match is {
                    None | Some(What::Text) => New::Text(text.clone()),
                    Some(_) => New::Written(text.clone()),
                }
            }
            other => other.clone(),
        })
    }

    /// Whether a value is what was asked for.
    fn is(&self, now: &Value, new: &New, kept: Option<What>) -> bool {
        kept.is_none_or(|what| self.format.is_loose() || now.what == what)
            && match new {
                New::Text(text) if self.format.is_loose() => now.text == *text,
                New::Text(text) => now.what == What::Text && now.text == *text,
                New::Written(text) => {
                    now.what != What::Text && now.what.is_one() && now.text == *text
                }
                New::Nothing => now.what == What::Nothing,
                New::Bool(_) | New::Typed(_) => false,
            }
    }

    /// The first way to write it after which everything else is what it was.
    fn first_safe(
        &self,
        ways: Vec<Vec<Put>>,
        kept: Option<What>,
        safe: impl Fn(&[Value]) -> bool,
    ) -> Result<Vec<Put>, Refused> {
        for way in ways {
            let puts = narrow(self.text, way);
            let after = apply(self.text, &puts);
            if File::read(&after, self.format).is_ok_and(|now| safe(&now.values)) {
                return Ok(puts);
            }
        }
        Err(kept.map_or(Refused::Unsafe, Refused::NotThat))
    }
}

/// The text with the changes in it.
pub fn apply(text: &str, puts: &[Put]) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut at = 0;
    for put in puts {
        out.push_str(&text[at..put.place.start]);
        out.push_str(&put.text);
        at = put.place.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Leaves out the letters that stay the same. Then somebody who types right
/// beside it at the same moment loses nothing.
fn narrow(text: &str, mut puts: Vec<Put>) -> Vec<Put> {
    puts.sort_by_key(|put| (put.place.start, put.place.end));
    for put in &mut puts {
        let old = &text[put.place.clone()];
        let pairs = old.chars().zip(put.text.chars());
        let start: usize = pairs
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let (old, new) = (&old[start..], &put.text[start..]);
        let pairs = old.chars().rev().zip(new.chars().rev());
        let end: usize = pairs
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let place = put.place.start + start..put.place.end - end;
        *put = Put::new(place, &new[..new.len() - end]);
    }
    puts.retain(|put| !put.place.is_empty() || !put.text.is_empty());
    puts
}

fn inside(values: &[Value], value: usize) -> impl Iterator<Item = usize> + '_ {
    let end = values[value].next;
    let first = Some(value + 1).filter(|at| *at < end);
    std::iter::successors(first, move |at| {
        Some(values[*at].next).filter(|at| *at < end)
    })
}

/// Whether a value is the same as before, and in the one it should be in.
fn alike(before: &Value, now: &Value, parent: usize) -> bool {
    before.key == now.key
        && before.what == now.what
        && before.text == now.text
        && before.locked == now.locked
        && before.shared == now.shared
        && now.parent == parent
}

/// What a value has to stay when somebody spells a new one. A number that turns
/// into a date was a slip.
fn kept(new: &New, near: Option<&Value>) -> Option<What> {
    let what = near.map(|one| one.what);
    what.filter(|what| {
        matches!(new, New::Written(_) | New::Typed(_)) && matches!(what, What::Number | What::Date)
    })
}

/// Puts values one after the other, for formats that are read from the start to
/// the end.
#[derive(Debug, Default)]
pub(crate) struct Making {
    pub values: Vec<Value>,
    /// What is open, and how many are in it so far.
    open: Vec<(usize, usize)>,
}

impl Making {
    /// Begins with the file itself.
    pub fn new(what: What) -> Self {
        let mut it = Self::default();
        it.open(Key::At(0), what, 0, 0);
        it
    }

    /// A file with nothing in it, where one value can be the whole file.
    pub fn empty(text: &str) -> Vec<Value> {
        let mut it = Self::default();
        it.one(Key::At(0), What::Nothing, 0, text.len()..text.len(), "")
            .style = Style::Missing("");
        it.values
    }

    /// The group or list that is open.
    pub fn top(&self) -> Option<usize> {
        self.open.last().map(|(at, _)| *at)
    }

    /// The outermost of what is open that has a sign at both ends.
    pub fn closed(&self) -> Option<usize> {
        let mut open = self.open.iter().map(|(at, _)| *at);
        open.find(|at| self.values[*at].style == Style::Closed)
    }

    /// The name of the next one in the list that is open.
    pub fn place(&self) -> Key {
        Key::At(self.open.last().map_or(0, |(_, count)| *count))
    }

    /// One value.
    pub fn one(
        &mut self,
        key: Key,
        what: What,
        at: usize,
        place: Range<usize>,
        text: impl Into<String>,
    ) -> &mut Value {
        let parent = self.top().unwrap_or(0);
        if let Some((_, count)) = self.open.last_mut() {
            *count += 1;
        }
        self.values.push(Value {
            parent,
            key,
            nth: 0,
            what,
            at,
            place,
            text: text.into(),
            next: self.values.len() + 1,
            locked: None,
            shared: false,
            style: Style::Bare,
            flow: false,
        });
        self.last()
    }

    /// The value that came last.
    pub fn last(&mut self) -> &mut Value {
        let last = self.values.len() - 1;
        &mut self.values[last]
    }

    /// A group or a list. Everything until it is closed is in it.
    pub fn open(&mut self, key: Key, what: What, at: usize, from: usize) -> &mut Value {
        self.one(key, what, at, from..from, "");
        self.open.push((self.values.len() - 1, 0));
        self.last()
    }

    /// Closes what was opened last.
    pub fn close(&mut self, to: usize) {
        if let Some((top, _)) = self.open.pop() {
            let next = self.values.len();
            let it = &mut self.values[top];
            it.place.end = to.max(it.place.start);
            it.next = next;
        }
    }

    /// Everything, once it is all closed.
    pub fn done(mut self, to: usize) -> Vec<Value> {
        while self.top().is_some() {
            self.close(to);
        }
        self.values
    }
}
