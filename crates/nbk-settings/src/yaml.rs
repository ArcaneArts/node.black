//! YAML. The parser is [saphyr](https://github.com/saphyr-rs/saphyr), and this
//! writes single values the way the file does.
//!
//! What a bare word means depends on who reads it, see [`crate::words`]. A text
//! that anybody could take for something else is always put in quotes.

use crate::commas::{self, Notes, line_end, line_start};
use crate::{Broken, Key, Locked, Making, New, Put, Style, Value, What, inside, words};
use saphyr_parser::{Event, Marker, Parser, ScalarStyle, Span};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::ops::Range;

/// The parser counts letters, and everything here counts bytes.
struct Places(Option<Vec<usize>>, usize);

impl Places {
    fn new(text: &str) -> Self {
        let all = || text.char_indices().map(|(at, _)| at).collect();
        Self((!text.is_ascii()).then(all), text.len())
    }

    fn of(&self, mark: Marker) -> usize {
        let at = mark.index();
        let found = self.0.as_ref().map_or(Some(at), |all| all.get(at).copied());
        found.unwrap_or(self.1).min(self.1)
    }

    fn range(&self, span: Span) -> Range<usize> {
        let from = self.of(span.start);
        from..self.of(span.end).max(from)
    }
}

/// A name that somebody is about to say something for.
struct Named {
    name: String,
    at: usize,
    end: usize,
    locked: bool,
}

/// A group waits for a name or for a value. A list only for values.
enum Open {
    Group(Option<Named>),
    List,
}

/// How many bytes may be read again to understand one file.
const PATIENCE: usize = 64 << 20;

/// Reads a whole file.
///
/// The parser is strict about where a line in brackets begins, and most others
/// are not: many files close a list right below its name. Such a list is read
/// again as if it was on one line. Every letter stays at its place for that.
pub fn read(text: &str) -> Result<Vec<Value>, Broken> {
    let mut seen = text.to_owned();
    // The list that was put on one line last, and what was wrong before.
    let mut last: Option<(usize, Broken)> = None;
    let mut read_so_far = 0;
    loop {
        let (broken, open) = match read_as(text, &seen) {
            Ok(values) => return Ok(values),
            Err(wrong) => wrong,
        };
        read_so_far += text.len();
        // It did not help, or what is wrong now is further down.
        let broken = match last {
            Some((list, old)) if open.is_some_and(|open| open <= list) => return Err(old),
            Some((_, old)) if broken.at <= old.at => old,
            _ => broken,
        };
        let Some(open) = open.filter(|_| read_so_far < PATIENCE) else {
            return Err(broken);
        };
        seen = on_one_line(text, &seen, open);
        last = Some((open, broken));
    }
}

/// The same text, where the list or group that begins here has no line breaks and
/// no comments. As many letters as before.
fn on_one_line(text: &str, seen: &str, open: usize) -> String {
    let before = text[..open].chars().count();
    let mut out: String = seen.chars().take(before).collect();
    let mut rest = seen.chars().skip(before).peekable();
    let mut deep = 0_usize;
    let mut quote = None;
    let mut last = ' ';
    while let Some(c) = rest.next() {
        let mut put = c;
        match (quote, c) {
            (Some('"'), '\\') => {
                out.push(c);
                put = rest.next().unwrap_or(' ');
            }
            (Some(sign), _) if c == sign => quote = None,
            (Some(_), _) => {}
            // Inside of a word it is only a letter.
            (None, '"' | '\'') if " \n\t,[]{}:".contains(last) => quote = Some(c),
            (None, '#') if last.is_whitespace() => {
                out.push(' ');
                while rest.next_if(|c| *c != '\n').is_some() {
                    out.push(' ');
                }
                continue;
            }
            (None, '\n' | '\t') => put = ' ',
            (None, '[' | '{') => deep += 1,
            (None, ']' | '}') => deep = deep.saturating_sub(1),
            _ => {}
        }
        out.push(put);
        last = c;
        if deep == 0 {
            break;
        }
    }
    out.extend(rest);
    out
}

