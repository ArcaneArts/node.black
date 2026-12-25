//! Days, moments, and what people type when they mean one.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ToSpan};
use nbk_driver::{Error, Result, Time};

/// What time it is, and where. Two people in different places can be on
/// different days.
#[derive(Debug, Clone)]
pub(crate) struct Clock {
    pub now: Time,
    pub zone: TimeZone,
}

const MINUTE: Time = 60_000;
pub(crate) const DAY: Time = 24 * 60 * MINUTE;

impl Clock {
    /// A clock in a zone such as `Europe/Berlin`. Without one, UTC.
    pub(crate) fn new(now: Time, zone: Option<&str>) -> Result<Self> {
        let zone = match zone.filter(|z| !z.is_empty()) {
            Some(name) => TimeZone::get(name)
                .map_err(|_| Error::bad_input("zone", format!("{name} is not a time zone")))?,
            None => TimeZone::UTC,
        };
        Ok(Self { now, zone })
    }
    /// A clock where nobody is anywhere in particular.
    pub(crate) fn utc(now: Time) -> Self {
        let zone = TimeZone::UTC;
        Self { now, zone }
    }
    pub(crate) fn today(&self) -> Date {
        self.day_of(self.now).unwrap_or_default()
    }
    /// The day a moment is on, here.
    pub(crate) fn day_of(&self, at: Time) -> Option<Date> {
        Some(self.civil(at)?.date())
    }
    /// What the calendar and the clock say at a moment, here.
    pub(crate) fn civil(&self, at: Time) -> Option<jiff::civil::DateTime> {
        let at = Timestamp::from_millisecond(at).ok()?;
        Some(at.to_zoned_datetime(self.zone.clone()).datetime())
    }
    /// The moment a day has a certain time, here.
    pub(crate) fn at(&self, day: Date, hour: i8, minute: i8) -> Option<Time> {
        if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
            return None;
        }
        let at = day
            .at(hour, minute, 0, 0)
            .to_zoned_datetime(self.zone.clone())
            .ok()?;
        Some(at.timestamp().as_millisecond())
    }
    /// The moment a day starts, here.
    pub(crate) fn start(&self, day: Date) -> Option<Time> {
        self.at(day, 0, 0)
    }
}

/// Reads a day as it is stored: `2026-12-24`.
pub(crate) fn day(text: &str) -> Option<Date> {
    let part = |range: std::ops::Range<usize>| {
        let part = text.get(range)?;
        let digits = part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse::<i16>().ok())?
    };
    let marks = text.len() == 10 && text.get(4..5) == Some("-") && text.get(7..8) == Some("-");
    if !marks {
        return None;
    }
    Date::new(part(0..4)?, part(5..7)? as i8, part(8..10)? as i8).ok()
}

pub(crate) fn add_days(day: Date, days: i64) -> Option<Date> {
    day.checked_add(Span::new().try_days(days).ok()?).ok()
}

pub(crate) fn days_between(a: Date, b: Date) -> i64 {
    a.duration_until(b).as_hours() / 24
}

/// What somebody typed for a date: a day, and a moment if they gave a time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Typed {
    pub day: Date,
    pub moment: Option<Time>,
}

/// How to read a date that could be two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Habit {
    /// `3/4/2026` is in March, as in the United States.
    pub month_first: bool,
    /// Do not accept words such as `tomorrow`. For guessing what a column holds.
    pub strict: bool,
}

