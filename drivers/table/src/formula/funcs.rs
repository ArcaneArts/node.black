//! The functions a formula can use.

use super::Gives;
use super::run::{add_unit, compare, flat, number, same};
use crate::dates::{self, Clock, Habit};
use crate::value::Val;
use jiff::civil::Date;

/// One function.
#[derive(Debug)]
pub(crate) struct Func {
    pub name: &'static str,
    pub usage: &'static str,
    pub about: &'static str,
    /// What it takes. The last can be repeated if `more` says so.
    pub takes: &'static [Gives],
    pub least: usize,
    pub more: bool,
    pub gives: Gives,
    pub run: fn(&[Val], &Clock) -> Done,
}

impl PartialEq for Func {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

pub(crate) type Done = Result<Val, String>;

/// The longest text a function makes.
pub(super) const LONGEST: usize = 20_000;

macro_rules! funcs {
    ($($name:literal ($($takes:ident),* $(; $least:literal)? $(.. $more:tt)?) -> $gives:ident,
       $usage:literal, $about:literal, $run:expr;)+) => {
        pub(crate) static FUNCS: &[Func] = &[$(Func {
            name: $name,
            usage: $usage,
            about: $about,
            takes: &[$(Gives::$takes),*],
            least: funcs!(@least [$($least)?] $($takes)*),
            more: funcs!(@more $($more)?),
            gives: Gives::$gives,
            run: $run,
        },)+];
    };
    (@least [$least:literal] $($takes:ident)*) => { $least };
    (@least [] $($takes:ident)*) => { <[Gives]>::len(&[$(Gives::$takes),*]) };
    (@more) => { false };
    (@more $more:tt) => { true };
}

funcs! {
    // Numbers.
    "round" (Num, Num; 1) -> Num, "round(number, digits)", "Rounds, to whole numbers if no digits are given",
        |v, _| math2(v, 0.0, |n, d| { let p = 10f64.powi(d.clamp(-12.0, 12.0) as i32); (n * p).round() / p });
    "floor" (Num) -> Num, "floor(number)", "Rounds down", |v, _| math(v, f64::floor);
    "ceiling" (Num) -> Num, "ceiling(number)", "Rounds up", |v, _| math(v, f64::ceil);
    "abs" (Num) -> Num, "abs(number)", "Without the minus", |v, _| math(v, f64::abs);
    "sqrt" (Num) -> Num, "sqrt(number)", "The square root", |v, _| math(v, f64::sqrt);
    "number" (Any) -> Num, "number(text)", "Reads a text as a number", |v, _| match &v[0] {
        Val::Text(text) => {
            let found = crate::value::number(text, false).ok_or(format!("{text} is not a number"))?;
            Ok(Val::num(if found.1 { found.0 / 100.0 } else { found.0 }))
        }
        other => Ok(number(other)?.map_or(Val::Empty, Val::num)),
    };

    // Several at once. A list counts as everything in it, and empty values are left out.
    "sum" (Any ..more) -> Num, "sum(a, b, …)", "Adds up", |v, _| Ok(Val::num(numbers(v)?.iter().sum()));
    "average" (Any ..more) -> Num, "average(a, b, …)", "The average of what is there", |v, _| {
        let all = numbers(v)?;
        Ok(if all.is_empty() { Val::Empty } else { Val::num(all.iter().sum::<f64>() / all.len() as f64) })
    };
    "min" (Any ..more) -> Any, "min(a, b, …)", "The lowest or earliest", |v, c| most(v, c, std::cmp::Ordering::Less);
    "max" (Any ..more) -> Any, "max(a, b, …)", "The highest or latest", |v, c| most(v, c, std::cmp::Ordering::Greater);
    "count" (Any ..more) -> Num, "count(a, b, …)", "How many are not empty", |v, _| Ok(Val::Num(flat(v).len() as f64));
    "has" (Any, Any) -> Yes, "has(list, value)", "Whether a list has something, or a text has a word", |v, c| {
        Ok(Val::Yes(match (&v[0], &v[1]) {
            (Val::Text(text), part) => text.to_lowercase().contains(&part.shown(c).to_lowercase()),
            (list, one) => flat(std::slice::from_ref(list)).iter().any(|v| same(v, one, c)),
        }))
    };
    "first" (Any) -> Any, "first(list)", "The first in a list", |v, _| Ok(flat(v).first().map_or(Val::Empty, |v| (*v).clone()));
    "last" (Any) -> Any, "last(list)", "The last in a list", |v, _| Ok(flat(v).last().map_or(Val::Empty, |v| (*v).clone()));

    // Conditions.
    "empty" (Any) -> Yes, "empty(value)", "Whether there is nothing", |v, _| Ok(Val::Yes(v[0].is_empty()));
    "filled" (Any) -> Yes, "filled(value)", "Whether there is something", |v, _| Ok(Val::Yes(!v[0].is_empty()));

    // Texts.
    "text" (Any) -> Text, "text(value)", "Anything as a text", |v, c| Ok(Val::text(v[0].shown(c)));
    "join" (Text, Any ..more) -> Text, "join(\", \", a, b, …)", "Puts texts together, with something in between", |v, c| {
        let all: Vec<_> = flat(&v[1..]).iter().map(|v| v.shown(c)).collect();
        long(all.join(&v[0].shown(c)))
    };
    "upper" (Text) -> Text, "upper(text)", "In capitals", |v, c| long(v[0].shown(c).to_uppercase());
    "lower" (Text) -> Text, "lower(text)", "In small letters", |v, c| long(v[0].shown(c).to_lowercase());
    "trim" (Text) -> Text, "trim(text)", "Without spaces around it", |v, c| Ok(Val::text(v[0].shown(c).trim()));
    "length" (Text) -> Num, "length(text)", "How many letters", |v, c| Ok(Val::Num(v[0].shown(c).chars().count() as f64));
    "left" (Text, Num) -> Text, "left(text, count)", "The first letters", |v, c| part(&v[0].shown(c), 0.0, whole(&v[1])?);
    "right" (Text, Num) -> Text, "right(text, count)", "The last letters", |v, c| {
        let (text, count) = (v[0].shown(c), whole(&v[1])?);
        part(&text, (text.chars().count() as f64 - count).max(0.0), count)
    };
    "middle" (Text, Num, Num) -> Text, "middle(text, start, count)", "Letters from the middle, counted from 1", |v, c| {
        part(&v[0].shown(c), (whole(&v[1])? - 1.0).max(0.0), whole(&v[2])?)
    };
    "replace" (Text, Text, Text) -> Text, "replace(text, old, new)", "Swaps one word for another", |v, c| {
        let (text, old, new) = (v[0].shown(c), v[1].shown(c), v[2].shown(c));
        if old.is_empty() { return Ok(Val::text(text)); }
        if text.matches(&old).count().saturating_mul(new.len()) > LONGEST { return Err("is too long".into()); }
        long(text.replace(&old, &new))
    };
    "starts" (Text, Text) -> Yes, "starts(text, start)", "Whether a text starts with another", |v, c| {
        Ok(Val::Yes(v[0].shown(c).to_lowercase().starts_with(&v[1].shown(c).to_lowercase())))
    };
    "ends" (Text, Text) -> Yes, "ends(text, end)", "Whether a text ends with another", |v, c| {
        Ok(Val::Yes(v[0].shown(c).to_lowercase().ends_with(&v[1].shown(c).to_lowercase())))
    };

    // Dates.
    "today" () -> Day, "today()", "The day it is", |_, c| Ok(Val::Day(c.today()));
    "now" () -> Time, "now()", "This moment", |_, c| Ok(Val::Time(c.now));
    "date" (Any, Num, Num; 1) -> Day, "date(year, month, day)", "Makes a date, or reads one from a text", |v, c| match v {
        [Val::Empty] => Ok(Val::Empty),
        [Val::Text(text)] => {
            let found = dates::read(text, c, Habit::default());
            found.map(|t| Val::Day(t.day)).ok_or(format!("{text} is not a date"))
        }
        [one] => Ok(day(one, c)?.map_or(Val::Empty, Val::Day)),
        [y, m, d] => {
            let (Some(y), Some(m), Some(d)) = (number(y)?, number(m)?, number(d)?) else { return Ok(Val::Empty) };
            let fits = (1.0..=9999.0).contains(&y) && (1.0..=12.0).contains(&m) && (1.0..=31.0).contains(&d);
            let found = fits.then(|| Date::new(y as i16, m as i8, d as i8).ok()).flatten();
            found.map(Val::Day).ok_or("there is no such day".into())
        }
        _ => Err("needs a year, a month and a day".into()),
    };
    "year" (Day) -> Num, "year(date)", "The year", |v, c| on(v, c, |d| f64::from(d.year()));
    "month" (Day) -> Num, "month(date)", "The month, from 1 to 12", |v, c| on(v, c, |d| f64::from(d.month()));
    "day" (Day) -> Num, "day(date)", "The day of the month", |v, c| on(v, c, |d| f64::from(d.day()));
    "weekday" (Day) -> Num, "weekday(date)", "1 is Monday, 7 is Sunday", |v, c| {
        on(v, c, |d| f64::from(d.weekday().to_monday_one_offset()))
    };
    "week" (Day) -> Num, "week(date)", "The number of the week", |v, c| on(v, c, |d| f64::from(d.iso_week_date().week()));
    "hour" (Time) -> Num, "hour(time)", "The hour, from 0 to 23", |v, c| clock(v, c, |t| f64::from(t.hour()));
    "minute" (Time) -> Num, "minute(time)", "The minute", |v, c| clock(v, c, |t| f64::from(t.minute()));
    "add" (Day, Num, Text) -> Any, "add(date, 2, \"weeks\")", "A date some days, weeks, months, years, hours or minutes later", |v, c| {
        let Some(n) = number(&v[1])? else { return Ok(v[0].clone()) };
        add_unit(&v[0], n, &v[2].shown(c), c)
    };
    "between" (Day, Day, Text; 2) -> Num, "between(start, end, \"days\")", "How many days, weeks, months or years from one date to another", |v, c| {
        let (Some(a), Some(b)) = (day(&v[0], c)?, day(&v[1], c)?) else { return Ok(Val::Empty) };
        let unit = v.get(2).map_or("days".into(), |u| u.shown(c).to_lowercase());
        let days = dates::days_between(a, b);
        // Whole months: from the 31st to the 30th is not a month yet.
        let months = || {
            let months = (i64::from(b.year()) - i64::from(a.year())) * 12 + i64::from(b.month()) - i64::from(a.month());
            let short = if b >= a { b.day() < a.day() } else { b.day() > a.day() };
            months - i64::from(short) * if b >= a { 1 } else { -1 }
        };
        Ok(Val::Num(match unit.trim_end_matches('s') {
            "day" => days,
            "week" => days / 7,
            "month" => months(),
            "year" => months() / 12,
            _ => return Err(format!("{unit} is not days, weeks, months or years")),
        } as f64))
    };
    "start" (Day, Text) -> Day, "start(date, \"month\")", "The first day of its week, month or year", |v, c| period(v, c, false);
    "end" (Day, Text) -> Day, "end(date, \"month\")", "The last day of its week, month or year", |v, c| period(v, c, true);
    "format" (Day, Text) -> Text, "format(date, \"D MMM YYYY\")", "A date as a text, the way you want it", |v, c| {
        let at = match &v[0] {
            Val::Empty => return Ok(Val::Empty),
            Val::Time(at) => c.civil(*at),
            Val::Day(day) => Some(day.at(0, 0, 0, 0)),
            _ => None,
        };
        written(at.ok_or("is not a date")?, &v[1].shown(c))
    };
}

fn long(text: String) -> Done {
    match text.len() > LONGEST {
        true => Err("is too long".into()),
        false => Ok(Val::text(text)),
    }
}

fn math(v: &[Val], run: fn(f64) -> f64) -> Done {
    Ok(number(&v[0])?.map_or(Val::Empty, |n| Val::num(run(n))))
}

fn math2(v: &[Val], other: f64, run: fn(f64, f64) -> f64) -> Done {
    let second = v.get(1).map(number).transpose()?.flatten();
    Ok(number(&v[0])?.map_or(Val::Empty, |n| Val::num(run(n, second.unwrap_or(other)))))
}

fn whole(v: &Val) -> Result<f64, String> {
    Ok(number(v)?.unwrap_or_default().trunc().max(0.0))
}

fn part(text: &str, from: f64, count: f64) -> Done {
    let letters = text.chars().skip(from as usize).take(count as usize);
    Ok(Val::text(letters.collect::<String>()))
}

fn numbers(v: &[Val]) -> Result<Vec<f64>, String> {
    let all = flat(v)
        .into_iter()
        .map(|v| Ok(number(v)?.unwrap_or_default()));
    all.collect()
}

fn most(v: &[Val], c: &Clock, wanted: std::cmp::Ordering) -> Done {
    let mut best: Option<&Val> = None;
    for one in flat(v) {
        let better = match best {
            None => true,
            Some(best) => compare(one, best, c).ok_or("cannot compare these")? == wanted,
        };
        if better {
            best = Some(one);
        }
    }
    Ok(best.cloned().unwrap_or(Val::Empty))
}

/// The day something is on.
pub(super) fn day(v: &Val, c: &Clock) -> Result<Option<Date>, String> {
    match v {
        Val::Empty => Ok(None),
        Val::Day(day) => Ok(Some(*day)),
        Val::Time(at) => Ok(c.day_of(*at)),
        other => Err(format!("{} is not a date", other.shown(c))),
    }
}

fn on(v: &[Val], c: &Clock, run: fn(Date) -> f64) -> Done {
    Ok(day(&v[0], c)?.map_or(Val::Empty, |d| Val::Num(run(d))))
}

fn clock(v: &[Val], c: &Clock, run: fn(jiff::civil::DateTime) -> f64) -> Done {
    match &v[0] {
        Val::Time(at) => Ok(c.civil(*at).map_or(Val::Empty, |t| Val::Num(run(t)))),
        Val::Empty => Ok(Val::Empty),
        Val::Day(_) => Ok(Val::Num(0.0)),
        _ => Err("is not a time".into()),
    }
}

fn period(v: &[Val], c: &Clock, end: bool) -> Done {
    let Some(day) = day(&v[0], c)? else {
        return Ok(Val::Empty);
    };
    let unit = v[1].shown(c).to_lowercase();
    let found = dates::period(unit.trim_end_matches('s'), day);
    let (first, after) = found.ok_or(format!("{unit} is not a week, a month or a year"))?;
    let last = dates::add_days(after, -1).ok_or("is too far away")?;
    Ok(Val::Day(if end { last } else { first }))
}

fn written(at: jiff::civil::DateTime, pattern: &str) -> Done {
    const PARTS: [(&str, &str); 12] = [
        ("YYYY", "%Y"),
        ("YY", "%y"),
        ("MMMM", "%B"),
        ("MMM", "%b"),
        ("MM", "%m"),
        ("M", "%-m"),
        ("DDDD", "%A"),
        ("DDD", "%a"),
        ("DD", "%d"),
        ("D", "%-d"),
        ("HH", "%H"),
        ("mm", "%M"),
    ];
    if pattern.len() > 200 {
        return Err("has a pattern that is too long".into());
    }
    let (mut out, mut rest) = (String::new(), pattern);
    while let Some(c) = rest.chars().next() {
        match PARTS.iter().find(|(name, _)| rest.starts_with(name)) {
            Some((name, code)) => {
                out += &at.strftime(code).to_string();
                rest = &rest[name.len()..];
            }
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    Ok(Val::text(out))
}
