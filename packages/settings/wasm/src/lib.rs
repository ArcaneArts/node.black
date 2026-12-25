//! What `packages/settings/src` calls. JavaScript puts a text into the [`room`]
//! it asked for, calls a function, and reads the answer from [`answer`] as JSON.
//! Places are counted the way JavaScript counts letters.

use nbk_settings::{Broken, File, Format, Key, New, Refused, What};
use std::cell::RefCell;
use std::fmt::Write as _;

/// More than this is a file with data, and nobody goes through it by hand.
const MOST: usize = 100_000;

thread_local! {
    static ROOMS: RefCell<[Vec<u8>; 2]> = const { RefCell::new([Vec::new(), Vec::new()]) };
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Room for a text: the file is 0, and a new value is 1.
#[allow(unsafe_code, reason = "a name for JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn room(which: usize, bytes: usize) -> *mut u8 {
    ROOMS.with_borrow_mut(|rooms| {
        rooms[which & 1] = vec![0; bytes];
        rooms[which & 1].as_mut_ptr()
    })
}

/// Where the last answer is.
#[allow(unsafe_code, reason = "a name for JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn answer() -> *const u8 {
    ANSWER.with_borrow(|answer| answer.as_ptr())
}

/// Lists every value. Returns how long the answer is.
#[allow(unsafe_code, reason = "a name for JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn read(format: u32, bytes: usize) -> usize {
    let text = take(0, bytes);
    say(match File::read(&text, format_of(format)) {
        Err(broken) => broken_json(&text, &broken),
        Ok(file) if file.values().len() > MOST => format!("{{\"many\":{}}}", file.values().len()),
        Ok(file) => values(&text, &file),
    })
}

/// Changes a value (0), adds one to a list (1) or takes one out (2).
#[allow(unsafe_code, reason = "a name for JavaScript")]
#[unsafe(no_mangle)]
pub extern "C" fn change(
    format: u32,
    bytes: usize,
    does: u32,
    value: usize,
    kind: u32,
    new: usize,
) -> usize {
    let text = take(0, bytes);
    let new = take(1, new);
    let new = match kind {
        0 => New::Text(new),
        1 => New::Written(new),
        2 => New::Bool(new == "true"),
        3 => New::Nothing,
        _ => New::Typed(new),
    };
    let file = match File::read(&text, format_of(format)) {
        Ok(file) => file,
        Err(broken) => return say(broken_json(&text, &broken)),
    };
    let puts = match does {
        0 => file.set(value, &new),
        1 => file.add(value, &new),
        _ => file.take(value),
    };
    say(match puts {
        Err(why) => refused(&why),
        Ok(puts) => {
            let places = Places::new(&text);
            let mut out = String::from("{\"puts\":[");
            for (at, put) in puts.iter().enumerate() {
                let (from, to) = (places.of(put.place.start), places.of(put.place.end));
                let _ = write!(out, "{}[{from},{to},", if at > 0 { "," } else { "" });
                string(&mut out, &put.text);
                out.push(']');
            }
            out + "]}"
        }
    })
}

fn take(which: usize, bytes: usize) -> String {
    let mut all = ROOMS.with_borrow_mut(|rooms| std::mem::take(&mut rooms[which]));
    all.truncate(bytes);
    String::from_utf8(all).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn say(answer: String) -> usize {
    let bytes = answer.len();
    ANSWER.set(answer);
    bytes
}

/// In the order of `FORMATS` in `src/index.ts`.
fn format_of(number: u32) -> Format {
    match number {
        0 => Format::Json,
        1 => Format::Json5,
        2 => Format::Yaml,
        3 => Format::Toml,
        4 => Format::Properties,
        5 => Format::Ini,
        _ => Format::Xml,
    }
}

/// In the order of `WHAT` in `src/index.ts`.
fn number_of(what: What) -> u8 {
    match what {
        What::Group => 0,
        What::List => 1,
        What::Text => 2,
        What::Number => 3,
        What::Bool => 4,
        What::Nothing => 5,
        What::Date => 6,
        What::Code => 7,
    }
}

/// From bytes to what JavaScript counts.
struct Places(Option<Vec<u32>>);

impl Places {
    fn new(text: &str) -> Self {
        if text.is_ascii() {
            return Self(None);
        }
        let mut all = vec![0; text.len() + 1];
        let mut units = 0;
        for (at, c) in text.char_indices() {
            all[at] = units;
            units += c.len_utf16() as u32;
        }
        all[text.len()] = units;
        Self(Some(all))
    }

    fn of(&self, byte: usize) -> usize {
        self.0.as_ref().map_or(byte, |all| all[byte] as usize)
    }
}

fn string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn broken_json(text: &str, broken: &Broken) -> String {
    let at = Places::new(text).of(broken.at);
    let mut out = format!(
        "{{\"broken\":{{\"at\":{at},\"line\":{},\"why\":",
        broken.line
    );
    string(&mut out, &broken.why);
    out + "}}"
}

fn refused(why: &Refused) -> String {
    let mut out = String::from("{\"refused\":");
    string(&mut out, &why.to_string());
    out + "}"
}

fn values(text: &str, file: &File) -> String {
    let places = Places::new(text);
    let mut out = String::with_capacity(text.len() * 4);
    out.push_str("{\"values\":[");
    for (at, one) in file.values().iter().enumerate() {
        if at > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{},", one.parent);
        match &one.key {
            Key::Name(name) => string(&mut out, name),
            Key::At(place) => {
                let _ = write!(out, "{place}");
            }
        }
        let (from, to) = (places.of(one.place.start), places.of(one.place.end));
        let _ = write!(
            out,
            ",{},{},{},{from},{to},",
            one.nth,
            number_of(one.what),
            places.of(one.at)
        );
        string(&mut out, &one.text);
        let simple = one.what == What::List && file.is_simple(at);
        let flags = u8::from(one.shared) + 2 * u8::from(simple);
        let _ = write!(out, ",{},{flags},", one.next);
        string(
            &mut out,
            &one.locked.map_or_else(String::new, |why| why.to_string()),
        );
        out.push(']');
    }
    out + "]}"
}
