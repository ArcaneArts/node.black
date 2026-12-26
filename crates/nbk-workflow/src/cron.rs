//! When a schedule comes round: `30 5 * * 1-5`. In UTC, as at GitHub.

const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;

/// A schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u64,
    days: u64,
    months: u64,
    weekdays: u64,
    /// Whether a day only has to fit one of the two, because both say something.
    either: bool,
}

fn number(text: &str, names: &[&str], first: u32) -> Option<u32> {
    let named = names
        .iter()
        .position(|name| text.eq_ignore_ascii_case(name));
    named.map(|at| at as u32 + first).or(text.parse().ok())
}

fn field(text: &str, least: u32, most: u32, names: &[&str]) -> Option<u64> {
    let mut out = 0;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, step.parse().ok().filter(|step| *step > 0)?),
            None => (part, 1),
        };
        let first = if names.len() == 7 { 0 } else { 1 };
        let (from, to) = match range.split_once('-') {
            _ if range == "*" => (least, most),
            Some((from, to)) => (number(from, names, first)?, number(to, names, first)?),
            None => {
                let one = number(range, names, first)?;
                (one, if part.contains('/') { most } else { one })
            }
        };
        if from < least || to > most || from > to {
            return None;
        }
        (from..=to).step_by(step).for_each(|at| out |= 1 << at);
    }
    Some(out)
}

/// The year, month and day of a day since 1970.
fn date(days: i64) -> (i64, u32, u32) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = (of_year - (153 * month + 2) / 5 + 1) as u32;
    let month = if month < 10 { month + 3 } else { month - 9 } as u32;
    (year + era * 400 + i64::from(month <= 2), month, day)
}

/// A moment in seconds since 1970, the way GitHub writes one: `2026-12-25T18:27:05Z`.
pub fn written(at: i64) -> String {
    let (year, month, day) = date(at.div_euclid(DAY));
    let of_day = at.rem_euclid(DAY);
    let (hour, minute, second) = (of_day / 3600, of_day % 3600 / 60, of_day % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Reads one, without parts of a second. Only in UTC.
pub fn read_moment(text: &str) -> Option<i64> {
    let (day, time) = text.strip_suffix('Z')?.split_once('T')?;
    let numbers = |text: &str, sign| -> Option<Vec<i64>> {
        text.split(sign).map(|one| one.parse().ok()).collect()
    };
    let time = numbers(time.split('.').next()?, ':')?;
    let ([year, month, day], [hour, minute, second]) = (&numbers(day, '-')?[..], &time[..]) else {
        return None;
    };
    let fits = (1970..=9999).contains(year) && (1..=12).contains(month) && (1..=31).contains(day);
    if !fits || *hour > 23 || *minute > 59 || *second > 60 {
        return None;
    }
    let year = if *month <= 2 { year - 1 } else { *year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era = year % 400 * 365 + year % 400 / 4 - year % 400 / 100 + of_year;
    let days = year / 400 * 146_097 + of_era - 719_468;
    Some(days * DAY + hour * 3600 + minute * 60 + second)
}

impl Cron {
    /// Reads five fields.
    pub fn read(text: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "{text:?} is no schedule. It has five parts, such as `30 5 * * 1-5` for half past five on workdays"
            )
        };
        let all: Vec<&str> = text.split_whitespace().collect();
        let [minutes, hours, days, months, weekdays] = all[..] else {
            return Err(wrong());
        };
        const MONTHS: [&str; 12] = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ];
        const WEEK: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
        let week = field(weekdays, 0, 7, &WEEK).ok_or_else(wrong)?;
        Ok(Self {
            minutes: field(minutes, 0, 59, &[]).ok_or_else(wrong)?,
            hours: field(hours, 0, 23, &[]).ok_or_else(wrong)?,
            days: field(days, 1, 31, &[]).ok_or_else(wrong)?,
            months: field(months, 1, 12, &MONTHS).ok_or_else(wrong)?,
            // Sunday is 0, and 7 as well.
            weekdays: week & 127 | week >> 7,
            either: !days.starts_with('*') && !weekdays.starts_with('*'),
        })
    }

    /// The first time after a moment, both in seconds since 1970. `None` if it never
    /// comes, such as on the 30th of February.
    pub fn next(&self, after: i64) -> Option<i64> {
        let first = after.div_euclid(MINUTE) * MINUTE + MINUTE;
        let start = first.div_euclid(DAY);
        // Every date comes round within eight years, also the 29th of February.
        for day in start..start + 366 * 8 + 2 {
            let (_, month, of_month) = date(day);
            let weekday = (day + 4).rem_euclid(7);
            let days = self.days >> of_month & 1 == 1;
            let week = self.weekdays >> weekday & 1 == 1;
            let fits = if self.either {
                days || week
            } else {
                days && week
            };
            if !fits || self.months >> month & 1 == 0 {
                continue;
            }
            let mut at = if day == start { first } else { day * DAY };
            while at < (day + 1) * DAY {
                let (hour, minute) = (at.rem_euclid(DAY) / 3600, at.rem_euclid(3600) / 60);
                if self.hours >> hour & 1 == 0 {
                    at += (60 - minute) * MINUTE;
                } else if self.minutes >> minute & 1 == 0 {
                    at += MINUTE;
                } else {
                    return Some(at);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-25, a Friday, at 18:27 and 5 seconds.
    const NOW: i64 = 1_798_223_225;

    fn next(text: &str) -> (i64, u32, u32, i64, i64) {
        let at = Cron::read(text).unwrap().next(NOW).unwrap();
        let (year, month, day) = date(at.div_euclid(DAY));
        (
            year,
            month,
            day,
            at.rem_euclid(DAY) / 3600,
            at.rem_euclid(3600) / 60,
        )
    }

    #[test]
    fn finds_the_next_time() {
        assert_eq!(next("* * * * *"), (2026, 12, 25, 18, 28));
        assert_eq!(next("*/15 * * * *"), (2026, 12, 25, 18, 30));
        assert_eq!(next("0 0 * * *"), (2026, 12, 26, 0, 0));
        assert_eq!(next("30 5 * * 1-5"), (2026, 12, 28, 5, 30));
        assert_eq!(next("30 5 * * MON"), (2026, 12, 28, 5, 30));
        assert_eq!(next("0 4 * * 7"), (2026, 12, 27, 4, 0));
        assert_eq!(next("0 0 1 */3 *"), (2027, 1, 1, 0, 0));
        assert_eq!(next("0 0 29 2 *"), (2028, 2, 29, 0, 0));
        // Both days say something, so one is enough.
        assert_eq!(next("0 0 31 * 0"), (2026, 12, 27, 0, 0));
        assert_eq!(next("20/20 3,4 * * *"), (2026, 12, 26, 3, 20));
    }

    #[test]
    fn moments_are_written_and_read() {
        for at in [0, NOW, 951_782_400, 1_709_164_800, 4_102_444_799] {
            assert_eq!(read_moment(&written(at)), Some(at), "{}", written(at));
        }
        assert_eq!(written(NOW), "2026-12-25T18:27:05Z");
        assert_eq!(read_moment("2026-13-01T00:00:00Z"), None);
        assert_eq!(read_moment("yesterday"), None);
    }

    #[test]
    fn says_what_is_none() {
        for no in [
            "",
            "* * * *",
            "60 * * * *",
            "* * 0 * *",
            "5-1 * * * *",
            "x * * * *",
            "*/0 * * * *",
        ] {
            assert!(Cron::read(no).is_err(), "{no}");
        }
        assert_eq!(Cron::read("0 0 30 2 *").unwrap().next(NOW), None);
    }
}
