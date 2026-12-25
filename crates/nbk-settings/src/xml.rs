//! XML. Attributes and elements with only text in them are values. An attribute
//! is `@name`, and the text beside attributes is `text()`, as in XPath.

use crate::{Broken, Key, Locked, Making, New, Put, Style, Value, What, inside, words};
use roxmltree::{Document, Error, Node, ParsingOptions};
use std::fmt::Write as _;
use std::ops::Range;

/// Reads a whole file.
pub fn read(text: &str) -> Result<Vec<Value>, Broken> {
    if text.trim().is_empty() {
        return Ok(Making::new(What::Group).done(text.len()));
    }
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options).map_err(|e| wrong(text, &e))?;
    let mut out = Making::new(What::Group);
    let mut to_do = vec![Step::Open(document.root_element())];
    while let Some(step) = to_do.pop() {
        match step {
            Step::Close(end) => out.close(end),
            Step::Open(element) => {
                if element_in(text, element, &mut out) {
                    to_do.push(Step::Close(element.range().end));
                    let children: Vec<_> = element.children().filter(Node::is_element).collect();
                    to_do.extend(children.into_iter().rev().map(Step::Open));
                }
            }
        }
    }
    Ok(out.done(text.len()))
}

enum Step<'a, 'i> {
    Open(Node<'a, 'i>),
    Close(usize),
}

/// The name as it is written, with what is before its colon.
fn name<'t>(text: &'t str, element: Node) -> &'t str {
    let rest = &text[element.range().start + 1..];
    let ends = |c: char| c.is_whitespace() || c == '>' || c == '/';
    &rest[..rest.find(ends).unwrap_or(rest.len())]
}

/// Whether an element holds something with an end tag.
fn is_open(text: &str, element: Node) -> bool {
    !text[element.range()].ends_with("/>")
}

/// Whether an element is only a text.
fn is_leaf(element: Node) -> bool {
    element.attributes().len() == 0 && !element.children().any(|one| one.is_element())
}

/// Whether what is in it is the same thing several times: `<module>` in Maven.
fn is_list(text: &str, element: Node) -> bool {
    let mut names = element.children().filter(Node::is_element);
    let Some(first) = names
        .next()
        .filter(|one| is_leaf(*one) && is_open(text, *one))
    else {
        return false;
    };
    let same =
        |one: Node| is_leaf(one) && is_open(text, one) && name(text, one) == name(text, first);
    let mut rest = names.peekable();
    rest.peek().is_some() && element.attributes().len() == 0 && rest.all(same)
}

/// Puts an element in. Says whether what is in it comes next, and it has to be
/// closed after that.
fn element_in(text: &str, element: Node, out: &mut Making) -> bool {
    let at = element.range().start;
    let key = Key::Name(name(text, element).to_owned());
    let has_elements = element.children().any(|one| one.is_element());
    let has_text = element
        .children()
        .any(|one| one.is_text() && !one.text().unwrap_or_default().trim().is_empty());
    let attributes = element.attributes();
    if attributes.len() == 0 && !has_elements {
        words_in(text, element, key, out);
        return false;
    }
    let what = if is_list(text, element) {
        What::List
    } else {
        What::Group
    };
    out.open(key, what, at, at);
    for attribute in attributes {
        let name = &text[attribute.range_qname()];
        let place = attribute.range_value();
        let said = attribute.value();
        let quote = text[..place.start].chars().next_back().unwrap_or('"');
        let locked = has_entity(&text[place.clone()]);
        let one = out.one(
            Key::Name(format!("@{name}")),
            words::loose(said),
            attribute.range().start,
            place,
            said,
        );
        one.style = Style::Attribute(quote);
        one.locked = locked.then_some(Locked::Entity);
    }
    if has_elements && has_text {
        let said = element
            .children()
            .filter(|one| one.is_text())
            .filter_map(|one| one.text());
        let said = said.collect::<String>();
        let one = out.one(
            Key::Name("text()".into()),
            What::Code,
            at,
            element.range(),
            said.trim(),
        );
        one.locked = Some(Locked::Mixed);
    } else if !has_elements && (has_text || is_open(text, element)) {
        words_in(text, element, Key::Name("text()".into()), out);
    }
    if !has_elements {
        out.close(element.range().end);
    }
    has_elements
}

/// The text of an element without others in it.
fn words_in(text: &str, element: Node, key: Key, out: &mut Making) {
    let whole = element.range();
    let at = whole.start;
    if !is_open(text, element) {
        // `<a/>` says that it is there, and nothing more.
        out.one(key, What::Nothing, at, whole.end..whole.end, "")
            .locked = Some(Locked::Empty);
        return;
    }
    let inner = inner(text, &whole);
    let code = &text[inner.clone()];
    let from = inner.start + code.len() - code.trim_start().len();
    let place = from.min(inner.end)..(from.min(inner.end) + code.trim().len());
    let code = &text[place.clone()];
    let raw = code
        .strip_prefix("<![CDATA[")
        .and_then(|rest| rest.strip_suffix("]]>"));
    if let Some(raw) = raw.filter(|raw| !raw.contains("]]>")) {
        let place = place.start + 9..place.end - 3;
        out.one(key, What::Text, at, place, raw).style = Style::Raw;
        return;
    }
    let texts = element
        .children()
        .filter(|one| one.is_text())
        .filter_map(|one| one.text());
    let said = texts.collect::<String>();
    let said = said.trim();
    let odd = code.contains('<');
    let one = out.one(key, words::loose(said), at, place, said);
    if has_entity(code) {
        one.locked = Some(Locked::Entity);
    } else if odd {
        // A comment in the middle, or only a part in CDATA.
        one.locked = Some(Locked::Mixed);
    }
}

