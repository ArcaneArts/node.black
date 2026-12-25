//! The values in a row: reading what somebody typed, and writing it as text.

use crate::dates::{self, Clock, Habit};
use crate::field::{Field, Type};
use crate::people::People;
use jiff::civil::Date;
use nbk_driver::{Fields, Time, Value, json};

/// A value while it is being worked with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Val {
    Empty,
    Num(f64),
    Text(String),
    Yes(bool),
    Day(Date),
    Time(Time),
    /// Something chosen from a list: its ID and its name.
    Pick(String, String),
    List(Vec<Val>),
    /// It could not be worked out, and why.
    Bad(String),
}

impl Val {
    pub(crate) fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        match text.is_empty() {
            true => Self::Empty,
            false => Self::Text(text),
        }
    }
    pub(crate) fn num(n: f64) -> Self {
        match n.is_finite() {
            true => Self::Num(n),
            false => Self::Bad("is not a number any more".into()),
        }
    }
    pub(crate) fn list(all: Vec<Val>) -> Self {
        match all.is_empty() {
            true => Self::Empty,
            false => Self::List(all),
        }
    }
    pub(crate) fn is_empty(&self) -> bool {
        matches!(self, Self::Empty)
    }

    /// As it goes to whoever asked.
    pub(crate) fn json(&self) -> Value {
        match self {
            Self::Empty => Value::Null,
            Self::Num(n) => plain(*n),
            Self::Text(text) => text.clone().into(),
            Self::Yes(yes) => (*yes).into(),
            Self::Day(day) => day.to_string().into(),
            Self::Time(at) => (*at).into(),
            Self::Pick(id, _) => id.clone().into(),
            Self::List(all) => all.iter().map(Self::json).collect(),
            Self::Bad(why) => json!({ "error": why }),
        }
    }

    /// As people read it.
    pub(crate) fn shown(&self, clock: &Clock) -> String {
        match self {
            Self::Empty => String::new(),
            Self::Num(n) => number_text(*n, None),
            Self::Text(text) => text.clone(),
            Self::Yes(yes) => yes_text(*yes).into(),
            Self::Day(day) => day.to_string(),
            Self::Time(at) => time_text(*at, clock),
            Self::Pick(_, name) => name.clone(),
            Self::List(all) => {
                let all: Vec<_> = all.iter().map(|v| v.shown(clock)).collect();
                all.join(", ")
            }
            Self::Bad(why) => format!("(error: {why})"),
        }
    }
}

pub(crate) fn yes_text(yes: bool) -> &'static str {
    if yes { "yes" } else { "no" }
}

fn time_text(at: Time, clock: &Clock) -> String {
    let at = clock.civil(at);
    at.map_or(String::new(), |at| {
        at.strftime("%Y-%m-%d %H:%M").to_string()
    })
}

/// A whole number without a point, where that is exact.
pub(crate) fn plain(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        return (n as i64).into();
    }
    n.into()
}

/// A number as people read it. Computers are off by a hair in the 16th digit,
/// so nobody gets to see more than 12.
pub(crate) fn number_text(n: f64, digits: Option<u8>) -> String {
    if let Some(digits) = digits {
        let out = format!("{n:.*}", digits as usize);
        let zero = out
            .trim_start_matches('-')
            .bytes()
            .all(|b| b == b'0' || b == b'.');
        return if zero {
            out.trim_start_matches('-').into()
        } else {
            out
        };
    }
    let size = n.abs().log10().ceil().clamp(-300.0, 300.0) as i32;
    let places = (12 - size).clamp(0, 15) as usize;
    let out = format!("{n:.places$}");
    let out = match out.contains('.') {
        true => out.trim_end_matches('0').trim_end_matches('.'),
        false => &out,
    };
    if out == "-0" { "0".into() } else { out.into() }
}

/// What a row has for a column. For what is worked out, nothing.
pub(crate) fn stored(field: &Field, row: &Fields, people: &People) -> Val {
    let Some(value) = row.get(field.key()).filter(|v| !v.is_null()) else {
        return Val::Empty;
    };
    val(field, value, people)
}

