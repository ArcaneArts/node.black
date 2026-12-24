//! What calendar files and contact files have in common: components, with
//! properties, with parameters. Nothing is dropped, known or not, so a file can
//! be read, changed and written without losing what we do not understand.
//!
//! [`ics`](crate::ics) and [`vcf`](crate::vcf) read their files into this.

mod read;
mod write;

pub(crate) use read::read;
pub use write::write;

use crate::text;
use serde::{Deserialize, Serialize};

/// What a file holds, and what was wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Components {
    /// Everything at the top level, in order.
    pub components: Vec<Component>,
    /// The file stops in the middle of something. What was there is in
    /// `components`, but do not take it for all of it.
    pub cut: bool,
    /// Lines that did not make sense. The rest was read.
    pub problems: Vec<Problem>,
}

/// A line that did not make sense.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// Which line, counted from 1.
    pub line: usize,
    /// What is wrong, in words.
    pub why: String,
}

/// Something between `BEGIN` and `END`, such as an event or a contact.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Component {
    /// Such as `VEVENT`, in capitals.
    pub name: String,
    /// Its properties, in order.
    pub properties: Vec<Property>,
    /// Components inside it, such as the alarms of an event.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<Component>,
}

/// One property, such as `DTSTART;TZID=Europe/Amsterdam:20261224T120000`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Property {
    /// Ties properties of a contact together, such as `item1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Such as `DTSTART`, in capitals.
    pub name: String,
    /// Its parameters, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    /// The value as the file has it. Use [`text`](Self::text),
    /// [`list`](Self::list) and so on to understand it.
    pub value: String,
}

/// One parameter of a property.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Param {
    /// Such as `TZID`, in capitals.
    pub name: String,
    /// Its values. Most have one.
    pub values: Vec<String>,
}

impl Components {
    /// Every component with this name, however deep.
    pub fn find<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Component> {
        let mut left: Vec<&Component> = self.components.iter().rev().collect();
        std::iter::from_fn(move || {
            let next = left.pop()?;
            left.extend(next.components.iter().rev());
            Some(next)
        })
        .filter(move |c| c.name.eq_ignore_ascii_case(name))
    }
}

impl Component {
    /// An empty one.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_ascii_uppercase(),
            ..Self::default()
        }
    }
    /// The first property with this name.
    pub fn get(&self, name: &str) -> Option<&Property> {
        self.all(name).next()
    }
    /// Every property with this name.
    pub fn all<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Property> {
        let same = move |p: &&Property| p.name.eq_ignore_ascii_case(name);
        self.properties.iter().filter(same)
    }
    /// The text of the first property with this name, if it has any.
    pub fn text(&self, name: &str) -> Option<String> {
        self.get(name).map(Property::text).filter(|t| !t.is_empty())
    }
    /// The components directly inside with this name.
    pub fn inside<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Component> {
        let same = move |c: &&Component| c.name.eq_ignore_ascii_case(name);
        self.components.iter().filter(same)
    }
    /// Puts a property in place of the first with its name, or at the end.
    /// Others with that name stay.
    pub fn set(&mut self, property: Property) {
        match self.properties.iter_mut().find(|p| p.name == property.name) {
            Some(old) => *old = property,
            None => self.properties.push(property),
        }
    }
    /// Takes out every property with this name.
    pub fn remove(&mut self, name: &str) {
        self.properties
            .retain(|p| !p.name.eq_ignore_ascii_case(name));
    }
}

