//! When a [`Rule`] falls, one after the other, on the clock of the event.
//!
//! Time goes in periods: a year, a month, a week. Each period gives a set of
//! days, and each day a set of times. Without a count, a walk can start at any
//! period, so looking at 2040 costs no more than looking at tomorrow.

use crate::days::{self, DAY};
use crate::rule::{Ends, Freq, Rule};
use jiff::civil::DateTime;

/// After this many periods with nothing in them, there will never be anything:
/// the days of the calendar repeat every 400 years. Without it, February 30
/// would be looked for until the year 9999.
fn barren(freq: Freq) -> u32 {
    match freq {
        Freq::Yearly => 400,
        Freq::Monthly => 400 * 12,
        Freq::Weekly => 20_871,
        // For less than a day this is a guess, since those skip whole days.
        _ => 146_097,
    }
}

/// A counted rule has to be counted from its start, each time somebody looks. An
/// event is over after this many, whatever its file says: every day for 270
/// years. Four billion seconds since 1601 would take hours.
const MOST: u32 = 100_000;

/// The times of a rule in order. The start is always the first, also when the
/// rule would not have picked it.
pub struct Walk<'a> {
    rule: &'a Rule,
    plan: Plan,
    /// Seconds on the clock.
    start: i64,
    until: i64,
    from: i64,
    left: Option<u32>,
    period: i64,
    /// Found and not given yet, last one first.
    ready: Vec<i64>,
    said_start: bool,
}

/// What a day and a time have to be, with everything the rule leaves out taken
/// from the start.
struct Plan {
    months: u16,
    month_days: Vec<i16>,
    weekdays: u8,
    nth_weekdays: Vec<(i16, u8)>,
    /// Whether "second Monday" is counted in the month and not in the year.
    nth_in_month: bool,
    year_days: Vec<i16>,
    weeks: Vec<i16>,
    week_start: i64,
    /// Seconds of the day, for periods of a day or more.
    times: Vec<i64>,
}

struct Day {
    number: i64,
    year: i64,
    month: i64,
    day: i64,
}

impl Day {
    fn new(number: i64) -> Option<Self> {
        let date = days::date(number)?;
        Some(Self {
            number,
            year: date.year().into(),
            month: date.month().into(),
            day: date.day().into(),
        })
    }
}

impl<'a> Walk<'a> {
    /// From the start, or from a later moment. `until` is the last second that
    /// counts. What starts before `from` is left out.
    pub fn new(
        rule: &'a Rule,
        start: DateTime,
        until: Option<DateTime>,
        from: Option<DateTime>,
    ) -> Self {
        let start = days::seconds(start);
        let from = from.map_or(start, days::seconds).max(start);
        let left = match rule.ends {
            Ends::After(count) => Some(count.min(MOST)),
            _ => None,
        };
        let mut walk = Self {
            rule,
            plan: Plan::new(rule, start),
            start,
            until: until.map_or(i64::MAX, days::seconds),
            from,
            left,
            period: 0,
            ready: Vec::new(),
            said_start: false,
        };
        // With a count, everything before has to be counted.
        if left.is_none() {
            walk.period = walk.period_of(from);
        }
        walk
    }

    /// How many periods were looked at, for the tests.
    #[cfg(test)]
    pub fn tried(&self) -> i64 {
        self.period - self.period_of(self.from)
    }

    fn every(&self) -> i64 {
        self.rule.every.into()
    }

    /// The period a moment is in, or the one before it.
    fn period_of(&self, at: i64) -> i64 {
        let (first, day) = (self.start.div_euclid(DAY), at.div_euclid(DAY));
        let gone = match self.rule.freq {
            Freq::Yearly | Freq::Monthly => {
                let months = |day| Day::new(day).map_or(0, |d| d.year * 12 + d.month - 1);
                let (first, now) = (months(first), months(day));
                if self.rule.freq == Freq::Monthly {
                    now - first
                } else {
                    now.div_euclid(12) - first.div_euclid(12)
                }
            }
            Freq::Weekly => (self.week(day) - self.week(first)) / 7,
            Freq::Daily => day - first,
            Freq::Hourly => at.div_euclid(3600) - self.start.div_euclid(3600),
            Freq::Minutely => at.div_euclid(60) - self.start.div_euclid(60),
            Freq::Secondly => at - self.start,
        };
        gone.div_euclid(self.every()).max(0)
    }

    /// The first day of the week a day is in.
    fn week(&self, day: i64) -> i64 {
        day - i64::from((days::weekday(day) + 7 - self.rule.week_start) % 7)
    }