/// The end of a range, or its start if it has no other end.
pub(crate) fn stored_end(field: &Field, row: &Fields, people: &People) -> Val {
    let end = row.get(&field.end()).filter(|v| !v.is_null());
    end.map_or_else(|| stored(field, row, people), |end| val(field, end, people))
}

fn val(field: &Field, value: &Value, people: &People) -> Val {
    let text = |v: &Value| match v.as_str() {
        Some(id) if field.of_people() => Val::Pick(id.into(), people.name(id).into()),
        Some(text) => Val::text(text),
        None => Val::Empty,
    };
    match (field.kind, value) {
        (t, v) if t.numeric() => v.as_f64().map_or(Val::Empty, Val::num),
        (Type::Checkbox, v) => v.as_bool().map_or(Val::Empty, Val::Yes),
        (Type::MadeAt | Type::ChangedAt, v) => v.as_i64().map_or(Val::Empty, Val::Time),
        (Type::Date, Value::String(day)) => dates::day(day).map_or(Val::Empty, Val::Day),
        (Type::Date, v) => v.as_i64().map_or(Val::Empty, Val::Time),
        (t, Value::String(id)) if t.chosen() => pick(field, id),
        (t, Value::Array(all)) if t.chosen() => {
            let all = all.iter().filter_map(Value::as_str);
            Val::list(all.map(|id| pick(field, id)).collect())
        }
        (_, Value::Array(all)) => Val::list(all.iter().map(text).collect()),
        (_, v) => text(v),
    }
}

fn pick(field: &Field, id: &str) -> Val {
    // A choice that is gone still says what it was, because its ID does.
    let name = field.choice(id).map_or(id, |c| c.name.as_str());
    Val::Pick(id.to_owned(), name.to_owned())
}

/// What a row has for a column, as text. Reading that text again gives the same
/// value, except for files.
pub(crate) fn text(field: &Field, row: &Fields, clock: &Clock, people: &People) -> String {
    let main = stored(field, row, people);
    match (field.kind, &main) {
        (_, Val::Empty) => String::new(),
        (Type::Money, Val::Num(n)) => {
            let digits = field.digits.or_else(|| (n.fract() != 0.0).then_some(2));
            let currency = &field.currency;
            let out = format!("{} {currency}", number_text(*n, digits));
            out.trim_end().into()
        }
        (Type::Percent, Val::Num(n)) => format!("{}%", number_text(n * 100.0, field.digits)),
        (Type::Counter, Val::Num(n)) => format!("{}{}", field.prefix, number_text(*n, None)),
        (Type::Number, Val::Num(n)) => number_text(*n, field.digits),
        (Type::Files, _) => {
            let names = row.get(&field.about());
            let ids = row.get(&field.id).and_then(Value::as_array);
            let name = |id: &Value| {
                let id = id.as_str().unwrap_or_default();
                let name = names.and_then(|n| n[id]["name"].as_str());
                name.unwrap_or(id).to_owned()
            };
            let names: Vec<_> = ids.into_iter().flatten().map(name).collect();
            names.join(", ")
        }
        (Type::Date, _) => {
            let (start, end) = (
                main.shown(clock),
                stored_end(field, row, people).shown(clock),
            );
            match start == end || !field.has_end() {
                true => start,
                false => format!("{start} – {end}"),
            }
        }
        _ => main.shown(clock),
    }
}

/// What it takes to read what somebody typed.
#[derive(Debug, Clone)]
pub(crate) struct Reader<'a> {
    pub clock: &'a Clock,
    pub habit: Habit,
    /// Whether a comma stands before the cents.
    pub comma: bool,
    /// Everybody whose name may come up.
    pub people: &'a People,
}

/// A value on its way into a row.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Cell {
    /// The value. Null for nothing.
    pub main: Value,
    /// The end of a range, or the names of files.
    pub more: Value,
}

/// Why something does not fit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum No {
    /// There is no choice with this name yet.
    Choice(String),
    /// Anything else.
    Why(String),
}