/// Reads a date in the ways people write one.
pub(crate) fn read(text: &str, clock: &Clock, habit: Habit) -> Option<Typed> {
    let text = text.trim();
    if text.is_empty() || text.len() > 60 {
        return None;
    }
    if let Some(day) = day(text) {
        return Some(Typed { day, moment: None });
    }
    if let Ok(at) = text.parse::<Timestamp>() {
        let moment = at.as_millisecond();
        let day = clock.day_of(moment)?;
        return Some(Typed {
            day,
            moment: Some(moment),
        });
    }
    let mut low = text
        .to_lowercase()
        .replace([',', '\u{a0}', '\u{202f}'], " ");
    // `2026-12-24T15:00`
    if let Some(at) = low
        .find('t')
        .filter(|at| *at == 10 && day(&low[..10]).is_some())
    {
        low.replace_range(at..=at, " ");
    }
    let mut words: Vec<&str> = low.split_whitespace().collect();
    words.retain(|w| !["at", "on", "the", "of"].contains(w));
    let time = take_time(&mut words);
    let day = if words.is_empty() && time.is_some() && !habit.strict {
        clock.today()
    } else {
        read_day(&words, clock, habit)?
    };
    let moment = match time {
        Some((hour, minute)) => Some(clock.at(day, hour, minute)?),
        None if words == ["now"] => Some(clock.now),
        None => None,
    };
    Some(Typed { day, moment })
}

/// Takes the time out of what was typed: `15:00`, `3pm`, `3:30 pm`.
fn take_time(words: &mut Vec<&str>) -> Option<(i8, i8)> {
    for i in 0..words.len() {
        let mut word = words[i];
        let mut used = 1;
        let mut half = ["am", "pm"].into_iter().find(|h| word.ends_with(h));
        if half.is_some() {
            word = &word[..word.len() - 2];
        } else if let Some(next) = words.get(i + 1).filter(|n| ["am", "pm"].contains(*n)) {
            half = Some(*next);
            used = 2;
        }
        let mut parts = word.split(':');
        let hour: Option<i8> = parts.next().and_then(|h| h.parse().ok());
        let minute = parts.next().map(str::parse::<i8>);
        let (Some(mut hour), true) = (hour, half.is_some() || minute.is_some()) else {
            continue;
        };
        let minute = minute.unwrap_or(Ok(0)).ok()?;
        match half {
            Some(_) if !(1..=12).contains(&hour) => return None,
            Some("am") if hour == 12 => hour = 0,
            Some("pm") if hour != 12 => hour += 12,
            _ => {}
        }
        words.drain(i..i + used);
        return Some((hour, minute));
    }
    None
}

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const WEEK: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

/// The weekday with this name, or with this start of at least three letters.
fn weekday(word: &str) -> Option<Weekday> {
    let found = WEEK
        .iter()
        .find(|(name, _)| word.len() >= 3 && name.starts_with(word));
    found.map(|(_, day)| *day)
}

fn read_day(words: &[&str], clock: &Clock, habit: Habit) -> Option<Date> {
    let today = clock.today();
    if !habit.strict
        && let Some(day) = in_words(words, today)
    {
        return Some(day);
    }
    if let [one] = words
        && let Some(day) = in_numbers(one, habit)
    {
        return Some(day);
    }
    // `24 Dec 2026`, `Dec 24`, `December 24th 2026`
    let (mut month, mut numbers) = (None, Vec::new());
    for word in words {
        let word = word.trim_end_matches('.');
        let named = MONTHS
            .iter()
            .position(|m| word.len() >= 3 && m.starts_with(word));
        match named {
            Some(at) if month.is_none() => month = Some(at as i8 + 1),
            Some(_) => return None,
            None => {
                let ends = ["st", "nd", "rd", "th"];
                let bare = ends
                    .iter()
                    .find_map(|e| word.strip_suffix(e))
                    .unwrap_or(word);
                numbers.push(bare.parse::<i16>().ok()?);
            }
        }
    }
    let (day, year) = match numbers[..] {
        [day] => (day, today.year()),
        [day, year] if day <= 31 => (day, full_year(year)),
        [year, day] => (day, year),
        _ => return None,
    };
    Date::new(year, month?, i8::try_from(day).ok()?).ok()
}

