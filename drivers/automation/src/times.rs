//! When something happens by the clock.

use jiff::civil::{Date, DateTime, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use nbk_driver::{Error, Result, Time, Value};

const MINUTE: Time = 60_000;

/// Where people live by it.
#[derive(Debug, Clone)]
pub(crate) struct Clock {
    zone: TimeZone,
}

/// A moment, and how often it comes again.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Schedule {
    pub first: Time,
    pub every: Option<Every>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Every {
    Minutes(i64),
    Days(i64),
    /// On these days of every so many weeks.
    Weeks(i64, Vec<Weekday>),
    Months(i64),
}

const DAYS: [(&str, Weekday); 7] = [
    ("mon", Weekday::Monday),
    ("tue", Weekday::Tuesday),
    ("wed", Weekday::Wednesday),
    ("thu", Weekday::Thursday),
    ("fri", Weekday::Friday),
    ("sat", Weekday::Saturday),
    ("sun", Weekday::Sunday),
];

fn wrong(why: &str) -> Error {
    Error::bad_input("every", why)
}

impl Every {
    /// Reads `{ "n": 2, "unit": "weeks", "days": ["mon", "thu"] }`.
    pub fn read(value: &Value) -> Result<Option<Self>> {
        if value.is_null() {
            return Ok(None);
        }
        let n = match value.get("n") {
            None | Some(Value::Null) => 1,
            Some(n) => n
                .as_i64()
                .filter(|n| (1..=1000).contains(n))
                .ok_or_else(|| wrong("needs a number from 1 to 1000"))?,
        };
        let days = value.get("days").and_then(Value::as_array);
        let day = |day: &Value| {
            let found = DAYS.iter().find(|(name, _)| Some(*name) == day.as_str());
            found
                .map(|(_, day)| *day)
                .ok_or_else(|| wrong("a day is one of mon, tue, wed, thu, fri, sat, sun"))
        };
        let days: Vec<_> = days.into_iter().flatten().map(day).collect::<Result<_>>()?;
        Ok(Some(match value.get("unit").and_then(Value::as_str) {
            Some("minutes") => Self::Minutes(n),
            Some("hours") => Self::Minutes(n * 60),
            Some("days") => Self::Days(n),
            Some("weeks") => Self::Weeks(n, days),
            Some("months") => Self::Months(n),
            _ => return Err(wrong("needs a unit: minutes, hours, days, weeks or months")),
        }))
    }
}

/// How far apart two weeks are, counted from their Mondays.
fn weeks_between(from: Date, to: Date) -> i64 {
    let monday = |day: Date| {
        let back = i64::from(day.weekday().to_monday_zero_offset());
        day.saturating_sub(back.days())
    };
    let span = monday(from).until((jiff::Unit::Day, monday(to)));
    span.map_or(0, |span| i64::from(span.get_days()) / 7)
}

impl Schedule {
    /// The first time after a moment, if there is one.
    pub fn after(&self, moment: Time, clock: &Clock) -> Option<Time> {
        if self.first > moment {
            return Some(self.first);
        }
        let first = clock.civil(self.first)?;
        let on = |day: Date| clock.at(day.to_datetime(first.time()));
        match self.every.as_ref()? {
            Every::Minutes(n) => {
                let step = n * MINUTE;
                Some(self.first + ((moment - self.first) / step + 1) * step)
            }
            Every::Days(n) => {
                let today = clock.civil(moment)?.date();
                let gone = first
                    .date()
                    .until((jiff::Unit::Day, today))
                    .ok()?
                    .get_days();
                let gone = i64::from(gone) / n;
                (gone..gone + 3).find_map(|k| {
                    let day = first.date().checked_add((k * n).days()).ok()?;
                    on(day).filter(|at| *at > moment)
                })
            }
            Every::Weeks(n, days) => {
                let own = [first.date().weekday()];
                let days = if days.is_empty() { &own[..] } else { days };
                let mut day = clock.civil(moment)?.date();
                for _ in 0..=(n + 1) * 7 {
                    let fits =
                        weeks_between(first.date(), day) % n == 0 && days.contains(&day.weekday());
                    if let Some(at) = on(day).filter(|at| fits && *at > moment) {
                        return Some(at);
                    }
                    day = day.tomorrow().ok()?;
                }
                None
            }
            Every::Months(n) => {
                let now = clock.civil(moment)?.date();
                let gone = |a: Date| i64::from(a.year()) * 12 + i64::from(a.month());
                let gone = (gone(now) - gone(first.date())) / n;
                (gone..gone + 3).find_map(|k| {
                    // The 31st is the last day of a shorter month.
                    let day = first.date().checked_add((k * n).months()).ok()?;
                    on(day).filter(|at| *at > moment)
                })
            }
        }
    }
}

impl Clock {
    /// A clock in a zone such as `Europe/Berlin`. Without one, UTC.
    pub fn new(zone: &str) -> Result<Self> {
        let zone = match zone {
            "" => TimeZone::UTC,
            name => TimeZone::get(name)
                .map_err(|_| Error::bad_input("zone", format!("{name} is not a time zone")))?,
        };
        Ok(Self { zone })
    }

    fn civil(&self, at: Time) -> Option<DateTime> {
        let at = Timestamp::from_millisecond(at).ok()?;
        Some(at.to_zoned_datetime(self.zone.clone()).datetime())
    }

    fn at(&self, there: DateTime) -> Option<Time> {
        let there = there.to_zoned_datetime(self.zone.clone()).ok()?;
        Some(there.timestamp().as_millisecond())
    }

    /// The day a moment is on, as `2026-12-24`.
    pub fn date(&self, at: Time) -> Option<String> {
        Some(self.civil(at)?.date().to_string())
    }

    /// The moment a day begins, from `2026-12-24`.
    pub fn start_of(&self, day: &str) -> Option<Time> {
        let day: Date = day.parse().ok()?;
        self.at(day.to_datetime(jiff::civil::Time::midnight()))
    }

    /// A moment in words: its `day`, its `time`, or both. Its `date` is the day the
    /// way it is kept, to compare it with another one.
    pub fn said(&self, at: Time, how: &str) -> Option<String> {
        let how = match how {
            "date" => "%Y-%m-%d",
            "day" => "%-d %b %Y",
            "time" => "%H:%M",
            _ => "%-d %b %Y, %H:%M",
        };
        Some(self.civil(at)?.strftime(how).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nbk_driver::json;

    fn next(first: &str, every: Value, after: &str) -> String {
        let clock = Clock::new("Europe/Berlin").unwrap_or_else(|e| panic!("{e}"));
        let at = |text: &str| {
            let there: DateTime = text.parse().unwrap_or_else(|e| panic!("{e}"));
            clock.at(there).unwrap_or_else(|| panic!("{text}"))
        };
        let schedule = Schedule {
            first: at(first),
            every: Every::read(&every).unwrap_or_else(|e| panic!("{e}")),
        };
        let found = schedule.after(at(after), &clock);
        let said = found.and_then(|at| Some(clock.civil(at)?.strftime("%a %F %H:%M").to_string()));
        said.unwrap_or_else(|| "never".into())
    }

    #[test]
    fn it_comes_again_when_people_expect_it() {
        let monday = "2026-12-21T09:00";
        for (every, after, expected) in [
            (json!(null), "2026-12-20T00:00", "Mon 2026-12-21 09:00"),
            (json!(null), monday, "never"),
            (
                json!({ "n": 15, "unit": "minutes" }),
                "2026-12-21T09:20",
                "Mon 2026-12-21 09:30",
            ),
            (
                json!({ "unit": "hours", "n": 2 }),
                "2026-12-21T11:00",
                "Mon 2026-12-21 13:00",
            ),
            (json!({ "unit": "days" }), monday, "Tue 2026-12-22 09:00"),
            (
                json!({ "unit": "days", "n": 3 }),
                "2026-12-25T00:00",
                "Sun 2026-12-27 09:00",
            ),
            // Across the change to summer time, it stays nine o'clock.
            (
                json!({ "unit": "days" }),
                "2027-03-27T10:00",
                "Sun 2027-03-28 09:00",
            ),
            (
                json!({ "unit": "days" }),
                "2027-03-28T10:00",
                "Mon 2027-03-29 09:00",
            ),
            (json!({ "unit": "weeks" }), monday, "Mon 2026-12-28 09:00"),
            (
                json!({ "unit": "weeks", "days": ["mon", "thu"] }),
                monday,
                "Thu 2026-12-24 09:00",
            ),
            (
                json!({ "unit": "weeks", "n": 2, "days": ["mon", "thu"] }),
                "2026-12-24T09:00",
                "Mon 2027-01-04 09:00",
            ),
            (json!({ "unit": "months" }), monday, "Thu 2027-01-21 09:00"),
        ] {
            assert_eq!(
                next(monday, every.clone(), after),
                expected,
                "{every} after {after}"
            );
        }
        let end = next(
            "2027-01-31T18:00",
            json!({ "unit": "months" }),
            "2027-02-01T00:00",
        );
        assert_eq!(end, "Sun 2027-02-28 18:00");
        let later = next(
            "2027-01-31T18:00",
            json!({ "unit": "months" }),
            "2027-03-01T00:00",
        );
        assert_eq!(later, "Wed 2027-03-31 18:00");
    }

    #[test]
    fn nonsense_is_refused() {
        for bad in [
            json!({}),
            json!({ "n": 0, "unit": "days" }),
            json!({ "unit": "weeks", "days": ["x"] }),
        ] {
            assert!(Every::read(&bad).is_err(), "{bad}");
        }
    }
}