impl No {
    pub(crate) fn why(self, field: &Field) -> String {
        match self {
            Self::Choice(name) => {
                let all: Vec<_> = field.options.iter().map(|o| o.name.as_str()).collect();
                format!("{name} is not one of {}", all.join(", "))
            }
            Self::Why(why) => why,
        }
    }
}

impl From<Value> for Cell {
    fn from(main: Value) -> Self {
        let more = Value::Null;
        Self { main, more }
    }
}

type Reading = std::result::Result<Cell, No>;

fn no(why: impl Into<String>) -> No {
    No::Why(why.into())
}

/// Reads a value for a column: the way it is stored, or any text that means the
/// same. Rows of this table are not looked up, so for a relation the caller
/// still has to.
pub(crate) fn read(field: &Field, value: &Value, by: &Reader) -> Reading {
    if !field.typed() {
        return Err(no("is worked out and cannot be typed in"));
    }
    let blank = match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    };
    if blank {
        return Ok(Cell::default());
    }
    if let (Some(id), 1) = (
        value["id"].as_str(),
        value.as_object().map_or(0, |o| o.len()),
    ) {
        return read(field, &id.into(), by);
    }
    match field.kind {
        t if t.textual() => read_text(field, value).map(Cell::from),
        t if t.numeric() => read_number(field, value, by).map(Cell::from),
        Type::Checkbox => read_yes(value).map(|yes| Value::from(yes).into()),
        Type::Date => read_date(field, value, by),
        Type::Status | Type::OneOf => {
            let mut all = read_choices(field, value)?;
            if all.len() > 1 {
                return Err(no("holds one choice"));
            }
            Ok(all.pop().map_or(Value::Null, Value::from).into())
        }
        Type::SeveralOf => read_choices(field, value).map(|all| Value::from(all).into()),
        Type::Person => {
            let mut all = Vec::new();
            for name in texts(value)?.into_iter().filter(|n| !n.is_empty()) {
                let found = by.people.find(&name);
                all.push(found.ok_or_else(|| no(format!("there is nobody called {name}")))?);
            }
            let all = unique(all.into_iter());
            if all.len() > 1 && !field.many {
                return Err(no("holds one person"));
            }
            Ok(Value::from(all).into())
        }
        Type::Link | Type::Relation => {
            let all = unique(texts(value)?.into_iter());
            let table = format!("{}#row/", field.to);
            let fits = |one: &String| match field.kind {
                Type::Link => one.starts_with("node:"),
                _ => field.inside() || one.starts_with(&table),
            };
            if let Some(wrong) = all.iter().find(|one| !fits(one)) {
                return Err(no(match field.kind {
                    Type::Link => format!("{wrong} is not a ref, such as node:k29x"),
                    _ => format!("{wrong} is not a row of the other table"),
                }));
            }
            if all.len() > 1 && field.kind == Type::Relation && !field.many {
                return Err(no("holds one row"));
            }
            Ok(Value::from(all).into())
        }
        Type::Files => read_files(value),
        _ => Err(no("cannot be typed in")),
    }
}

fn unique(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for one in all {
        if !one.is_empty() && !out.contains(&one) {
            out.push(one);
        }
    }
    out
}

/// Several texts: a list, or one text with commas.
pub(crate) fn texts(value: &Value) -> std::result::Result<Vec<String>, No> {
    let trimmed = |t: &str| t.trim().to_owned();
    match value {
        Value::String(text) => Ok(text.split([',', ';', '\n']).map(trimmed).collect()),
        Value::Array(all) => {
            let all = all
                .iter()
                .map(|v| v.as_str().or_else(|| v["id"].as_str()).map(trimmed));
            all.collect::<Option<_>>()
                .ok_or_else(|| no("must be a list of texts"))
        }
        _ => Err(no("must be a text or a list of texts")),
    }
}