impl Property {
    /// With a value that is already as the file needs it, such as a number.
    pub fn new(name: &str, value: impl Into<String>) -> Self {
        Self {
            name: name.to_ascii_uppercase(),
            value: value.into(),
            ..Self::default()
        }
    }
    /// With plain text, which may hold anything.
    pub fn of_text(name: &str, text: &str) -> Self {
        Self::new(name, escape(text))
    }
    /// With several texts, such as the categories of an event.
    pub fn of_list<'a>(name: &str, all: impl IntoIterator<Item = &'a str>) -> Self {
        let all: Vec<_> = all.into_iter().map(escape).collect();
        Self::new(name, all.join(","))
    }
    /// With fields that each have several values, such as an address.
    pub fn of_fields(name: &str, fields: &[Vec<String>]) -> Self {
        let field = |all: &Vec<String>| all.iter().map(|t| escape(t)).collect::<Vec<_>>().join(",");
        Self::new(name, fields.iter().map(field).collect::<Vec<_>>().join(";"))
    }
    /// Adds a parameter.
    pub fn with(mut self, name: &str, value: impl Into<String>) -> Self {
        self.params.push(Param {
            name: name.to_ascii_uppercase(),
            values: vec![value.into()],
        });
        self
    }

    /// The first value of a parameter.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params(name).next()
    }
    /// Every value of a parameter. `TYPE=HOME,WORK` and `TYPE=HOME;TYPE=WORK`
    /// give the same.
    pub fn params<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a str> {
        let same = move |p: &&Param| p.name.eq_ignore_ascii_case(name);
        let all = self.params.iter().filter(same);
        all.flat_map(|p| p.values.iter().map(String::as_str))
    }

    /// The value as text for people.
    pub fn text(&self) -> String {
        unescape(self.plain())
    }
    /// The value as several texts, such as the categories of an event.
    pub fn list(&self) -> Vec<String> {
        let value = self.plain();
        let all = split(&value, ',').into_iter().map(unescape);
        all.filter(|t| !t.is_empty()).collect()
    }
    /// The value as fields that each have several values, such as an address.
    pub fn fields(&self) -> Vec<Vec<String>> {
        let value = self.plain();
        let field = |f| split(f, ',').into_iter().map(unescape).collect();
        split(&value, ';').into_iter().map(field).collect()
    }
    /// The value as named parts, such as the rule `FREQ=WEEKLY;BYDAY=MO,WE`.
    /// Names are in capitals.
    pub fn parts(&self) -> Vec<(String, Vec<String>)> {
        let part = |p: &str| {
            let (name, value) = p.split_once('=')?;
            let all = value.split(',').map(|v| v.trim().to_owned()).collect();
            Some((name.trim().to_ascii_uppercase(), all))
        };
        self.value.split(';').filter_map(part).collect()
    }
    /// Bytes kept inside the file, such as a photo, with their type if the file
    /// says it: `image/jpeg`, or only `JPEG` in older files.
    pub fn bytes(&self) -> Option<(Option<String>, Vec<u8>)> {
        if let Some(data) = self
            .value
            .get(..5)
            .filter(|s| s.eq_ignore_ascii_case("data:"))
        {
            let (kind, data) = self.value[data.len()..].split_once(',')?;
            let kind = kind.strip_suffix(";base64")?;
            return Some((Some(kind.to_owned()), base64(data)?));
        }
        let coded = self.param("ENCODING")?;
        if !coded.eq_ignore_ascii_case("b") && !coded.eq_ignore_ascii_case("base64") {
            return None;
        }
        let kind = self.param("FMTTYPE").or_else(|| self.param("MEDIATYPE"));
        let kind = kind.or_else(|| self.param("TYPE")).map(str::to_owned);
        Some((kind, base64(&self.value)?))
    }

    /// Old contact files write text as `=C3=A9`, with its encoding beside it.
    fn plain(&self) -> String {
        let coded = self.param("ENCODING").unwrap_or_default();
        if !coded.eq_ignore_ascii_case("quoted-printable") {
            return self.value.clone();
        }
        let bytes = quoted(self.value.as_bytes());
        let label = self.param("CHARSET").unwrap_or_default();
        text::decode_as(&bytes, label).text.replace("\r\n", "\n")
    }
}

/// What a name may hold. Anything else could change what the line means.
fn clean_name(name: &str) -> String {
    let allowed = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    name.chars().filter(allowed).collect()
}

fn quoted(value: &[u8]) -> Vec<u8> {
    let digit = |at: usize| value.get(at).and_then(|b| (*b as char).to_digit(16));
    let (mut out, mut at) = (Vec::with_capacity(value.len()), 0);
    while at < value.len() {
        match (value[at], digit(at + 1), digit(at + 2)) {
            (b'=', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (other, ..) => {
                out.push(other);
                at += 1;
            }
        }
    }
    out
}

fn base64(value: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = value.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    mail_parser::decoders::base64::base64_decode(&clean).filter(|b| !b.is_empty())
}

/// Splits at a character, but not where a backslash stands before it.
fn split(value: &str, at: char) -> Vec<&str> {
    let (mut out, mut from, mut skip) = (Vec::new(), 0, false);
    for (i, c) in value.char_indices() {
        if skip {
            skip = false;
        } else if c == '\\' {
            skip = true;
        } else if c == at {
            out.push(&value[from..i]);
            from = i + 1;
        }
    }
    out.push(&value[from..]);
    out
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' | ';' | ',' => out.extend(['\\', c]),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => out.push_str("\\n"),
            c if c.is_control() && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

/// A backslash before anything else than what the format knows is left alone,
/// since many programs write `C:\Users` as it is.
fn unescape(value: impl AsRef<str>) -> String {
    let value = value.as_ref();
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            ('\\', Some('n' | 'N')) => {
                chars.next();
                out.push('\n');
            }
            ('\\', Some(known @ ('\\' | ';' | ',' | ':' | '"'))) => {
                out.push(*known);
                chars.next();
            }
            (c, _) => out.push(c),
        }
    }
    out
}
