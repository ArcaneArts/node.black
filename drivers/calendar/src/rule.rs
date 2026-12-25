//! How something repeats, in the words every calendar uses: the RRULE of
//! [RFC 5545](https://www.rfc-editor.org/rfc/rfc5545#section-3.3.10), such as
//! `FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE`.
//!
//! This reads, writes and changes a rule. [`walk`](crate::walk) says when it
//! falls.

use crate::days;
use jiff::civil::{Date, DateTime};
use jiff::{Timestamp, tz::TimeZone};
use nbk_driver::{Error, Result};
use std::fmt::{self, Display, Formatter, Write as _};
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Freq {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

const FREQS: [(Freq, &str); 7] = [
    (Freq::Secondly, "SECONDLY"),
    (Freq::Minutely, "MINUTELY"),
    (Freq::Hourly, "HOURLY"),
    (Freq::Daily, "DAILY"),
    (Freq::Weekly, "WEEKLY"),
    (Freq::Monthly, "MONTHLY"),
    (Freq::Yearly, "YEARLY"),
];

/// Weekdays by number, Monday first.
const WEEKDAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

/// When it stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ends {
    #[default]
    Never,
    /// After this many, the first one included.
    After(u32),
    Until(Until),
}

/// The last moment something can still fall on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Until {
    /// All of this day.
    Day(Date),
    /// On the clock of the event.
    Clock(DateTime),
    Moment(Timestamp),
}

impl Until {
    /// The last second that still counts, on the clock of the event.
    pub fn on_clock(self, zone: &TimeZone) -> DateTime {
        match self {
            Self::Day(day) => day.at(23, 59, 59, 0),
            Self::Clock(at) => at,
            Self::Moment(at) => zone.to_datetime(at),
        }
    }
}

/// A rule. An empty list means that part is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub freq: Freq,
    pub every: u32,
    pub ends: Ends,
    pub seconds: Vec<i16>,
    pub minutes: Vec<i16>,
    pub hours: Vec<i16>,
    /// Which one in the month or year, 0 for all of them, and the weekday.
    pub weekdays: Vec<(i16, u8)>,
    pub month_days: Vec<i16>,
    pub year_days: Vec<i16>,
    pub weeks: Vec<i16>,
    pub months: Vec<i16>,
    /// Which of the days found in one period count.
    pub places: Vec<i16>,
    /// The weekday a week starts on.
    pub week_start: u8,
}

impl Rule {
    /// Every day, week and so on, without an end.
    pub fn new(freq: Freq) -> Self {
        let none = Vec::new;
        Self {
            freq,
            every: 1,
            ends: Ends::Never,
            seconds: none(),
            minutes: none(),
            hours: none(),
            weekdays: Vec::new(),
            month_days: none(),
            year_days: none(),
            weeks: none(),
            months: none(),
            places: none(),
            week_start: 0,
        }
    }

    /// Whether it can fall more than once on one day.
    pub fn many_a_day(&self) -> bool {
        self.freq < Freq::Daily
            || self.hours.len().max(1) * self.minutes.len().max(1) * self.seconds.len().max(1) > 1
    }

    /// Whether it falls at most once in any month.
    pub fn once_a_month(&self) -> bool {
        let one = |all: &[i16]| all.len() <= 1;
        let weekday = match self.weekdays.as_slice() {
            [] => true,
            [(nth, _)] => *nth != 0 || self.places.len() == 1,
            _ => self.places.len() == 1,
        };
        self.freq >= Freq::Monthly
            && !self.many_a_day()
            && weekday
            && (one(&self.month_days) || self.places.len() == 1)
            && one(&self.year_days)
            && self.weeks.is_empty()
    }