fn read_text(field: &Field, value: &Value) -> std::result::Result<Value, No> {
    let text = match value {
        Value::String(text) => text.replace("\r\n", "\n"),
        Value::Bool(yes) => yes_text(*yes).into(),
        Value::Number(n) => n.to_string(),
        Value::Array(_) => texts(value)?.join(", "),
        _ => return Err(no("must be a text")),
    };
    let text = match field.kind {
        Type::LongText => text.as_str(),
        _ => text.trim(),
    };
    Ok(match field.kind {
        Type::Web => web(text).ok_or_else(|| no(format!("{text} is not a web address")))?,
        Type::Email => {
            let text = text.strip_prefix("mailto:").unwrap_or(text);
            is_email(text)
                .then(|| text.to_owned())
                .ok_or_else(|| no(format!("{text} is not a mail address")))?
        }
        Type::Phone => {
            let digits = text.bytes().filter(u8::is_ascii_digit).count();
            let marks = |c: char| c.is_ascii_digit() || " +-()./x#*\u{a0}".contains(c);
            if digits < 3 || !text.chars().all(marks) {
                return Err(no(format!("{text} is not a phone number")));
            }
            text.to_owned()
        }
        _ => text.to_owned(),
    }
    .into())
}

/// A web address that is safe to put behind a link.
pub(crate) fn web(text: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    if text.contains(char::is_whitespace) || text.contains(char::is_control) {
        return None;
    }
    if low.starts_with("http://") || low.starts_with("https://") {
        let host = text.split_once("://")?.1;
        return host
            .starts_with(char::is_alphanumeric)
            .then(|| text.to_owned());
    }
    // `example.com/page`, but not `javascript:something`.
    let host = text.split(['/', '?', '#']).next()?;
    let name = host.split(':').next()?;
    let port = host.split_once(':').map_or("1", |(_, port)| port);
    let plain = |c: char| c.is_alphanumeric() || c == '-' || c == '.';
    let end = name.rsplit_once('.')?.1;
    let fits = name.chars().all(plain)
        && name.starts_with(char::is_alphanumeric)
        && end.len() >= 2
        && end.chars().all(char::is_alphabetic)
        && port.bytes().all(|b| b.is_ascii_digit());
    fits.then(|| format!("https://{text}"))
}

pub(crate) fn is_email(text: &str) -> bool {
    let Some((name, host)) = text.split_once('@') else {
        return false;
    };
    let odd = |c: char| c.is_whitespace() || c.is_control() || "<>,;\"@".contains(c);
    !name.is_empty()
        && host.len() > 2
        && host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !text.replacen('@', "", 1).contains(odd)
}

fn read_number(field: &Field, value: &Value, by: &Reader) -> std::result::Result<Value, No> {
    let typed = value.as_str().map(str::trim);
    let (number, percent) = match value {
        Value::Bool(yes) => (f64::from(u8::from(*yes)), false),
        _ => match typed {
            Some(text) => {
                number(text, by.comma).ok_or_else(|| no(format!("{text} is not a number")))?
            }
            None => (value.as_f64().ok_or_else(|| no("must be a number"))?, false),
        },
    };
    let number = match field.kind {
        // Somebody who types 25 in a column of percentages means 25%.
        Type::Percent if percent || typed.is_some() => number / 100.0,
        _ => number,
    };
    match field.kind {
        Type::Progress if !(0.0..=100.0).contains(&number) => Err(no("goes from 0 to 100")),
        Type::Rating if number == 0.0 => Ok(Value::Null),
        Type::Rating if number.fract() != 0.0 || !(1.0..=field.max as f64).contains(&number) => {
            Err(no(format!("goes from 1 to {}", field.max)))
        }
        _ => Ok(plain(number)),
    }
}

