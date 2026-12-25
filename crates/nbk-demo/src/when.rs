//! Dates that count from the day the demo starts, so nothing in it is ever out
//! of date.

use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use nbk_core::Time;

/// The working day on which Tidewater opens orders, counted from the start.
pub const LAUNCH: i32 = 14;

/// The longest ago that still counts as today, in minutes. With more, it could
/// come before the end of the last working day.
pub const MOST_AGO: i64 = 6 * 60;

/// Knows the moment the demo starts, and counts from there.
#[derive(Clone)]
pub struct When {
    start: ZonedDateTime,
}

fn works(day: Date) -> bool {
    !matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday)
}

impl When {
    /// Counts from this moment, on the clocks of this place.
    pub fn new(start: Time, zone: TimeZone) -> Self {
        let start = Timestamp::from_millisecond(start).unwrap_or(Timestamp::UNIX_EPOCH);
        Self {
            start: start.to_zoned_datetime(zone),
        }
    }

    /// The moment it counts from.
    pub fn start(&self) -> Time {
        self.start.timestamp().as_millisecond()
    }

    /// The name of the time zone, such as `Europe/Amsterdam`.
    pub fn zone(&self) -> String {
        let name = self.start.time_zone().iana_name();
        name.unwrap_or("UTC").to_owned()
    }

    /// Some minutes before the start.
    pub fn ago(&self, minutes: i64) -> Time {
        self.start() - minutes * 60_000
    }

    /// A working day: -1 is the last one before today, 1 the next one after it.
    /// Nobody at Tidewater writes on a Sunday.
    pub fn work(&self, days: i32) -> Date {
        let step = if days < 0 { -1 } else { 1 };
        let mut day = self.start.date();
        for _ in 0..days.abs() {
            day = day.saturating_add(step.days());
            while !works(day) {
                day = day.saturating_add(step.days());
            }
        }
        day
    }

    /// A time on a working day.
    pub fn at(&self, days: i32, hour: i8, minute: i8) -> Time {
        let day = self.work(days).at(hour, minute, 0, 0);
        // An hour that is skipped in spring becomes the one after it.
        let zoned = day.to_zoned_datetime(self.start.time_zone().clone());
        zoned.map_or(self.start(), |z| z.timestamp().as_millisecond())
    }

    /// Fills in the dates in a text. `{{date 3}}` is `9 January`, `{{day 3}}` is
    /// `Friday`, `{{iso 3}}` is `2027-01-09` and `{{year 3}}` is `2027`, each for
    /// the third working day after the start. `{{digits 3}}` is for calendar
    /// files, `{{sent 3}}` and `{{from 3}}` for letters. `launch` is a day as well.
    ///
    /// Anything else in braces stays, for whoever knows it.
    pub fn fill(&self, text: &str) -> String {
        replace(text, |inside| {
            let (what, which) = inside.split_once(' ')?;
            let days = match which {
                "launch" => LAUNCH,
                days => days.parse().ok()?,
            };
            let day = self.work(days);
            let how = match what {
                "date" => "%-d %B",
                "day" => "%A",
                "short" => "%a %-d %b",
                "iso" => "%Y-%m-%d",
                "digits" => "%Y%m%d",
                "sent" => "%a, %d %b %Y",
                "from" => "%a %b %e",
                "month" => "%B",
                "year" => "%Y",
                _ => return None,
            };
            Some(day.strftime(how).to_string())
        })
    }
}

/// Replaces what is in double braces. What `with` does not know stays as it is.
/// The innermost goes first, so there can be a date in the path of a ref.
pub fn replace(text: &str, with: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("{{") {
        out.push_str(before);
        let Some((inside, after)) = after.split_once("}}") else {
            out.push_str("{{");
            rest = after;
            continue;
        };
        if inside.contains("{{") {
            out.push_str("{{");
            rest = &rest[before.len() + 2..];
            continue;
        }
        match with(inside) {
            Some(value) => out.push_str(&value),
            None => {
                out.push_str("{{");
                out.push_str(inside);
                out.push_str("}}");
            }
        }
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday, 25 December 2026, at 10:40 UTC.
    fn friday() -> When {
        When::new(1_798_195_200_000, TimeZone::UTC)
    }

    #[test]
    fn nobody_works_on_the_weekend() {
        let when = friday();
        let days = |n| when.work(n).to_string();
        assert_eq!(days(0), "2026-12-25");
        assert_eq!(days(-1), "2026-12-24");
        assert_eq!(days(-5), "2026-12-18");
        assert_eq!(days(1), "2026-12-28");
        assert_eq!(days(5), "2027-01-01");
        // A demo that starts on a Sunday had its last working day on Friday.
        let sunday = When::new(when.start() + 2 * 86_400_000, TimeZone::UTC);
        assert_eq!(sunday.work(-1).to_string(), "2026-12-25");
        assert_eq!(sunday.work(1).to_string(), "2026-12-28");
    }

    #[test]
    fn a_working_day_is_always_before_a_few_hours_ago() {
        // Whenever somebody starts it, what happened "yesterday" has to come
        // before what happened "this morning".
        for hour in 0..24 * 7 {
            let when = When::new(friday().start() + hour * 3_600_000, TimeZone::UTC);
            assert!(when.at(-1, 17, 59) < when.ago(MOST_AGO), "{hour}");
        }
    }

    #[test]
    fn dates_in_a_text_are_filled_in() {
        let when = friday();
        let text = "{{date 1}} is a {{day 1}}, {{iso -1}} {{ref plan}} {{date x}} {{";
        let filled = "28 December is a Monday, 2026-12-24 {{ref plan}} {{date x}} {{";
        assert_eq!(when.fill(text), filled);
        let page = "[then]({{ref /weekly/{{iso -1}}.md}})";
        assert_eq!(when.fill(page), "[then]({{ref /weekly/2026-12-24.md}})");
    }
}