fn in_words(words: &[&str], today: Date) -> Option<Date> {
    let shift = |n: i64, unit: &str| {
        let unit = unit.trim_end_matches('s');
        let span = match unit {
            "day" | "d" => Span::new().try_days(n),
            "week" | "w" => Span::new().try_weeks(n),
            "month" => Span::new().try_months(n),
            "year" => Span::new().try_years(n),
            _ => return None,
        };
        today.checked_add(span.ok()?).ok()
    };
    match words {
        ["today" | "now"] => Some(today),
        ["tomorrow" | "tmr"] => add_days(today, 1),
        ["yesterday"] => add_days(today, -1),
        ["next", unit] if shift(1, unit).is_some() => shift(1, unit),
        ["last", unit] if shift(-1, unit).is_some() => shift(-1, unit),
        ["in", n, unit] => shift(n.parse().ok()?, unit),
        [n, unit, "ago"] => shift(-n.parse::<i64>().ok()?, unit),
        [name] | ["next" | "this", name] if weekday(name).is_some() => {
            let days = days_until(today.weekday(), weekday(name)?);
            add_days(today, if days == 0 { 7 } else { days })
        }
        [one] => {
            let n = one.strip_prefix("today")?;
            add_days(today, n.trim_start_matches('+').parse().ok()?)
        }
        _ => None,
    }
}

fn days_until(from: Weekday, to: Weekday) -> i64 {
    let at = |day: Weekday| i64::from(day.to_monday_zero_offset());
    (at(to) - at(from)).rem_euclid(7)
}

fn full_year(year: i16) -> i16 {
    match year {
        0..=69 => 2000 + year,
        70..=99 => 1900 + year,
        _ => year,
    }
}

/// `2026-12-24`, `24.12.2026`, `12/24/26`
fn in_numbers(text: &str, habit: Habit) -> Option<Date> {
    let mark = ['-', '/', '.'].into_iter().find(|m| text.contains(*m))?;
    let parts: Vec<_> = text.trim_end_matches('.').split(mark).collect();
    let [a, b, c] = parts[..] else {
        return None;
    };
    let number = |t: &str| (t.len() <= 4).then(|| t.parse::<i16>().ok()).flatten();
    let (x, y, z) = (number(a)?, number(b)?, number(c)?);
    let small = |n: i16| i8::try_from(n).ok();
    if a.len() == 4 {
        return Date::new(x, small(y)?, small(z)?).ok();
    }
    if c.len() == 3 || c.len() == 1 {
        return None;
    }
    // A point is only used where the day comes first.
    let month_first = habit.month_first && mark != '.';
    let (day, month) = if month_first { (y, x) } else { (x, y) };
    Date::new(full_year(z), small(month)?, small(day)?).ok()
}

/// The days a word such as `week` or `month-1` stands for, from the first up to
/// but without the last.
pub(crate) fn period(word: &str, today: Date) -> Option<(Date, Date)> {
    let at = word.find(['+', '-']).unwrap_or(word.len());
    let (unit, shift) = word.split_at(at);
    let shift: i64 = match shift {
        "" => 0,
        n => n.trim_start_matches('+').parse().ok()?,
    };
    let (first, span) = match unit {
        "day" => (today, Span::new().try_days(shift).ok()?),
        "week" => {
            let back = i64::from(today.weekday().to_monday_zero_offset());
            (add_days(today, -back)?, Span::new().try_weeks(shift).ok()?)
        }
        "month" => (today.first_of_month(), Span::new().try_months(shift).ok()?),
        "year" => (today.first_of_year(), Span::new().try_years(shift).ok()?),
        _ => return None,
    };
    let first = first.checked_add(span).ok()?;
    let one = match unit {
        "day" => 1.day(),
        "week" => 1.week(),
        "month" => 1.month(),
        _ => 1.year(),
    };
    Some((first, first.checked_add(one).ok()?))
}

/// How something repeats: the part of an RRULE that makes sense for a task.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Repeat {
    unit: Unit,
    every: i64,
    /// Weekdays, with which one of the month: 0 for all, -1 for the last.
    days: Vec<(i8, Weekday)>,
    /// The day of the month it is meant to be on, even if this month is short.
    month_day: Option<i8>,
    until: Option<Date>,
    count: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Day,
    Week,
    Month,
    Year,
}