/// Reads what is seen of a text. If it cannot, also says where the list or group
/// in brackets begins that it was in.
fn read_as(text: &str, seen: &str) -> Result<Vec<Value>, (Broken, Option<usize>)> {
    let places = Places::new(text);
    let mut out = Making::new(What::List);
    let mut open = Vec::new();
    // A name that is a list or a group: how deep in it, and where it began.
    let mut long: Option<(usize, usize)> = None;
    let mut flow = 0_usize;
    let mut anchors = HashMap::new();
    let mut used = HashSet::new();
    for event in Parser::new_from_str(seen) {
        let (event, span) = event.map_err(|e| {
            let broken = Broken::new(text, places.of(*e.marker()), plain(e.info()));
            (broken, out.closed().map(|at| out.values[at].place.start))
        })?;
        let mut place = places.range(span);
        if let Some((deep, from)) = &mut long {
            match event {
                Event::MappingStart(..) | Event::SequenceStart(..) => *deep += 1,
                Event::MappingEnd | Event::SequenceEnd => *deep -= 1,
                _ => {}
            }
            if *deep == 0 {
                let name = text[*from..place.end].trim().to_owned();
                let named = Named {
                    name,
                    at: *from,
                    end: place.end,
                    locked: true,
                };
                if let Some(Open::Group(waits)) = open.last_mut() {
                    *waits = Some(named);
                }
                long = None;
            }
            continue;
        }
        if let Event::Alias(id) = &event {
            used.insert(*id);
        }
        // A name.
        if let Some(Open::Group(waits @ None)) = open.last_mut() {
            let locked = matches!(event, Event::Alias(_));
            match &event {
                Event::Scalar(name, ..) => {
                    let name = name.to_string();
                    *waits = Some(Named {
                        name,
                        at: place.start,
                        end: place.end,
                        locked,
                    });
                    continue;
                }
                Event::Alias(_) => {
                    let name = text[place.clone()].trim().to_owned();
                    *waits = Some(Named {
                        name,
                        at: place.start,
                        end: place.end,
                        locked,
                    });
                    continue;
                }
                Event::MappingStart(..) | Event::SequenceStart(..) => {
                    long = Some((1, place.start));
                    continue;
                }
                _ => {}
            }
        }
        let is_value = matches!(
            event,
            Event::Scalar(..)
                | Event::Alias(_)
                | Event::MappingStart(..)
                | Event::SequenceStart(..)
        );
        let named = match open.last_mut() {
            Some(Open::Group(waits)) if is_value => waits.take(),
            _ => None,
        };
        let (at, after, odd) = match &named {
            Some(named) => (
                named.at,
                Some(named.end),
                named.locked.then_some(Locked::Key),
            ),
            None => (place.start, None, None),
        };
        let key = named.map_or_else(|| out.place(), |named| Key::Name(named.name));
        if is_value {
            place.start = after_marks(text, place.clone());
        }
        match event {
            Event::Alias(_) => {
                let code = text[place.clone()].trim_end();
                let place = place.start..place.start + code.len();
                out.one(key, What::Code, at, place, code).locked = Some(Locked::Alias);
            }
            Event::Scalar(said, style, anchor, tag) => {
                let bare = style == ScalarStyle::Plain;
                let missing = bare && said.is_empty() && place_is_empty(text, &place);
                let what = if bare { words::yaml(&said) } else { What::Text };
                let mut locked = odd.or(tag.is_some().then_some(Locked::Tag));
                let style = match style {
                    ScalarStyle::Plain if missing => {
                        let spot = after.and_then(|after| gap(text, after));
                        locked = locked.or((anchor > 0 || spot.is_none()).then_some(Locked::Empty));
                        let (spot, before) = spot.unwrap_or((place.start, ""));
                        place = spot..spot;
                        Style::Missing(before)
                    }
                    ScalarStyle::Plain => Style::Bare,
                    ScalarStyle::SingleQuoted => Style::Quoted('\''),
                    ScalarStyle::DoubleQuoted => Style::Quoted('"'),
                    ScalarStyle::Literal => Style::Block('|'),
                    ScalarStyle::Folded => Style::Block('>'),
                };
                place = match style {
                    Style::Block(_) => block_place(text, place),
                    Style::Quoted(sign) => place.start..quote_end(text, place.start, sign),
                    _ => place.start..place.start + text[place.clone()].trim_end().len(),
                };
                let one = out.one(key, what, at, place, said);
                (one.style, one.locked, one.flow) = (style, locked, flow > 0);
                note(&mut anchors, anchor, &out);
            }
            Event::MappingStart(anchor, ref tag) | Event::SequenceStart(anchor, ref tag) => {
                let is_group = matches!(event, Event::MappingStart(..));
                let closed = text[place.start..].starts_with(['[', '{']);
                let what = if is_group { What::Group } else { What::List };
                let one = out.open(key, what, at, place.start);
                one.locked = odd.or(tag.is_some().then_some(Locked::Tag));
                one.style = if closed { Style::Closed } else { Style::Bare };
                flow += usize::from(closed);
                note(&mut anchors, anchor, &out);
                open.push(if is_group {
                    Open::Group(None)
                } else {
                    Open::List
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                open.pop();
                let closed = out
                    .top()
                    .is_some_and(|top| out.values[top].style == Style::Closed);
                flow -= usize::from(closed);
                out.close(place.end);
            }
            _ => {}
        }
    }
    let mut values = out.done(text.len());
    if values.len() == 1 {
        return Ok(Making::empty(text));
    }
    for (id, at) in anchors {
        if used.contains(&id) {
            let next = values[at].next;
            values[at..next]
                .iter_mut()
                .for_each(|one| one.shared = true);
        }
    }
    Ok(single(values))
}

fn note(anchors: &mut HashMap<usize, usize>, anchor: usize, out: &Making) {
    if anchor > 0 {
        anchors.insert(anchor, out.values.len() - 1);
    }
}

/// Most files are one document, and nobody wants to hear about it.
fn single(mut values: Vec<Value>) -> Vec<Value> {
    if values.len() > 1 && values[1].next == values.len() {
        values.remove(0);
        for one in &mut values {
            one.parent = one.parent.saturating_sub(1);
            one.next -= 1;
        }
    }
    values
}

/// What the parser says, in words that fit after "line 3 cannot be read".
fn plain(info: &str) -> String {
    let says = |part: &str| info.contains(part);
    let why = if says("tab") {
        "there is a tab where only spaces work"
    } else if says("mapping values are not allowed") {
        "a : is not possible here. Text with a : in it needs quotes"
    } else if says("unknown anchor") {
        "it repeats something that has no name before this"
    } else if says("quoted scalar") {
        "a quote is missing"
    } else if says("indent") {
        "this is not indented like the lines around it"
    } else {
        return info.to_owned();
    };
    why.to_owned()
}

fn place_is_empty(text: &str, place: &Range<usize>) -> bool {
    text[place.clone()].trim().is_empty()
}

/// Goes past `&anchor` and `!tag`, which stand before a value.
fn after_marks(text: &str, place: Range<usize>) -> usize {
    let mut at = place.start;
    while text[at..place.end].starts_with(['&', '!']) {
        let rest = &text[at..place.end];
        let mark = rest.find(char::is_whitespace).unwrap_or(rest.len());
        at += mark + rest[mark..].len() - rest[mark..].trim_start().len();
    }
    at
}

/// The parser counts a comment behind a quoted text to it, and it is not.
fn quote_end(text: &str, from: usize, sign: char) -> usize {
    let mut rest = text[from + 1..].char_indices().peekable();
    while let Some((at, c)) = rest.next() {
        let skips = match sign {
            '"' => c == '\\',
            _ => c == '\'' && rest.peek().is_some_and(|(_, next)| *next == '\''),
        };
        if skips {
            rest.next();
        } else if c == sign {
            return from + 1 + at + 1;
        }
    }
    text.len()
}

/// Where a value goes that is not there yet, and what comes before it.
fn gap(text: &str, name_end: usize) -> Option<(usize, &'static str)> {
    let rest = &text[name_end..];
    let colon = name_end + rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let after = text[colon..].strip_prefix(':')?;
    let line = &after[..line_end(after, 0)];
    Some(match line {
        _ if line.starts_with(' ') && !line.trim_start().starts_with('#') => (colon + 2, ""),
        _ => (colon + 1, " "),
    })
}

/// A block, from its sign to the end of its last line with something on it.
fn block_place(text: &str, place: Range<usize>) -> Range<usize> {
    let from = place.start;
    let head = line_end(text, from);
    let end = place.end.max(head).min(text.len());
    let body = &text[head..end];
    // The next thing in the file can be on the last of these lines.
    let mut end = head + body.trim_end().len();
    let deep = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let first = body
        .lines()
        .find(|line| !line.trim().is_empty())
        .map_or(0, deep);
    while end > head {
        let line = &text[line_start(text, end)..end];
        if deep(line) >= first.max(1) || first == 0 {
            break;
        }
        end = head + text[head..line_start(text, end)].trim_end().len();
    }
    from..end
}

fn is_printable(c: char) -> bool {
    !(c.is_control()
        || matches!(
            c,
            '\u{feff}' | '\u{2028}' | '\u{2029}' | '\u{fffe}' | '\u{ffff}'
        ))
}

/// Whether a text can stand without quotes, for every reader.
fn is_plain(text: &str, flow: bool) -> bool {
    let first = text.chars().next().unwrap_or(' ');
    let second = text.chars().nth(1).unwrap_or(' ');
    let goes_on = second.is_alphanumeric() || second == '/' || text.starts_with("--");
    let sign = "-?:".contains(first) && !goes_on || text.starts_with("---");
    !words::is_ambiguous(text)
        && text.trim() == text
        && text.chars().all(is_printable)
        && !",[]{}#&*!|>'\"%@`".contains(first)
        && !sign
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':')
        && !(flow && text.contains([',', '[', ']', '{', '}', ':']))
}

fn single_quotes(text: &str) -> Option<String> {
    let fine = text.chars().all(is_printable);
    fine.then(|| format!("'{}'", text.replace('\'', "''")))
}

fn double_quotes(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if is_printable(c) => out.push(c),
            c if u32::from(c) < 0x100 => {
                let _ = write!(out, "\\x{:02x}", u32::from(c));
            }
            c => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
        }
    }
    out.push('"');
    out
}

