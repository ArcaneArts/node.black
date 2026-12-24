//! Just enough of the iCalendar format (RFC 5545) for one plain event.

use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use nbk_driver::{Error, Fields, File, Record, Result, Time};

const FORMAT: &str = "%Y%m%dT%H%M%SZ";

/// A time as iCalendar writes it, if it can.
pub fn stamp(time: Time) -> Option<String> {
    let text = Timestamp::from_millisecond(time)
        .ok()?
        .strftime(FORMAT)
        .to_string();
    (text.len() == 16).then_some(text)
}

pub fn write(event: &Record) -> Result<File> {
    let time = |field| {
        event
            .number(field)
            .and_then(stamp)
            .ok_or_else(|| Error::bad_input(field, "is not a usable time"))
    };
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".into(),
        "PRODID:-//node.black//example//EN".into(),
        "BEGIN:VEVENT".into(),
        format!("UID:{}", event.id),
        format!("DTSTAMP:{}", time("start")?),
        format!("DTSTART:{}", time("start")?),
        format!("DTEND:{}", time("end")?),
        format!("SUMMARY:{}", escape(event.text("title"))),
    ];
    if event.fields.contains_key("place") {
        lines.push(format!("LOCATION:{}", escape(event.text("place"))));
    }
    lines.extend(["END:VEVENT".into(), "END:VCALENDAR".into()]);
    let bytes = lines
        .iter()
        .map(|line| fold(line) + "\r\n")
        .collect::<String>()
        .into_bytes();
    Ok(File {
        name: format!("{}.ics", event.id),
        bytes,
    })
}

pub fn read(bytes: &[u8]) -> Result<Fields> {
    let wrong = |why: &str| Error::bad_input("file", why);
    let text = std::str::from_utf8(bytes).map_err(|_| wrong("is not text"))?;
    // A line that starts with a space continues the one before it.
    let text = text
        .replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "");
    let (mut fields, mut inside, mut events) = (Fields::new(), false, 0);
    for line in text.lines() {
        let (name, value) = line.split_once(':').unwrap_or((line, ""));
        match (name, inside) {
            ("BEGIN", _) if value == "VEVENT" => (inside, events) = (true, events + 1),
            ("END", true) if value == "VEVENT" => inside = false,
            ("DTSTART", true) => drop(fields.insert("start".into(), time(value)?.into())),
            ("DTEND", true) => drop(fields.insert("end".into(), time(value)?.into())),
            ("SUMMARY", true) => drop(fields.insert("title".into(), unescape(value).into())),
            ("LOCATION", true) => drop(fields.insert("place".into(), unescape(value).into())),
            ("UID" | "DTSTAMP", true) | (_, false) => {}
            (other, true) => {
                return Err(wrong(&format!(
                    "uses {other}, which this example does not keep"
                )));
            }
        }
    }
    match (events, inside) {
        (1, false) => Ok(fields),
        (0, _) => Err(wrong("has no event in it")),
        (_, true) => Err(wrong("stops in the middle of an event")),
        _ => Err(wrong("has more than one event in it")),
    }
}

fn time(text: &str) -> Result<Time> {
    let read = DateTime::strptime(FORMAT, text).and_then(|t| t.to_zoned(TimeZone::UTC));
    read.map(|t| t.timestamp().as_millisecond())
        .map_err(|_| Error::bad_input("file", format!("{text:?} is not a time in UTC")))
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

fn unescape(text: &str) -> String {
    let (mut out, mut chars) = (String::new(), text.chars());
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            },
            (c, false) => out.push(c),
        }
    }
    out
}

/// Lines may be at most 75 bytes, and never split inside a character.
fn fold(line: &str) -> String {
    let (mut out, mut used) = (String::new(), 0);
    for c in line.chars() {
        if used + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used += c.len_utf8();
    }
    out
}