const SHORT: [(&str, Weekday); 7] = [
    ("MO", Weekday::Monday),
    ("TU", Weekday::Tuesday),
    ("WE", Weekday::Wednesday),
    ("TH", Weekday::Thursday),
    ("FR", Weekday::Friday),
    ("SA", Weekday::Saturday),
    ("SU", Weekday::Sunday),
];

impl Repeat {
    /// Reads a rule: `FREQ=WEEKLY;BYDAY=MO,TH`, or a word such as `weekly`.
    pub(crate) fn read(text: &str) -> std::result::Result<Self, String> {
        let rule = match text.trim().to_lowercase().as_str() {
            "daily" | "every day" => "FREQ=DAILY".into(),
            "weekly" | "every week" => "FREQ=WEEKLY".into(),
            "monthly" | "every month" => "FREQ=MONTHLY".into(),
            "yearly" | "every year" => "FREQ=YEARLY".into(),
            "weekdays" | "every weekday" => "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR".into(),
            other => other.to_uppercase(),
        };
        let rule = rule.trim_start_matches("RRULE:");
        let mut out = Self {
            unit: Unit::Day,
            every: 1,
            days: Vec::new(),
            month_day: None,
            until: None,
            count: None,
        };
        let mut unit = None;
        for part in rule.split(';').filter(|p| !p.is_empty()) {
            let wrong = || format!("{part} is not a way to repeat that tables know");
            let (key, value) = part.split_once('=').ok_or_else(wrong)?;
            match key {
                "FREQ" => {
                    unit = Some(match value {
                        "DAILY" => Unit::Day,
                        "WEEKLY" => Unit::Week,
                        "MONTHLY" => Unit::Month,
                        "YEARLY" => Unit::Year,
                        _ => return Err(wrong()),
                    });
                }
                "INTERVAL" => {
                    let every = value.parse().ok().filter(|n| (1..=366).contains(n));
                    out.every = every.ok_or_else(wrong)?;
                }
                "BYDAY" => {
                    for one in value.split(',') {
                        let at = one
                            .len()
                            .checked_sub(2)
                            .filter(|at| one.is_char_boundary(*at));
                        let (nth, name) = one.split_at(at.ok_or_else(wrong)?);
                        let nth: i8 = match nth {
                            "" => 0,
                            n => n.parse().map_err(|_| wrong())?,
                        };
                        let day = SHORT.iter().find(|(s, _)| *s == name);
                        let day = day.filter(|_| (-1..=4).contains(&nth)).ok_or_else(wrong)?;
                        out.days.push((nth, day.1));
                    }
                }
                "BYMONTHDAY" => {
                    let day = value.parse().ok().filter(|n| (1..=31).contains(n));
                    out.month_day = Some(day.ok_or_else(wrong)?);
                }
                "UNTIL" => {
                    let day = value.get(..8).filter(|d| d.is_ascii());
                    let day = day.map(|d| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]));
                    out.until = Some(day.and_then(|d| self::day(&d)).ok_or_else(wrong)?);
                }
                "COUNT" => out.count = Some(value.parse().map_err(|_| wrong())?),
                "WKST" if value == "MO" => {}
                _ => return Err(wrong()),
            }
        }
        out.unit = unit.ok_or("does not say how often")?;
        let by_day = out.unit == Unit::Month || out.unit == Unit::Week;
        if !out.days.is_empty() && !by_day {
            return Err("weekdays only go with weeks and months".into());
        }
        Ok(out)
    }

    /// The rule as it is stored.
    pub(crate) fn write(&self) -> String {
        let unit = match self.unit {
            Unit::Day => "DAILY",
            Unit::Week => "WEEKLY",
            Unit::Month => "MONTHLY",
            Unit::Year => "YEARLY",
        };
        let mut out = format!("FREQ={unit}");
        if self.every > 1 {
            out += &format!(";INTERVAL={}", self.every);
        }
        if !self.days.is_empty() {
            let days = self.days.iter().map(|(nth, day)| {
                let name = SHORT
                    .iter()
                    .find(|(_, d)| d == day)
                    .map_or("MO", |(s, _)| s);
                match nth {
                    0 => name.to_owned(),
                    nth => format!("{nth}{name}"),
                }
            });
            out += &format!(";BYDAY={}", days.collect::<Vec<_>>().join(","));
        }
        if let Some(day) = self.month_day {
            out += &format!(";BYMONTHDAY={day}");
        }
        if let Some(until) = self.until {
            out += &format!(";UNTIL={}", until.strftime("%Y%m%d"));
        }
        if let Some(count) = self.count {
            out += &format!(";COUNT={count}");
        }
        out
    }

    /// Remembers the day of the month, so that something on the 31st comes back
    /// to the 31st after a short month.
    pub(crate) fn starting(mut self, first: Date) -> Self {
        if self.unit == Unit::Month && self.days.is_empty() && self.month_day.is_none() {
            self.month_day = Some(first.day());
        }
        self
    }

    /// The next day after `after` that is not before `today`, and the rule that
    /// is left from there. Nothing if it has come to an end.
    pub(crate) fn next(&self, after: Date, today: Date) -> Option<(Date, Self)> {
        let mut left = self.clone();
        let mut day = after;
        // Enough for something daily that was forgotten for 25 years.
        for _ in 0..10_000 {
            day = self.step(day)?;
            if let Some(count) = left.count {
                left.count = Some(count.checked_sub(1).filter(|n| *n > 0)?);
            }
            if self.until.is_some_and(|until| day > until) {
                return None;
            }
            if day >= today {
                return Some((day, left));
            }
        }
        None
    }

    fn step(&self, day: Date) -> Option<Date> {
        match self.unit {
            Unit::Day => add_days(day, self.every),
            Unit::Week if self.days.is_empty() => add_days(day, 7 * self.every),
            Unit::Week => {
                let monday = |d: Date| add_days(d, -i64::from(d.weekday().to_monday_zero_offset()));
                let this = monday(day)?;
                (1..=7 * self.every + 7).find_map(|n| {
                    let next = add_days(day, n)?;
                    let weeks = days_between(this, monday(next)?) / 7;
                    let fits = self.days.iter().any(|(_, d)| *d == next.weekday());
                    (fits && weeks % self.every == 0).then_some(next)
                })
            }
            Unit::Month => (0..=12).find_map(|n| {
                let span = Span::new().try_months(n * self.every).ok()?;
                let month = day.first_of_month().checked_add(span).ok()?;
                let last = month.days_in_month();
                let mut found: Vec<Date> = Vec::new();
                if self.days.is_empty() {
                    let on = self.month_day.unwrap_or(day.day()).min(last);
                    found.extend(Date::new(month.year(), month.month(), on));
                }
                for (nth, weekday) in &self.days {
                    match nth {
                        0 => found.extend(
                            (1..=5).filter_map(|n| month.nth_weekday_of_month(n, *weekday).ok()),
                        ),
                        nth => found.extend(month.nth_weekday_of_month(*nth, *weekday)),
                    }
                }
                found.into_iter().filter(|d| *d > day).min()
            }),
            Unit::Year => day
                .checked_add(Span::new().try_years(self.every).ok()?)
                .ok(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thursday, 24 December 2026, noon.
    const NOON: Time = 1_798_113_600_000;

    fn clock() -> Clock {
        Clock::new(NOON, None).unwrap()
    }
    fn typed(text: &str) -> Option<String> {
        let found = read(text, &clock(), Habit::default())?;
        Some(match found.moment {
            Some(at) => clock().civil(at)?.strftime("%Y-%m-%d %H:%M").to_string(),
            None => found.day.to_string(),
        })
    }

    #[test]
    fn dates_the_way_people_write_them() {
        for (text, means) in [
            ("2026-12-24", "2026-12-24"),
            ("24.12.2026", "2026-12-24"),
            ("24/12/26", "2026-12-24"),
            ("Dec 24, 2026", "2026-12-24"),
            ("24 December", "2026-12-24"),
            ("1st of March 2027", "2027-03-01"),
            ("today", "2026-12-24"),
            ("tomorrow", "2026-12-25"),
            ("friday", "2026-12-25"),
            ("thursday", "2026-12-31"),
            ("next week", "2026-12-31"),
            ("in 3 days", "2026-12-27"),
            ("today-7", "2026-12-17"),
            ("tomorrow at 3pm", "2026-12-25 15:00"),
            ("2026-12-24 09:30", "2026-12-24 09:30"),
            ("2026-12-24T09:30", "2026-12-24 09:30"),
            ("2026-12-24T09:30:00Z", "2026-12-24 09:30"),
            ("Dec 24 2026 12:15 am", "2026-12-24 00:15"),
        ] {
            assert_eq!(typed(text).as_deref(), Some(means), "{text}");
        }
        for text in [
            "",
            "2026",
            "12",
            "31.2.2026",
            "soon",
            "1.5",
            "25:00",
            "Mayor",
            "may be",
        ] {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    #[test]
    fn the_day_depends_on_where_you_are() {
        let late = NOON + 11 * 60 * MINUTE;
        let berlin = Clock::new(late, Some("Europe/Berlin")).unwrap();
        assert_eq!(berlin.today().to_string(), "2026-12-25");
        let new_york = Clock::new(late, Some("America/New_York")).unwrap();
        assert_eq!(new_york.today().to_string(), "2026-12-24");
        assert!(Clock::new(late, Some("Mars/Base")).is_err());
    }

    #[test]
    fn repeats() {
        let next = |rule: &str, after: &str| {
            let rule = Repeat::read(rule).unwrap();
            let next = rule.next(day(after).unwrap(), day(after).unwrap());
            next.map(|(day, _)| day.to_string())
        };
        for (rule, after, then) in [
            ("daily", "2026-12-31", "2027-01-01"),
            ("FREQ=DAILY;INTERVAL=3", "2026-12-24", "2026-12-27"),
            ("weekly", "2026-12-24", "2026-12-31"),
            ("weekdays", "2026-12-25", "2026-12-28"),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH",
                "2026-12-24",
                "2027-01-04",
            ),
            (
                "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH",
                "2026-12-21",
                "2026-12-24",
            ),
            ("FREQ=MONTHLY;BYMONTHDAY=31", "2027-01-31", "2027-02-28"),
            ("FREQ=MONTHLY;BYMONTHDAY=31", "2027-02-28", "2027-03-31"),
            ("FREQ=MONTHLY;BYDAY=1MO", "2026-12-24", "2027-01-04"),
            ("FREQ=MONTHLY;BYDAY=-1FR", "2026-12-24", "2026-12-25"),
            ("yearly", "2026-12-24", "2027-12-24"),
        ] {
            assert_eq!(
                next(rule, after).as_deref(),
                Some(then),
                "{rule} after {after}"
            );
        }
        assert_eq!(next("FREQ=DAILY;UNTIL=20261224", "2026-12-24"), None);
        assert_eq!(next("FREQ=DAILY;COUNT=1", "2026-12-24"), None);
        for wrong in [
            "",
            "sometimes",
            "FREQ=HOURLY",
            "FREQ=DAILY;BYDAY=MO",
            "FREQ=WEEKLY;BYDAY=é",
        ] {
            assert!(Repeat::read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn what_was_forgotten_comes_back_today_and_not_ten_times() {
        let rule = Repeat::read("FREQ=DAILY;COUNT=20").unwrap();
        let (next, left) = rule
            .next(day("2026-12-14").unwrap(), clock().today())
            .unwrap();
        assert_eq!(next.to_string(), "2026-12-24");
        assert_eq!(left.write(), "FREQ=DAILY;COUNT=10");
    }

    #[test]
    fn periods() {
        let of = |word| period(word, clock().today()).map(|(a, b)| format!("{a} {b}"));
        assert_eq!(of("week").as_deref(), Some("2026-12-21 2026-12-28"));
        assert_eq!(of("month+1").as_deref(), Some("2027-01-01 2027-02-01"));
        assert_eq!(of("year-1").as_deref(), Some("2025-01-01 2026-01-01"));
        assert_eq!(of("decade"), None);
    }
}