/// The quotes this file mostly uses.
fn usual(values: &[Value]) -> char {
    let many = |sign: char| {
        values
            .iter()
            .filter(|one| one.style == Style::Quoted(sign))
            .count()
    };
    if many('\'') > many('"') { '\'' } else { '"' }
}

/// How a value could be written on one line, the nicest first.
fn on_a_line(values: &[Value], new: &New, style: Style, flow: bool) -> Vec<String> {
    let text = match new {
        New::Written(code) => return vec![code.clone()],
        New::Text(text) => text,
        _ => return vec!["null".into()],
    };
    let quoted = |sign: char| {
        Some(text)
            .filter(|_| sign == '\'')
            .and_then(|text| single_quotes(text))
    };
    let mut out = Vec::new();
    match style {
        Style::Quoted(sign) => out.extend(quoted(sign)),
        _ if is_plain(text, flow) => out.push(text.clone()),
        _ => out.extend(quoted(usual(values))),
    }
    out.push(double_quotes(text));
    out
}

/// How a new value could be written in the place of one.
pub fn ways(text: &str, values: &[Value], value: usize, new: &New) -> Vec<String> {
    let old = &values[value];
    let mut out = match (old.style, new) {
        (Style::Block(_), New::Text(said)) => blocks(text, values, value, said),
        _ => Vec::new(),
    };
    let style = match old.style {
        Style::Block(_) => Style::Quoted('"'),
        style => style,
    };
    out.extend(on_a_line(values, new, style, old.flow));
    if let Style::Missing(before) = old.style {
        out.iter_mut().for_each(|code| code.insert_str(0, before));
    }
    out
}