/// Reads a number with its currency, its thousands and its cents, and whether
/// it had a percent sign.
pub(crate) fn number(text: &str, comma: bool) -> Option<(f64, bool)> {
    let text = text.trim();
    let (text, below) = match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inside) => (inside, true),
        None => (text, false),
    };
    let percent = text.ends_with('%');
    let text = text.trim_end_matches('%').trim();
    // A currency before or after: `$ 5`, `5 €`, `EUR 5`, `5 CHF`.
    let sign = |c: char| "$€£¥₹₩₽₺₴₫₪฿kr".contains(c);
    let strip = |t: &str| -> String {
        let t = t.trim();
        let code = |c: &str| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase());
        let t = match (t.get(..3), t.get(t.len().saturating_sub(3)..)) {
            (Some(start), _) if code(start) => &t[3..],
            (_, Some(end)) if code(end) => &t[..t.len() - 3],
            _ => t,
        };
        t.trim().trim_matches(sign).trim().to_owned()
    };
    let minus = text.starts_with(['-', '−']);
    let bare = strip(text.strip_prefix(['-', '−', '+']).unwrap_or(text));
    let (bare, minus) = match bare.strip_prefix(['-', '−']) {
        Some(rest) if !minus => (rest.to_owned(), true),
        _ => (bare, minus),
    };
    let mut bare: String = bare
        .chars()
        .filter(|c| !" '’\u{a0}\u{202f}_".contains(*c))
        .collect();
    let (last_comma, last_point) = (bare.rfind(','), bare.rfind('.'));
    let cents = match (last_comma, last_point) {
        (Some(c), Some(p)) => Some(if c > p { ',' } else { '.' }),
        (Some(c), None) => {
            let once = bare.matches(',').count() == 1;
            let thousands = bare.len() - c == 4 && !comma;
            (once && !thousands).then_some(',')
        }
        (None, Some(p)) => {
            let once = bare.matches('.').count() == 1;
            let thousands = bare.len() - p == 4 && comma;
            (once && !thousands).then_some('.')
        }
        _ => None,
    };
    for mark in [',', '.'] {
        if cents != Some(mark) {
            bare.retain(|c| c != mark);
        }
    }
    let bare = bare.replace(',', ".");
    let plain =
        |b: u8| b.is_ascii_digit() || b == b'.' || b == b'e' || b == b'E' || b == b'-' || b == b'+';
    if !bare.starts_with(|c: char| c.is_ascii_digit() || c == '.') || !bare.bytes().all(plain) {
        return None;
    }
    let number: f64 = bare.parse().ok()?;
    let number = if minus != below { -number } else { number };
    number.is_finite().then_some((number, percent))
}

/// Yes or no, in the words people use.
pub(crate) fn yes(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "yes" | "true" | "1" | "x" | "✓" | "✔" | "✅" | "☑" | "on" | "y" | "checked" | "done" => {
            Some(true)
        }
        "no" | "false" | "0" | "" | "off" | "n" | "☐" | "unchecked" | "-" => Some(false),
        _ => None,
    }
}

fn read_yes(value: &Value) -> std::result::Result<bool, No> {
    match value {
        Value::Bool(yes) => Some(*yes),
        Value::Number(n) => n.as_f64().map(|n| n != 0.0),
        Value::String(text) => yes(text),
        _ => None,
    }
    .ok_or_else(|| no("must be yes or no"))
}

fn read_choices(field: &Field, value: &Value) -> std::result::Result<Vec<String>, No> {
    // A name may have a comma in it, so all of it is tried first.
    if let Some(text) = value.as_str() {
        if let Some(choice) = field.choose(text) {
            return Ok(vec![choice.id.clone()]);
        }
        if field.kind != Type::SeveralOf {
            return Err(No::Choice(text.trim().to_owned()));
        }
    }
    let mut out = Vec::new();
    for name in texts(value)?.into_iter().filter(|n| !n.is_empty()) {
        let found = field.choose(&name).ok_or(No::Choice(name))?;
        if !out.contains(&found.id) {
            out.push(found.id.clone());
        }
    }
    Ok(out)
}

