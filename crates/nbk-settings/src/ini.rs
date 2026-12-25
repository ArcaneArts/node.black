//! INI. There is no one way to write it, so this only touches what every program
//! reads the same, and leaves the rest to the code.

use crate::commas::line_end;
use crate::{Broken, Key, Locked, Making, New, Style, Value, What, words};

/// Reads a whole file.
pub fn read(text: &str) -> Result<Vec<Value>, Broken> {
    let mut out = Making::new(What::Group);
    let mut line = 0;
    // How far in the last name was, if what it says can go on below.
    let mut goes_on: Option<usize> = None;
    while line < text.len() {
        let end = line_end(text, line);
        let code = text[line..end].trim();
        let at = end - text[line..end].trim_start().len();
        let deep = at - line;
        line = end + 1;
        if code.is_empty() || code.starts_with([';', '#']) {
            continue;
        }
        if let Some(rest) = code
            .strip_prefix('[')
            .filter(|_| goes_on.is_none_or(|name| deep <= name))
        {
            let Some(close) = rest.rfind(']') else {
                return Err(Broken::new(text, at, "a ] is missing after the name"));
            };
            if out.values.len() > 1 && out.top() != Some(0) {
                out.close(at);
            }
            out.open(
                Key::Name(rest[..close].trim().to_owned()),
                What::Group,
                at,
                at,
            );
            goes_on = None;
            continue;
        }
        if goes_on.is_some_and(|name| deep > name) {
            // Further in than the name above, so it goes on with that. Whatever
            // is in it means nothing by itself.
            let last = out.last();
            last.locked = Some(Locked::Lines);
            last.what = What::Text;
            if !last.text.is_empty() {
                last.text.push('\n');
            }
            last.text.push_str(code);
            last.place.end = at + code.len();
            continue;
        }
        let Some(sign) = code.find(['=', ':']) else {
            // Some programs only look whether a name is there.
            let place = at + code.len()..at + code.len();
            out.one(Key::Name(code.to_owned()), What::Nothing, at, place, "")
                .locked = Some(Locked::Empty);
            goes_on = None;
            continue;
        };
        let rest = &code[sign + 1..];
        let from = at + code.len() - rest.trim_start().len();
        let (code, name) = (rest.trim_start(), code[..sign].trim_end().to_owned());
        let quote = code.chars().next().filter(|c| matches!(c, '"' | '\''));
        let closing = quote.and_then(|quote| code[1..].find(quote).map(|at| (quote, at + 1)));
        let is_end =
            |rest: &str| rest.trim().is_empty() || rest.trim_start().starts_with([';', '#']);
        let closing = closing.filter(|(_, at)| is_end(&code[at + 1..]));
        let one = if let Some((quote, close)) = closing {
            let place = from + 1..from + close;
            let one = out.one(Key::Name(name), What::Text, at, place, &code[1..close]);
            one.style = Style::Quoted(quote);
            one
        } else {
            let note = code.char_indices().find(|(at, c)| {
                matches!(c, ';' | '#') && *at > 0 && code[..*at].ends_with([' ', '\t'])
            });
            let value = code[..note.map_or(code.len(), |(at, _)| at)].trim_end();
            let place = from..from + value.len();
            out.one(Key::Name(name), words::loose(value), at, place, value)
        };
        goes_on = (one.style == Style::Bare).then_some(deep);
    }
    Ok(out.done(text.len()))
}

/// How a new value could be written in the place of one.
pub fn ways(text: &str, old: &Value, new: &New) -> Vec<String> {
    let New::Text(new) = new else {
        return Vec::new();
    };
    let fine = |c: char| !c.is_control() || c == '\t';
    // A sign that is in there already means nothing to the program that reads it.
    let odd = |sign: char| new.contains(sign) && !old.text.contains(sign);
    let safe = new.chars().all(fine)
        && match old.style {
            Style::Quoted(quote) => !new.contains(quote) && !odd('\\'),
            _ => new.trim() == new && !odd(';') && !odd('#') && !new.starts_with(['"', '\'']),
        };
    if !safe {
        return Vec::new();
    }
    // `name =` and `name = value`, as it is on the other lines.
    let bare = old.style == Style::Bare && old.place.is_empty() && !new.is_empty();
    let spaced = text.contains(" = ") && text[..old.place.start].ends_with('=');
    vec![format!("{}{new}", if bare && spaced { " " } else { "" })]
}