/// How far in something is.
fn column(text: &str, at: usize) -> usize {
    text[line_start(text, at)..at].chars().count()
}

/// The dash before an item.
fn dash(text: &str, item: usize) -> Option<usize> {
    let before = text[..item].trim_end_matches([' ', '\t']);
    before.ends_with('-').then(|| before.len() - 1)
}

/// How a text over several lines could be written: with the sign that is there,
/// or with one that fits better.
fn blocks(text: &str, values: &[Value], value: usize, new: &str) -> Vec<String> {
    let old = &values[value];
    let place = &old.place;
    let code = &text[place.clone()];
    let (head, body) = code.split_once('\n').unwrap_or((code, ""));
    let core = new.trim_end_matches('\n');
    if core.is_empty()
        || !core
            .chars()
            .all(|c| is_printable(c) || c == '\n' || c == '\t')
    {
        return Vec::new();
    }
    let ends = new.len() - core.len();
    let sign = head.chars().next().unwrap_or('|');
    let marks = head[1..].find(|c: char| !c.is_ascii_digit() && c != '-' && c != '+');
    let (marks, note) = head[1..].split_at(marks.unwrap_or(head.len() - 1));
    let outer = match old.key {
        Key::Name(_) => column(text, old.at),
        Key::At(_) => dash(text, place.start).map_or(0, |dash| column(text, dash)),
    };
    let digit = marks
        .chars()
        .find_map(|c| c.to_digit(10))
        .map(|digit| digit as usize);
    let first = body.lines().find(|line| !line.trim().is_empty());
    let deep = first.map(|line| line.len() - line.trim_start_matches(' ').len());
    let deep = digit
        .map(|digit| outer + digit)
        .or(deep)
        .unwrap_or(outer + 2);
    let starts_with_space = core.trim_start_matches('\n').starts_with([' ', '\t']);
    let digit = match digit.is_some() || starts_with_space {
        true => (deep - outer.min(deep)).to_string(),
        false => String::new(),
    };
    let space = " ".repeat(deep);
    let line = |line: &str| {
        if line.is_empty() {
            String::new()
        } else {
            format!("{space}{line}")
        }
    };
    let literal = || core.split('\n').map(line).collect::<Vec<_>>().join("\n");
    let mut out = Vec::new();
    let mut heads = |sign: char, body: &str| {
        out.push(format!("{sign}{marks}{note}\n{body}"));
        out.push(format!("{sign}{digit}{marks}{note}\n{body}"));
        let (chomp, more) = match ends {
            0 => ("-", 0),
            1 => ("", 0),
            many => ("+", many - 1),
        };
        let more = "\n".repeat(more);
        out.push(format!("{sign}{digit}{chomp}{note}\n{body}{more}"));
    };
    if sign == '>' && !core.split('\n').any(|line| line.starts_with([' ', '\t'])) {
        heads(
            '>',
            &folded(old.text.trim_end_matches('\n'), body, core, line),
        );
    }
    heads('|', &literal());
    out
}