    /// The same pattern some days later. `on` is the day the series starts now.
    /// When it ends is left as it was.
    /// Weekdays turn with it, and so does the start of the week, or "every two
    /// weeks on Monday and Sunday" would fall apart.
    pub fn shifted(&self, by: i64, on: Date) -> Result<Self> {
        let mut out = self.clone();
        if by == 0 {
            return Ok(out);
        }
        let turn = |day: u8| (i64::from(day) + by).rem_euclid(7) as u8;
        let to = days::later(on, by).ok_or_else(|| Error::bad_input("start", "is too far away"))?;
        if !self.year_days.is_empty() || !self.weeks.is_empty() {
            return Err(unclear());
        }
        if self.freq >= Freq::Monthly {
            match self.month_days.as_slice() {
                [] => {}
                [day] if *day == i16::from(on.day()) => out.month_days = vec![to.day().into()],
                [-1] if to == to.last_of_month() => {}
                _ => return Err(unclear()),
            }
            match (
                self.weekdays.as_slice(),
                self.freq == Freq::Monthly || !self.months.is_empty(),
            ) {
                ([], _) => {}
                // The second Tuesday becomes the second Wednesday. A fifth one
                // is not in every month, so that becomes the last.
                ([(nth, _)], true) if *nth != 0 => {
                    let nth = match (i16::from(to.day()) + 6) / 7 {
                        _ if *nth < 0 => -(i16::from(to.days_in_month() - to.day()) / 7 + 1),
                        5 => -1,
                        nth => nth,
                    };
                    out.weekdays = vec![(nth, days::weekday(days::number(to)))];
                }
                _ => return Err(unclear()),
            }
        } else {
            if !self.month_days.is_empty() {
                return Err(unclear());
            }
            for (_, day) in &mut out.weekdays {
                *day = turn(*day);
            }
            out.weekdays.sort_unstable();
            if out.weekdays.len() > 1 && out.every > 1 {
                out.week_start = turn(self.week_start);
            }
        }
        if self.freq == Freq::Yearly && to.month() != on.month() {
            match self.months.as_slice() {
                [] => {}
                [_] => out.months = vec![to.month().into()],
                _ => return Err(unclear()),
            }
        }
        Ok(out)
    }

    /// The same pattern after the time of the start changed. Only matters for a
    /// rule that names its own hours or minutes.
    pub fn at_time(mut self, from: DateTime, to: DateTime) -> Result<Self> {
        for (all, from, to) in [
            (&mut self.hours, from.hour(), to.hour()),
            (&mut self.minutes, from.minute(), to.minute()),
            (&mut self.seconds, from.second(), to.second()),
        ] {
            match all.as_slice() {
                [] => {}
                [one] if *one == i16::from(from) => *all = vec![to.into()],
                _ if from == to => {}
                _ => return Err(unclear()),
            }
        }
        Ok(self)
    }
}

fn unclear() -> Error {
    Error::bad_input(
        "start",
        "this rule names its own days or hours, so moving all of them is not clear. Change how it repeats instead",
    )
}

fn wrong(why: impl Into<String>) -> Error {
    Error::bad_input("repeats", why)
}

impl FromStr for Rule {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let text = text.trim();
        let text = text
            .get(..6)
            .filter(|start| start.eq_ignore_ascii_case("RRULE:"))
            .map_or(text, |start| &text[start.len()..]);
        let mut rule = Self::new(Freq::Daily);
        let mut freq = None;
        for part in text.split(';').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, value) = part
                .split_once('=')
                .ok_or_else(|| wrong(format!("{part:?} should be a name, = and a value")))?;
            let value = value.trim().to_ascii_uppercase();
            let one = |least: u32| {
                let found = value.parse::<u32>().ok().filter(|n| *n >= least);
                found.ok_or_else(|| wrong(format!("{name}={value} is not a number from {least}")))
            };
            // Counted from the end when negative, where that means something.
            let list = |least: i16, most: i16, from_end: bool| {
                let number = |text: &str| {
                    let n = text.trim().parse::<i16>().ok()?;
                    let size = if from_end { n.abs() } else { n };
                    (size >= least && size <= most).then_some(n)
                };
                let mut all = value
                    .split(',')
                    .map(|n| number(n).ok_or_else(|| wrong(format!("{name} cannot be {n:?}"))))
                    .collect::<Result<Vec<_>>>()?;
                all.sort_unstable();
                all.dedup();
                Ok::<_, Error>(all)
            };
            match name.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    let found = FREQS.iter().find(|(_, word)| *word == value);
                    freq = Some(
                        found
                            .ok_or_else(|| wrong(format!("FREQ={value} is not known")))?
                            .0,
                    );
                }
                "INTERVAL" => rule.every = one(1)?,
                "COUNT" => rule.ends = Ends::After(one(1)?),
                "UNTIL" => rule.ends = Ends::Until(until(&value)?),
                "WKST" => rule.week_start = weekday(&value)?,
                // A leap second is as good as the one before it.
                "BYSECOND" => {
                    rule.seconds = list(0, 60, false)?.into_iter().map(|s| s.min(59)).collect();
                    rule.seconds.dedup();
                }
                "BYMINUTE" => rule.minutes = list(0, 59, false)?,
                "BYHOUR" => rule.hours = list(0, 23, false)?,
                "BYMONTHDAY" => rule.month_days = list(1, 31, true)?,
                "BYYEARDAY" => rule.year_days = list(1, 366, true)?,
                "BYWEEKNO" => rule.weeks = list(1, 53, true)?,
                "BYMONTH" => rule.months = list(1, 12, false)?,
                "BYSETPOS" => rule.places = list(1, 366, true)?,
                "BYDAY" => {
                    rule.weekdays = value.split(',').map(nth_weekday).collect::<Result<_>>()?;
                    rule.weekdays.sort_unstable();
                    rule.weekdays.dedup();
                }
                other => {
                    return Err(wrong(format!(
                        "{other} is not something this calendar knows"
                    )));
                }
            }
        }
        rule.freq = freq.ok_or_else(|| wrong("has no FREQ, such as FREQ=WEEKLY"))?;
        if rule.freq < Freq::Monthly {
            for (nth, _) in &mut rule.weekdays {
                *nth = 0;
            }
            rule.weekdays.dedup();
        }
        Ok(rule)
    }
}

