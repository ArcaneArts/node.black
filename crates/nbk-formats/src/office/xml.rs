//! XML piece by piece, as office files need it. Prefixes are left off, since
//! every program chooses its own.

use crate::{Error, Limit, Result, text};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// Files from real programs stay below a hundred.
const DEEPEST: usize = 1_000;

/// One piece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Piece {
    Start(Tag),
    End(String),
    Text(String),
}

/// The start of an element.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Tag {
    pub name: String,
    attributes: Vec<(String, String)>,
}

impl Tag {
    /// An attribute, by its name without a prefix, or with one if that is the
    /// only way to tell two apart.
    pub fn get(&self, name: &str) -> Option<&str> {
        let bare = |full: &str| full.rsplit(':').next() == Some(name);
        let mut all = self.attributes.iter();
        all.find(|(full, _)| full == name || bare(full))
            .map(|(_, value)| value.as_str())
    }
    /// A switch such as `<w:b/>`, which is on unless it says it is off.
    pub fn is_on(&self) -> bool {
        !matches!(self.get("val"), Some("0" | "false" | "off" | "none"))
    }
    pub fn number(&self, name: &str) -> Option<i64> {
        self.get(name)?.trim().parse().ok()
    }
}

pub(super) struct Xml<'a> {
    from: Reader<&'a [u8]>,
    deep: usize,
}

/// The text of a file, for [`Xml::new`].
pub(super) fn decode(file: &[u8]) -> String {
    text::decode(file).text
}

impl<'a> Xml<'a> {
    pub fn new(text: &'a str) -> Self {
        let mut from = Reader::from_str(text);
        let config = from.config_mut();
        config.expand_empty_elements = true;
        config.allow_dangling_amp = true;
        config.check_end_names = false;
        config.allow_unmatched_ends = true;
        Self { from, deep: 0 }
    }

    /// The next piece, or `None` at the end. Entities that a file makes up
    /// itself are left out, so they cannot grow.
    pub fn next(&mut self) -> Result<Option<Piece>> {
        loop {
            let event = self.from.read_event();
            let event = event.map_err(|e| Error::damaged(e.to_string()))?;
            return Ok(Some(match event {
                Event::Start(tag) | Event::Empty(tag) => {
                    self.deep += 1;
                    if self.deep > DEEPEST {
                        return Err(Error::too_much(Limit::Nesting));
                    }
                    Piece::Start(start(&tag))
                }
                Event::End(tag) => {
                    self.deep = self.deep.saturating_sub(1);
                    Piece::End(tag.local_name().as_ref().to_owned())
                }
                Event::Text(text) => Piece::Text(text.xml10_content().into_owned()),
                Event::CData(text) => Piece::Text(text.xml10_content().into_owned()),
                Event::GeneralRef(name) => match name.resolve_char_ref() {
                    Ok(Some(c)) => Piece::Text(c.to_string()),
                    _ => match &*name.into_inner() {
                        "amp" => Piece::Text("&".into()),
                        "lt" => Piece::Text("<".into()),
                        "gt" => Piece::Text(">".into()),
                        "quot" => Piece::Text("\"".into()),
                        "apos" => Piece::Text("'".into()),
                        _ => continue,
                    },
                },
                Event::Eof => return Ok(None),
                _ => continue,
            }));
        }
    }

    /// Passes over everything inside the element that just started.
    pub fn skip(&mut self) -> Result<()> {
        let mut open = 1;
        while open > 0 {
            match self.next()? {
                Some(Piece::Start(_)) => open += 1,
                Some(Piece::End(_)) => open -= 1,
                Some(Piece::Text(_)) => {}
                None => return Ok(()),
            }
        }
        Ok(())
    }

    /// All text inside the element that just started.
    pub fn text(&mut self) -> Result<String> {
        let (mut open, mut out) = (1, String::new());
        while open > 0 {
            match self.next()? {
                Some(Piece::Start(_)) => open += 1,
                Some(Piece::End(_)) => open -= 1,
                Some(Piece::Text(text)) => out.push_str(&text),
                None => break,
            }
        }
        Ok(out)
    }
}

fn start(tag: &BytesStart<'_>) -> Tag {
    let mut attributes = Vec::new();
    for one in tag.attributes().with_checks(false).flatten() {
        let value = quick_xml::escape::unescape(&one.value);
        let value = value.map_or_else(|_| one.value.to_string(), |v| v.into_owned());
        attributes.push((one.key.as_ref().to_owned(), value));
    }
    Tag {
        name: tag.local_name().as_ref().to_owned(),
        attributes,
    }
}