    /// Everything in the next period, or `None` at the end of time.
    fn next_period(&mut self) -> Option<Vec<i64>> {
        let first = self.start.div_euclid(DAY);
        let gone = self.period.checked_mul(self.every())?;
        self.period += 1;
        let mut found = Vec::new();
        let mut take = |day: Day| {
            if self.plan.has(&day) {
                found.extend(self.plan.times.iter().map(|time| day.number * DAY + time));
            }
        };
        match self.rule.freq {
            Freq::Yearly => {
                let year = Day::new(first)?.year.checked_add(gone)?;
                let year = Some(year).filter(|y| (1..=9999).contains(y))?;
                for month in (1..=12).filter(|m| self.plan.months & 1 << m != 0) {
                    month_of(year, month).for_each(&mut take);
                }
            }
            Freq::Monthly => {
                let start = Day::new(first)?;
                let at = (start.year * 12 + start.month - 1).checked_add(gone)?;
                let year = Some(at.div_euclid(12)).filter(|y| (1..=9999).contains(y))?;
                month_of(year, at.rem_euclid(12) + 1).for_each(&mut take);
            }
            Freq::Weekly => {
                let monday = self.week(first).checked_add(gone.checked_mul(7)?)?;
                Day::new(monday.max(first))?;
                (monday..monday + 7)
                    .filter_map(Day::new)
                    .for_each(&mut take);
            }
            Freq::Daily => take(Day::new(first.checked_add(gone)?)?),
            Freq::Hourly | Freq::Minutely | Freq::Secondly => return self.in_day(gone),
        }
        Some(self.placed(found))
    }

    /// The same for periods that are shorter than a day.
    fn in_day(&mut self, gone: i64) -> Option<Vec<i64>> {
        let unit = match self.rule.freq {
            Freq::Hourly => 3600,
            Freq::Minutely => 60,
            _ => 1,
        };
        let step = unit * self.every();
        let at = self.start.div_euclid(unit) * unit + gone.checked_mul(unit)?;
        let (day, time) = (at.div_euclid(DAY), at.rem_euclid(DAY));
        if !self.plan.has(&Day::new(day)?) {
            // Nothing else on this day either, so on to the next one.
            self.period += (DAY - time - 1).div_euclid(step);
            return Some(Vec::new());
        }
        let allowed =
            |all: &[i16], n: i64| all.is_empty() || all.iter().any(|a| i64::from(*a) == n);
        let (hour, minute, second) = (time / 3600, time / 60 % 60, time % 60);
        // The same for the rest of an hour or a minute that does not count.
        for (length, fits) in [
            (3600, allowed(&self.rule.hours, hour)),
            (60, unit > 60 || allowed(&self.rule.minutes, minute)),
            (1, unit > 1 || allowed(&self.rule.seconds, second)),
        ] {
            if !fits {
                self.period += (length - time % length - 1).div_euclid(step).max(0);
                return Some(Vec::new());
            }
        }
        let given = |all: &[i16], own: i64| match all {
            [] => vec![own],
            all => all.iter().map(|n| i64::from(*n)).collect(),
        };
        let own = self.start.rem_euclid(DAY);
        let minutes = if unit > 60 {
            given(&self.rule.minutes, own / 60 % 60)
        } else {
            vec![0]
        };
        let seconds = if unit > 1 {
            given(&self.rule.seconds, own % 60)
        } else {
            vec![0]
        };
        let each = |m: &i64| {
            seconds
                .iter()
                .map(move |s| at + m * 60 + s)
                .collect::<Vec<_>>()
        };
        Some(self.placed(minutes.iter().flat_map(each).collect()))
    }

    /// Keeps only the places the rule asks for, such as the last one.
    fn placed(&self, found: Vec<i64>) -> Vec<i64> {
        if self.rule.places.is_empty() {
            return found;
        }
        let pick = |place: &i16| {
            let at = usize::from(place.unsigned_abs()) - 1;
            if *place > 0 {
                found.get(at)
            } else {
                found.iter().rev().nth(at)
            }
        };
        let mut out: Vec<i64> = self.rule.places.iter().filter_map(pick).copied().collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn step(&mut self) -> Option<i64> {
        if !self.said_start {
            self.said_start = true;
            return Some(self.start);
        }
        let mut empty = 0;
        while self.ready.is_empty() {
            empty += 1;
            if empty > barren(self.rule.freq) {
                return None;
            }
            let mut found = self.next_period()?;
            found.retain(|at| *at > self.start);
            found.reverse();
            self.ready = found;
        }
        self.ready.pop()
    }
}

impl Iterator for Walk<'_> {
    type Item = DateTime;

    fn next(&mut self) -> Option<DateTime> {
        loop {
            if self.left == Some(0) {
                return None;
            }
            let at = self.step()?;
            if at > self.until {
                self.left = Some(0);
                return None;
            }
            if let Some(left) = &mut self.left {
                *left -= 1;
            }
            if at >= self.from {
                return days::clock(at);
            }
        }
    }
}

/// Whether a rule falls on its own start.
pub fn picks(rule: &Rule, start: DateTime) -> bool {
    let found = Walk::new(rule, start, None, None).next_period();
    found.is_some_and(|all| all.contains(&days::seconds(start)))
}

/// The first time a new rule falls, from a moment on. "Every two weeks on
/// Monday" starts next Monday, also if this is not one of the two weeks.
pub fn first(rule: &Rule, from: DateTime) -> DateTime {
    let each = Rule {
        every: 1,
        ends: Ends::Never,
        ..rule.clone()
    };
    if picks(&each, from) {
        return from;
    }
    Walk::new(&each, from, None, None).nth(1).unwrap_or(from)
}