fn weekday(text: &str) -> Result<u8> {
    let at = WEEKDAYS.iter().position(|day| *day == text);
    let at = at.and_then(|at| u8::try_from(at).ok());
    at.ok_or_else(|| wrong(format!("{text:?} is not a weekday, such as MO")))
}

fn nth_weekday(text: &str) -> Result<(i16, u8)> {
    let text = text.trim();
    let split = text.len().saturating_sub(2);
    let (nth, day) = (text.get(..split), text.get(split..));
    let (nth, day) = nth
        .zip(day)
        .ok_or_else(|| wrong(format!("{text:?} is not a weekday")))?;
    let nth = match nth {
        "" => 0,
        nth => {
            let nth = nth
                .parse::<i16>()
                .ok()
                .filter(|n| (1..=53).contains(&n.abs()));
            nth.ok_or_else(|| wrong(format!("{text:?} is not a weekday, such as 2MO")))?
        }
    };
    Ok((nth, weekday(day)?))
}

fn until(text: &str) -> Result<Until> {
    let plain: String = text.chars().filter(|c| !matches!(c, '-' | ':')).collect();
    let bad = || wrong(format!("UNTIL={text} is not a day or a time"));
    if plain.len() == 8 {
        return Date::strptime("%Y%m%d", &plain)
            .map(Until::Day)
            .map_err(|_| bad());
    }
    let (at, exact) = match plain.strip_suffix('Z') {
        Some(at) => (at, true),
        None => (plain.as_str(), false),
    };
    let at = DateTime::strptime("%Y%m%dT%H%M%S", at).map_err(|_| bad())?;
    Ok(if exact {
        Until::Moment(TimeZone::UTC.to_timestamp(at).map_err(|_| bad())?)
    } else {
        Until::Clock(at)
    })
}

impl Display for Until {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Day(day) => write!(f, "{}", day.strftime("%Y%m%d")),
            Self::Clock(at) => write!(f, "{}", at.strftime("%Y%m%dT%H%M%S")),
            Self::Moment(at) => write!(f, "{}", at.strftime("%Y%m%dT%H%M%SZ")),
        }
    }
}

impl Display for Rule {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let word = FREQS.iter().find(|(freq, _)| *freq == self.freq);
        write!(f, "FREQ={}", word.map_or("DAILY", |(_, word)| word))?;
        if self.every != 1 {
            write!(f, ";INTERVAL={}", self.every)?;
        }
        match self.ends {
            Ends::Never => {}
            Ends::After(count) => write!(f, ";COUNT={count}")?,
            Ends::Until(until) => write!(f, ";UNTIL={until}")?,
        }
        for (name, all) in [
            ("BYMONTH", &self.months),
            ("BYWEEKNO", &self.weeks),
            ("BYYEARDAY", &self.year_days),
            ("BYMONTHDAY", &self.month_days),
        ] {
            list(f, name, all)?;
        }
        for (i, (nth, day)) in self.weekdays.iter().enumerate() {
            f.write_str(if i == 0 { ";BYDAY=" } else { "," })?;
            if *nth != 0 {
                write!(f, "{nth}")?;
            }
            f.write_str(WEEKDAYS[usize::from(*day)])?;
        }
        for (name, all) in [
            ("BYHOUR", &self.hours),
            ("BYMINUTE", &self.minutes),
            ("BYSECOND", &self.seconds),
            ("BYSETPOS", &self.places),
        ] {
            list(f, name, all)?;
        }
        if self.week_start != 0 {
            write!(f, ";WKST={}", WEEKDAYS[usize::from(self.week_start)])?;
        }
        Ok(())
    }
}

