//! Days as numbers, counted from 1970-01-01, which makes "two weeks later" a
//! sum. Weekdays are 0 for Monday to 6 for Sunday.

use jiff::civil::{Date, DateTime, Time};

/// The first and last day a calendar can hold.
pub const FIRST: Date = Date::constant(1, 1, 1);
pub const LAST: Date = Date::constant(9999, 12, 31);

pub const DAY: i64 = 86_400;

/// How many days after 1970-01-01.
pub fn number(date: Date) -> i64 {
    of(date.year().into(), date.month().into(), date.day().into())
}

/// The same for a year, a month and a day, which must exist.
pub fn of(year: i64, month: i64, day: i64) -> i64 {
    // Counted from March, so the leap day is the last of its year.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// The day with this number, if a calendar can hold it.
pub fn date(number: i64) -> Option<Date> {
    if !(self::number(FIRST)..=self::number(LAST)).contains(&number) {
        return None;
    }
    let days = number + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    let small = |n: i64| i8::try_from(n).ok();
    Date::new(i16::try_from(year).ok()?, small(month)?, small(day)?).ok()
}

pub fn weekday(number: i64) -> u8 {
    u8::try_from((number + 3).rem_euclid(7)).unwrap_or_default()
}

pub fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn in_month(year: i64, month: i64) -> i64 {
    match month {
        2 => 28 + i64::from(is_leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// What a clock shows, as seconds after 1970-01-01 00:00 on that same clock.
pub fn seconds(at: DateTime) -> i64 {
    let (hour, minute) = (i64::from(at.hour()), i64::from(at.minute()));
    number(at.date()) * DAY + hour * 3600 + minute * 60 + i64::from(at.second())
}

/// The other way around.
pub fn clock(seconds: i64) -> Option<DateTime> {
    let rest = seconds.rem_euclid(DAY);
    let small = |n: i64| i8::try_from(n).ok();
    let time = Time::new(
        small(rest / 3600)?,
        small(rest / 60 % 60)?,
        small(rest % 60)?,
        0,
    );
    Some(date(seconds.div_euclid(DAY))?.to_datetime(time.ok()?))
}

/// A day some days later, or `None` past the last one.
pub fn later(day: Date, days: i64) -> Option<Date> {
    date(number(day).checked_add(days)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_day_there_and_back() {
        // The calendar repeats after 400 years.
        let mut day = Date::constant(1799, 12, 31);
        let mut at = number(day);
        while day.year() < 2201 {
            assert_eq!((number(day), date(at)), (at, Some(day)));
            assert_eq!(weekday(at), day.weekday().to_monday_zero_offset() as u8);
            let long = in_month(day.year().into(), day.month().into());
            assert_eq!(i64::from(day.days_in_month()), long);
            (day, at) = (day.tomorrow().unwrap(), at + 1);
        }
        for day in [FIRST, LAST] {
            assert_eq!(date(number(day)), Some(day));
        }
        assert_eq!(
            (date(number(LAST) + 1), date(number(FIRST) - 1)),
            (None, None)
        );
        assert_eq!(number(Date::constant(1970, 1, 1)), 0);
    }

    #[test]
    fn a_clock_there_and_back() {
        for text in [
            "2026-12-24T09:30:05",
            "0001-01-01T00:00:00",
            "1969-12-31T23:59:59",
        ] {
            let at: DateTime = text.parse().unwrap();
            assert_eq!(clock(seconds(at)), Some(at));
        }
    }
}