fn month_of(year: i64, month: i64) -> impl Iterator<Item = Day> {
    let first = days::of(year, month, 1);
    (1..=days::in_month(year, month)).map(move |day| Day {
        number: first + day - 1,
        year,
        month,
        day,
    })
}

impl Plan {
    fn new(rule: &Rule, start: i64) -> Self {
        let day = start.div_euclid(DAY);
        let weekday = days::weekday(day);
        let on = days::date(day).unwrap_or(days::FIRST);
        let mut months = rule.months.iter().fold(0, |all, m| all | 1 << m);
        let mut month_days = rule.month_days.clone();
        let every = |all: &[(i16, u8)]| {
            all.iter()
                .filter(|(nth, _)| *nth == 0)
                .fold(0, |all, (_, d)| all | 1 << d)
        };
        let mut weekdays = every(&rule.weekdays);
        let names_days =
            !rule.weekdays.is_empty() || !rule.month_days.is_empty() || !rule.year_days.is_empty();
        if !names_days && !rule.weeks.is_empty() {
            weekdays = 1 << weekday;
        } else if !names_days {
            match rule.freq {
                Freq::Yearly => {
                    if months == 0 {
                        months = 1 << on.month();
                    }
                    month_days = vec![on.day().into()];
                }
                Freq::Monthly => month_days = vec![on.day().into()],
                Freq::Weekly => weekdays = 1 << weekday,
                _ => {}
            }
        }
        if months == 0 {
            months = !0;
        }
        let own = start.rem_euclid(DAY);
        let given = |all: &[i16], own: i64| match all {
            [] => vec![own],
            all => all.iter().map(|n| i64::from(*n)).collect(),
        };
        let mut times = Vec::new();
        for hour in given(&rule.hours, own / 3600) {
            for minute in given(&rule.minutes, own / 60 % 60) {
                for second in given(&rule.seconds, own % 60) {
                    times.push(hour * 3600 + minute * 60 + second);
                }
            }
        }
        let nth = rule.weekdays.iter().filter(|(nth, _)| *nth != 0);
        Self {
            months,
            month_days,
            weekdays,
            nth_weekdays: nth.copied().collect(),
            nth_in_month: rule.freq != Freq::Yearly || !rule.months.is_empty(),
            year_days: rule.year_days.clone(),
            weeks: rule.weeks.clone(),
            week_start: rule.week_start.into(),
            times,
        }
    }

    /// Whether a day is one the rule allows.
    fn has(&self, day: &Day) -> bool {
        if self.months & 1 << day.month == 0 {
            return false;
        }
        let long = days::in_month(day.year, day.month);
        if !within(&self.month_days, day.day, long) {
            return false;
        }
        if self.weekdays != 0 || !self.nth_weekdays.is_empty() {
            let weekday = days::weekday(day.number);
            let nth =
                |(nth, on): &(i16, u8)| *on == weekday && self.is_nth(day, long, (*nth).into());
            if self.weekdays & 1 << weekday == 0 && !self.nth_weekdays.iter().any(nth) {
                return false;
            }
        }
        if !self.year_days.is_empty() {
            let (at, long) = in_year(day);
            if !within(&self.year_days, at, long) {
                return false;
            }
        }
        self.weeks.is_empty() || {
            let (week, last) = week_of(day, self.week_start);
            within(&self.weeks, week, last)
        }
    }

    fn is_nth(&self, day: &Day, month: i64, nth: i64) -> bool {
        let (at, long) = if self.nth_in_month {
            (day.day, month)
        } else {
            in_year(day)
        };
        if nth > 0 {
            (at - 1) / 7 + 1 == nth
        } else {
            (long - at) / 7 + 1 == -nth
        }
    }
}

/// Whether a number is in a list that may count from the end. An empty list
/// allows everything.
fn within(all: &[i16], at: i64, last: i64) -> bool {
    let same = |n: &i16| match i64::from(*n) {
        n if n < 0 => last + 1 + n == at,
        n => n == at,
    };
    all.is_empty() || all.iter().any(same)
}

/// Which day of the year it is, and how many there are.
fn in_year(day: &Day) -> (i64, i64) {
    let long = 365 + i64::from(days::is_leap(day.year));
    (day.number - days::of(day.year, 1, 1) + 1, long)
}

/// Which week of its year a day is in, and how many that year has. The first
/// week is the one with at least four days in the new year.
fn week_of(day: &Day, week_start: i64) -> (i64, i64) {
    let first = |year: i64| {
        let new_year = days::of(year, 1, 1);
        let into = (i64::from(days::weekday(new_year)) - week_start).rem_euclid(7);
        if into <= 3 {
            new_year - into
        } else {
            new_year - into + 7
        }
    };
    let mut year = day.year;
    if day.number < first(year) {
        year -= 1;
    } else if day.number >= first(year + 1) {
        year += 1;
    }
    let start = first(year);
    ((day.number - start) / 7 + 1, (first(year + 1) - start) / 7)
}