/// The lines of a folded text. Paragraphs that stay the same also stay broken
/// into the same lines.
fn folded(old: &str, body: &str, new: &str, line: impl Fn(&str) -> String) -> String {
    let mut parts: Vec<Vec<&str>> = vec![Vec::new()];
    for line in body.lines() {
        match parts.last_mut() {
            Some(last) if !line.trim().is_empty() => last.push(line),
            Some(last) if !last.is_empty() => parts.push(Vec::new()),
            _ => {}
        }
    }
    parts.retain(|part| !part.is_empty());
    let olds: Vec<&str> = old.split('\n').filter(|line| !line.is_empty()).collect();
    let known = olds.len() == parts.len();
    let news = new.split('\n').filter(|line| !line.is_empty()).count();
    let mut seen = 0;
    let mut out = String::new();
    for (at, said) in new.split('\n').enumerate() {
        // One line break is a space here, so it takes one more to be one.
        if at > 0 {
            out.push('\n');
        }
        if said.is_empty() {
            continue;
        }
        if seen > 0 {
            out.push('\n');
        }
        let same = |at: usize| known && olds.get(at) == Some(&said);
        let from_end = (seen + olds.len()).checked_sub(news);
        let kept = Some(seen)
            .filter(|at| same(*at))
            .or(from_end.filter(|at| same(*at)));
        match kept {
            Some(at) => out.push_str(&parts[at].join("\n")),
            None => out.push_str(&line(said)),
        }
        seen += 1;
    }
    out
}