fn read_date(field: &Field, value: &Value, by: &Reader) -> Reading {
    let one = |value: &Value| -> std::result::Result<Value, No> {
        let wrong = || {
            no(format!(
                "{} is not a date",
                value.as_str().unwrap_or("that")
            ))
        };
        let typed = match value {
            Value::String(text) => dates::read(text, by.clock, by.habit).ok_or_else(wrong)?,
            _ => {
                let at = value.as_i64().ok_or_else(wrong)?;
                let day = by.clock.day_of(at).ok_or_else(wrong)?;
                let moment = Some(at);
                dates::Typed { day, moment }
            }
        };
        Ok(match field.time {
            true => {
                let at = typed.moment.or_else(|| by.clock.start(typed.day));
                at.ok_or_else(wrong)?.into()
            }
            false => typed.day.to_string().into(),
        })
    };
    let halves = value.as_str().and_then(|text| {
        let marks = [" – ", " — ", " → ", " to ", " - ", "–"];
        marks.iter().find_map(|mark| text.split_once(mark))
    });
    let given = |key: &str| value.get(key).filter(|v| !v.is_null());
    let (start, end) = match (halves, given("start"), given("end")) {
        (Some((a, b)), ..) => (one(&a.into())?, one(&b.into())?),
        (_, Some(a), Some(b)) => (one(a)?, one(b)?),
        (_, Some(a), None) => (one(a)?, Value::Null),
        _ => return Ok(one(value)?.into()),
    };
    if !end.is_null() && before(&end, &start) {
        return Err(no("ends before it starts"));
    }
    let more = if field.has_end() { end } else { Value::Null };
    Ok(Cell { main: start, more })
}

/// Whether one stored date comes before another.
pub(crate) fn before(a: &Value, b: &Value) -> bool {
    match (a.as_i64().zip(b.as_i64()), a.as_str().zip(b.as_str())) {
        (Some((a, b)), _) => a < b,
        (_, Some((a, b))) => a < b,
        _ => false,
    }
}