fn list(f: &mut Formatter<'_>, name: &str, all: &[i16]) -> fmt::Result {
    for (i, n) in all.iter().enumerate() {
        if i == 0 {
            write!(f, ";{name}=")?;
        } else {
            f.write_char(',')?;
        }
        write!(f, "{n}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes() {
        for text in [
            "FREQ=DAILY",
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST=SU",
            "FREQ=MONTHLY;COUNT=10;BYDAY=-1FR",
            "FREQ=YEARLY;UNTIL=20301224T093000Z;BYMONTH=1,7;BYMONTHDAY=-1,15",
            "FREQ=YEARLY;UNTIL=20301224;BYWEEKNO=1,53;BYDAY=MO",
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "FREQ=DAILY;UNTIL=20301224T093000;BYHOUR=9,15;BYMINUTE=0,30",
        ] {
            let rule: Rule = text.parse().unwrap();
            assert_eq!(rule.to_string(), text);
        }
        let messy: Rule = " rrule:freq=weekly; byday=we,mo,we ;interval=1; "
            .parse()
            .unwrap();
        assert_eq!(messy.to_string(), "FREQ=WEEKLY;BYDAY=MO,WE");
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, word) in [
            ("", "has no FREQ"),
            ("FREQ=SOMETIMES", "FREQ=SOMETIMES"),
            ("FREQ=DAILY;INTERVAL=0", "INTERVAL=0"),
            ("FREQ=DAILY;COUNT=-1", "COUNT=-1"),
            ("FREQ=DAILY;BYHOUR=24", "BYHOUR"),
            ("FREQ=MONTHLY;BYMONTHDAY=0", "BYMONTHDAY"),
            ("FREQ=MONTHLY;BYDAY=XX", "weekday"),
            ("FREQ=MONTHLY;BYDAY=é", "weekday"),
            ("FREQ=DAILY;UNTIL=soon", "UNTIL=SOON"),
            ("FREQ=YEARLY;RSCALE=HEBREW", "RSCALE"),
            ("FREQ", "FREQ"),
        ] {
            let Err(Error::BadInput { field, why }) = text.parse::<Rule>() else {
                panic!("{text} was accepted");
            };
            assert!(field == "repeats" && why.contains(word), "{text}: {why}");
        }
    }

    #[test]
    fn moving_turns_the_weekdays() {
        let on = Date::constant(2026, 12, 22);
        let moved = |text: &str, by| {
            text.parse::<Rule>()
                .unwrap()
                .shifted(by, on)
                .map(|r| r.to_string())
        };
        assert_eq!(
            moved("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU", 1).unwrap(),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST=TU"
        );
        assert_eq!(
            moved("FREQ=MONTHLY;BYMONTHDAY=22", -2).unwrap(),
            "FREQ=MONTHLY;BYMONTHDAY=20"
        );
        assert_eq!(
            moved("FREQ=MONTHLY;BYDAY=4TU", 1).unwrap(),
            "FREQ=MONTHLY;BYDAY=4WE"
        );
        assert_eq!(
            moved("FREQ=YEARLY;BYMONTH=12", 10).unwrap(),
            "FREQ=YEARLY;BYMONTH=1"
        );
        // From the 22nd to the 29th, which is the fifth Tuesday and the last.
        assert_eq!(
            moved("FREQ=MONTHLY;BYDAY=4TU", 7).unwrap(),
            "FREQ=MONTHLY;BYDAY=-1TU"
        );
        assert_eq!(
            moved("FREQ=MONTHLY;BYDAY=-2TU", 1).unwrap(),
            "FREQ=MONTHLY;BYDAY=-2WE"
        );
        assert!(moved("FREQ=MONTHLY;BYMONTHDAY=1,22", 1).is_err());
    }
}