/// How a new value could be added to a list.
pub fn add(text: &str, values: &[Value], list: usize, new: &New) -> Vec<Vec<Put>> {
    let last = inside(values, list).last().map(|last| &values[last]);
    let closed = values[list].style == Style::Closed;
    let codes = on_a_line(
        values,
        new,
        last.map_or(Style::Bare, |last| last.style),
        closed,
    );
    let way = |code: String| {
        if closed {
            return commas::add(text, values, list, &code, Notes::Hash);
        }
        let Some((last, dash)) = last.and_then(|last| Some((last, dash(text, last.place.start)?)))
        else {
            return Vec::new();
        };
        let space = " ".repeat(column(text, dash));
        let gap = &text[dash + 1..last.place.start];
        let at = line_end(text, last.place.end);
        vec![vec![Put::new(at..at, format!("\n{space}-{gap}{code}"))]]
    };
    codes.into_iter().flat_map(way).collect()
}

/// How a value could be taken out of its list.
pub fn take(text: &str, values: &[Value], value: usize) -> Vec<Vec<Put>> {
    let list = values[value].parent;
    if values[list].style == Style::Closed {
        return commas::take(text, values, value, Notes::Hash);
    }
    let place = &values[value].place;
    let Some(from) = dash(text, place.start) else {
        return Vec::new();
    };
    let below = line_end(text, place.end);
    let own_line = commas::indent(text, from).is_some();
    let line = || match below < text.len() {
        true => line_start(text, from)..below + 1,
        // The file ends without a line break, and still does.
        false => line_start(text, from).saturating_sub(1)..below,
    };
    let items: Vec<usize> = inside(values, list).collect();
    if items.len() == 1 {
        // Without any item there is no list to see, so it has to be written.
        let named = matches!(values[list].key, Key::Name(_)) && list != 0 && own_line;
        let colon = named
            .then(|| text[values[list].at..from].rfind(':'))
            .flatten();
        return match colon {
            Some(colon) => {
                let colon = values[list].at + colon + 1;
                vec![vec![Put::new(colon..colon, " []"), Put::new(line(), "")]]
            }
            None => vec![vec![Put::new(from..place.end, "[]")]],
        };
    }
    if own_line {
        return vec![vec![Put::new(line(), "")]];
    }
    // The first one, on the line of something else.
    let next = items.get(1).filter(|_| items[0] == value);
    let next = next.and_then(|next| dash(text, values[*next].place.start));
    let next = next.filter(|next| text[place.end..*next].trim().is_empty());
    next.map(|next| vec![vec![Put::new(from..next, "")]])
        .unwrap_or_default()
}