fn read_files(value: &Value) -> Reading {
    let all = match value {
        Value::Array(all) => all.clone(),
        other => vec![other.clone()],
    };
    let (mut ids, mut about) = (Vec::<Value>::new(), Fields::new());
    for one in &all {
        let id = one.as_str().or_else(|| one["blob"].as_str());
        let id = id.ok_or_else(|| no("must be uploaded first, and given by its blob"))?;
        if ids.iter().any(|known| known == id) {
            continue;
        }
        ids.push(id.into());
        let mut facts = Fields::new();
        for key in ["name", "type", "bytes"] {
            if let Some(fact) = one.get(key).filter(|f| f.is_string() || f.is_number()) {
                facts.insert(key.into(), fact.clone());
            }
        }
        if !facts.is_empty() {
            about.insert(id.into(), facts.into());
        }
    }
    let more = if about.is_empty() {
        Value::Null
    } else {
        about.into()
    };
    Ok(Cell {
        main: ids.into(),
        more,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::Record;

    fn field(kind: &str, settings: Value) -> Field {
        let mut record = Record::new("field", "f")
            .with("type", kind)
            .with("name", "F");
        record
            .fields
            .extend(settings.as_object().cloned().unwrap_or_default());
        Field::read(&record)
    }

    fn reads(field: &Field, value: Value) -> Reading {
        let clock = Clock::new(1_798_113_600_000, None).unwrap();
        let mut people = People::default();
        people.add("u7", "Dana");
        let by = Reader {
            clock: &clock,
            habit: Habit::default(),
            comma: false,
            people: &people,
        };
        read(field, &value, &by)
    }

    #[test]
    fn numbers_the_way_people_write_them() {
        for (text, means) in [
            ("1234.5", 1234.5),
            ("1,234.50", 1234.5),
            ("1.234,50 €", 1234.5),
            ("$1,234", 1234.0),
            ("EUR 12,5", 12.5),
            ("12 CHF", 12.0),
            ("-3", -3.0),
            ("$-3", -3.0),
            ("(3.50)", -3.5),
            ("1 234 567", 1_234_567.0),
            ("1'234.5", 1234.5),
            ("1e3", 1000.0),
            (".5", 0.5),
        ] {
            assert_eq!(number(text, false).map(|n| n.0), Some(means), "{text}");
        }
        assert_eq!(number("1.234", true), Some((1234.0, false)));
        assert_eq!(number("25%", false), Some((25.0, true)));
        for text in ["", "abc", "12 apples", "1-2", "--1", "e5", "€", "1.2.3.4x"] {
            assert_eq!(number(text, false), None, "{text}");
        }
    }

    #[test]
    fn nobody_sees_the_sixteenth_digit() {
        for (n, text) in [
            (0.1 + 0.2, "0.3"),
            (1e12, "1000000000000"),
            (1234.5, "1234.5"),
            (0.0, "0"),
            (-0.0, "0"),
            (1.0 / 3.0, "0.333333333333"),
            (123_456_789.125, "123456789.125"),
        ] {
            assert_eq!(number_text(n, None), text);
        }
        assert_eq!(number_text(-0.001, Some(2)), "0.00");
        assert_eq!(number_text(2.0, Some(2)), "2.00");
    }

    #[test]
    fn only_addresses_that_are_safe_to_open() {
        assert_eq!(
            web("example.com/a?b").as_deref(),
            Some("https://example.com/a?b")
        );
        assert_eq!(
            web("http://localhost:3000").as_deref(),
            Some("http://localhost:3000")
        );
        for text in [
            "javascript:alert(1)",
            "javascript:alert.com",
            "data:text/html,x",
            "hello",
            "a b.com",
            "file:///etc",
            "v1.2",
        ] {
            assert_eq!(web(text), None, "{text}");
        }
    }

    #[test]
    fn choices_by_name_by_id_and_by_an_old_name() {
        let options =
            json!([{ "id": "done", "name": "Finished" }, { "id": "a_b", "name": "A, b" }]);
        let one = field("one_of", json!({ "options": options }));
        for typed in ["done", "finished", "Done"] {
            assert_eq!(reads(&one, typed.into()).unwrap().main, "done", "{typed}");
        }
        assert_eq!(reads(&one, "Lost".into()), Err(No::Choice("Lost".into())));
        let several = field("several_of", json!({ "options": options }));
        assert_eq!(reads(&several, "A, b".into()).unwrap().main, json!(["a_b"]));
        assert_eq!(
            reads(&several, "done, finished".into()).unwrap().main,
            json!(["done"])
        );
    }

    #[test]
    fn dates_with_and_without_a_time() {
        let (day, time) = (
            field("date", Value::Null),
            field("date", json!({ "time": true })),
        );
        assert_eq!(
            reads(&day, "tomorrow 3pm".into()).unwrap().main,
            "2026-12-25"
        );
        assert_eq!(
            reads(&day, 1_798_113_600_000_i64.into()).unwrap().main,
            "2026-12-24"
        );
        assert_eq!(
            reads(&time, "2026-12-24 12:00".into()).unwrap().main,
            1_798_113_600_000_i64
        );
        let range = field("date", json!({ "range": true }));
        let read = reads(&range, "2026-12-24 – 2026-12-28".into()).unwrap();
        assert_eq!(
            (read.main, read.more),
            ("2026-12-24".into(), "2026-12-28".into())
        );
        assert!(reads(&range, "2026-12-24 to 2026-12-20".into()).is_err());
    }

    #[test]
    fn people_files_and_the_rest() {
        let person = field("person", Value::Null);
        assert_eq!(reads(&person, "@Dana".into()).unwrap().main, json!(["u7"]));
        assert!(reads(&person, json!(["u7", "Nobody"])).is_err());
        let files = field("files", Value::Null);
        let given = json!([{ "blob": "b1", "name": "plan.pdf" }, "b2", "b1"]);
        let read = reads(&files, given).unwrap();
        assert_eq!(read.main, json!(["b1", "b2"]));
        assert_eq!(read.more, json!({ "b1": { "name": "plan.pdf" } }));
        assert!(reads(&field("email", Value::Null), "dana".into()).is_err());
        assert!(reads(&field("rating", Value::Null), 6.into()).is_err());
        assert_eq!(
            reads(&field("percent", Value::Null), "25%".into())
                .unwrap()
                .main,
            0.25
        );
        assert!(reads(&field("formula", Value::Null), 6.into()).is_err());
    }
}