/// Between the start of an element and its end.
fn inner(text: &str, whole: &Range<usize>) -> Range<usize> {
    let mut quote = None;
    let code = &text[whole.clone()];
    let open = code.find(|c: char| {
        match quote {
            Some(sign) if c == sign => quote = None,
            None if matches!(c, '"' | '\'') => quote = Some(c),
            None if c == '>' => return true,
            _ => {}
        }
        false
    });
    let close = code.rfind("</").unwrap_or(code.len());
    let open = open.map_or(close, |at| at + 1);
    whole.start + open..whole.start + close.max(open)
}

/// `&copy;` can be anything. `&amp;` cannot.
fn has_entity(code: &str) -> bool {
    code.split('&').skip(1).any(|rest| {
        let known = ["amp;", "lt;", "gt;", "quot;", "apos;", "#"];
        !known.iter().any(|name| rest.starts_with(name))
    })
}

fn wrong(text: &str, error: &Error) -> Broken {
    let spot = error.pos();
    let mut lines = text.split('\n');
    let row = spot.row.max(1) as usize - 1;
    let start: usize = lines.by_ref().take(row).map(|line| line.len() + 1).sum();
    let line = lines.next().unwrap_or_default();
    let more = line.char_indices().nth(spot.col.max(1) as usize - 1);
    let at = start + more.map_or(line.len(), |(at, _)| at);
    let why = match error {
        Error::UnexpectedCloseTag(wanted, found, _) => {
            format!("</{found}> closes something that is not open. It should be </{wanted}>")
        }
        Error::UnclosedRootNode => {
            return Broken::new(text, text.len(), "an end tag is missing");
        }
        Error::NoRootNode => {
            return Broken::new(text, text.len(), "there is no element in it");
        }
        Error::UnknownNamespace(name, _) => format!("nothing says what {name}: stands for"),
        Error::UnknownEntityReference(name, _) => format!("nothing says what &{name}; stands for"),
        Error::MalformedEntityReference(_) => "a & has to be written as &amp;".into(),
        Error::InvalidAttributeValue(_) => "a < has to be written as &lt;".into(),
        Error::DuplicatedAttribute(name, _) => format!("{name} is there twice"),
        Error::UnexpectedDeclaration(_) => "<?xml has to be at the very start".into(),
        Error::InvalidName(_) => "a name is missing or has a sign that cannot be in one".into(),
        _ => "this is not how XML is written".into(),
    };
    Broken::new(text, at, why)
}

fn code(new: &str, style: Style) -> Option<String> {
    if new.chars().any(|c| c < ' ' && !matches!(c, '\n' | '\t')) {
        return None;
    }
    if style == Style::Raw {
        return (!new.contains("]]>")).then(|| new.to_owned());
    }
    let mut out = String::new();
    for c in new.chars() {
        match (c, style) {
            ('&', _) => out.push_str("&amp;"),
            ('<', _) => out.push_str("&lt;"),
            ('>', _) => out.push_str("&gt;"),
            ('"', Style::Attribute('"')) => out.push_str("&quot;"),
            ('\'', Style::Attribute('\'')) => out.push_str("&apos;"),
            ('\n' | '\t', Style::Attribute(_)) => {
                let _ = write!(out, "&#{};", u32::from(c));
            }
            _ => out.push(c),
        }
    }
    Some(out)
}

/// How a new value could be written in the place of one.
pub fn ways(old: &Value, new: &New) -> Vec<String> {
    match new {
        New::Text(new) => code(new, old.style).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// How a new value could be added to a list: the last element once more, with
/// something else in it.
pub fn add(text: &str, values: &[Value], list: usize, new: &New) -> Vec<Vec<Put>> {
    let (New::Text(new), Some(last)) = (new, inside(values, list).last()) else {
        return Vec::new();
    };
    let last = &values[last];
    let end = end_of(text, last);
    let start = text[last.at..].find('>').map_or(end, |at| last.at + at + 1);
    let Some(code) = code(new, Style::Bare) else {
        return Vec::new();
    };
    let space = &text[text[..last.at].trim_end().len()..last.at];
    let close = text[..end].rfind("</").unwrap_or(end);
    vec![vec![Put::new(
        end..end,
        format!(
            "{space}{}{code}{}",
            &text[last.at..start],
            &text[close..end]
        ),
    )]]
}

/// Where an element without others in it ends.
fn end_of(text: &str, leaf: &Value) -> usize {
    let close = text[leaf.place.end..]
        .find("</")
        .map_or(text.len(), |at| leaf.place.end + at);
    text[close..]
        .find('>')
        .map_or(text.len(), |at| close + at + 1)
}

/// How a value could be taken out of its list.
pub fn take(text: &str, values: &[Value], value: usize) -> Vec<Vec<Put>> {
    let one = &values[value];
    let from = text[..one.at].trim_end().len();
    vec![vec![Put::new(from..end_of(text, one), "")]]
}
