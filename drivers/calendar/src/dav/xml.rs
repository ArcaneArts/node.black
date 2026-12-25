//! The little XML that CalDAV needs: reading what a client asks, and writing
//! the answer.

use nbk_driver::{Error, Result};
use roxmltree::{Document, Node, ParsingOptions};
use std::fmt::Write as _;

pub const DAV: &str = "DAV:";
pub const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
/// What Apple's first calendar server added, and everybody took over.
pub const SERVER: &str = "http://calendarserver.org/ns/";
pub const APPLE: &str = "http://apple.com/ns/ical/";

/// More than any client asks for.
const MOST: usize = 8 << 20;

/// Something with a name in a namespace.
pub type Name = (String, String);

pub fn name(space: &str, name: &str) -> Name {
    (space.to_owned(), name.to_owned())
}

/// Reads a request. Definitions of its own are refused, since those can blow a
/// small text up to gigabytes.
pub fn read(text: &str) -> Result<Document<'_>> {
    let bad = |why: String| Error::bad_input("body", why);
    if text.len() > MOST {
        return Err(bad("is too large".into()));
    }
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 500_000,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options).map_err(|e| bad(format!("is not XML: {e}")))
}

pub fn name_of(node: Node<'_, '_>) -> Name {
    let tag = node.tag_name();
    name(tag.namespace().unwrap_or_default(), tag.name())
}

pub fn is(node: Node<'_, '_>, space: &str, tag: &str) -> bool {
    node.is_element() && node.tag_name().name() == tag && node.tag_name().namespace() == Some(space)
}

pub fn child<'a, 'i>(node: Node<'a, 'i>, space: &str, tag: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| is(*c, space, tag))
}

/// An answer as it grows.
#[derive(Debug, Default)]
pub struct Writer {
    out: String,
}

fn prefix(space: &str) -> Option<&'static str> {
    match space {
        DAV => Some("D"),
        CALDAV => Some("C"),
        SERVER => Some("S"),
        APPLE => Some("A"),
        _ => None,
    }
}

impl Writer {
    pub fn new(root: &Name) -> Self {
        let mut out = Self::default();
        out.out
            .push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<");
        out.tag(root);
        for (mark, space) in [("D", DAV), ("C", CALDAV), ("S", SERVER), ("A", APPLE)] {
            let _ = write!(out.out, " xmlns:{mark}=\"{space}\"");
        }
        out.out.push('>');
        out
    }

    /// A part without a beginning and an end, to go into something larger that
    /// has the same names.
    pub fn piece() -> Self {
        Self::default()
    }

    /// What was written so far.
    pub fn rest(self) -> String {
        self.out
    }

    /// Puts in what another one wrote.
    pub fn insert(&mut self, piece: &str) {
        self.out.push_str(piece);
    }

    /// The name, with its namespace beside it if that is not one of ours.
    fn tag(&mut self, (space, name): &Name) {
        match prefix(space) {
            Some(mark) => drop(write!(self.out, "{mark}:{name}")),
            None => self.out.push_str(name),
        }
    }

    fn space(&mut self, (space, _): &Name) {
        if prefix(space).is_none() {
            self.out.push_str(" xmlns=\"");
            self.escaped(space);
            self.out.push('"');
        }
    }

    fn escaped(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '&' => self.out.push_str("&amp;"),
                '<' => self.out.push_str("&lt;"),
                '>' => self.out.push_str("&gt;"),
                '"' => self.out.push_str("&quot;"),
                '\r' => self.out.push_str("&#13;"),
                // XML cannot hold these at all.
                c if c.is_control() && !matches!(c, '\n' | '\t') => {}
                '\u{fffe}' | '\u{ffff}' => {}
                c => self.out.push(c),
            }
        }
    }

    pub fn open(&mut self, name: &Name) {
        self.out.push('<');
        self.tag(name);
        self.space(name);
        self.out.push('>');
    }

    pub fn close(&mut self, name: &Name) {
        self.out.push_str("</");
        self.tag(name);
        self.out.push('>');
    }

    pub fn empty(&mut self, name: &Name) {
        self.out.push('<');
        self.tag(name);
        self.space(name);
        self.out.push_str("/>");
    }

    pub fn text(&mut self, name: &Name, text: &str) {
        self.open(name);
        self.escaped(text);
        self.close(name);
    }

    /// With attributes, and nothing in it.
    pub fn with(&mut self, name: &Name, attributes: &[(&str, &str)]) {
        self.out.push('<');
        self.tag(name);
        self.space(name);
        for (key, value) in attributes {
            let _ = write!(self.out, " {key}=\"");
            self.escaped(value);
            self.out.push('"');
        }
        self.out.push_str("/>");
    }

    /// Writes something inside.
    pub fn inside(&mut self, name: &Name, work: impl FnOnce(&mut Self)) {
        self.open(name);
        work(self);
        self.close(name);
    }

    pub fn done(mut self, root: &Name) -> String {
        self.close(root);
        self.out
    }
}

pub fn d(tag: &str) -> Name {
    name(DAV, tag)
}
pub fn c(tag: &str) -> Name {
    name(CALDAV, tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whatever_prefix_somebody_uses() {
        for text in [
            r#"<propfind xmlns="DAV:"><prop><getetag/></prop></propfind>"#,
            r#"<a:propfind xmlns:a="DAV:"><a:prop><a:getetag/></a:prop></a:propfind>"#,
        ] {
            let file = read(text).unwrap();
            let prop = child(file.root_element(), DAV, "prop").unwrap();
            let all: Vec<_> = prop
                .children()
                .filter(|n| n.is_element())
                .map(name_of)
                .collect();
            assert_eq!(all, [d("getetag")]);
        }
    }

    #[test]
    fn a_text_that_would_grow_is_refused() {
        let bomb = r#"<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;">]><x>&b;</x>"#;
        assert!(read(bomb).is_err());
        assert!(read("<a><b></a>").is_err() && read("").is_err());
    }

    #[test]
    fn what_people_write_stays_text() {
        let mut out = Writer::new(&d("multistatus"));
        out.text(&d("displayname"), "a <b> & \"c\" \u{1}\r\n");
        out.empty(&name("urn:x\"y", "odd"));
        let text = out.done(&d("multistatus"));
        let file = read(&text).unwrap();
        let shown = child(file.root_element(), DAV, "displayname").unwrap();
        assert_eq!(shown.text(), Some("a <b> & \"c\" \r\n"));
        assert!(child(file.root_element(), "urn:x\"y", "odd").is_some());
    }
}
