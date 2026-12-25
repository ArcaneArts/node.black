//! A sentence, taken apart word by word.

use super::{MONTHS, WEEKDAYS, weekday_of};
use crate::days;
use crate::rule::{Ends, Freq, Rule, Until};
use crate::timing::Timing;
use crate::walk;
use crate::zones::{Zone, Zones};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use nbk_driver::Result;

/// What a sentence says.
#[derive(Debug, Clone, PartialEq)]
pub struct Understood {
    pub title: String,
    pub timing: Timing,
    pub rule: Option<Rule>,
    pub place: Option<String>,
    pub url: Option<String>,
    /// Names after "with".
    pub people: Vec<String>,
    /// Mail addresses.
    pub guests: Vec<String>,
    /// Minutes before it starts.
    pub before: Vec<i64>,
    pub parts: Vec<Piece>,
}

/// What some of the words were taken for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// `day`, `time`, `repeats`, `place`, `people`, `reminder` or `link`.
    pub what: &'static str,
    pub text: String,
    /// Where it stands, counted in letters.
    pub from: usize,
    pub to: usize,
}

/// One word, in lowercase, without the marks around it.
#[derive(Debug, Clone)]
struct Word {
    text: String,
    as_written: String,
    from: usize,
    to: usize,
    /// A comma or the like after it, which ends a place or a name.
    stops: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Clock {
    /// It says am or pm, or has 24 hours.
    Sure(Time),
    /// Twelve hours, and nobody said which half.
    Half(i8, i8),
}

impl Clock {
    /// In the day unless somebody says otherwise: 9 is in the morning and 3 in
    /// the afternoon.
    fn likely(self, evening: bool) -> Time {
        let day = if evening { 1..12 } else { 1..8 };
        match self {
            Self::Sure(time) => time,
            Self::Half(hour, minute) => {
                at(if day.contains(&hour) { hour + 12 } else { hour }, minute)
            }
        }
    }
}

fn at(hour: i8, minute: i8) -> Time {
    Time::new(hour % 24, minute, 0, 0).unwrap_or(Time::MIN)
}

#[derive(Debug, Default)]
struct Found {
    first: Option<Date>,
    last: Option<Date>,
    /// Whether the day was only a weekday, which can also be next week.
    loose: bool,
    /// Somebody said "tonight".
    evening: bool,
    start: Option<Clock>,
    end: Option<Clock>,
    /// In minutes.
    long: Option<i64>,
    whole_day: bool,
    moment: Option<i64>,
    zone: Option<Zone>,
    rule: Option<Rule>,
    /// How long something repeats, and in what.
    lasts: Option<(i64, Freq)>,
}

struct Reader<'a> {
    words: Vec<Word>,
    /// What each word was taken for.
    taken: Vec<Option<&'static str>>,
    now: DateTime,
    zone: &'a Zone,
    zones: &'a Zones,
    /// Whether the clock of whoever wrote it has 24 hours.
    whole: bool,
    found: Found,
}

/// `whole` is whether the clock of whoever wrote it has 24 hours. Then 7:00 is
/// in the morning, and otherwise it is whichever is likely.
pub fn understood(
    text: &str,
    now: DateTime,
    zone: &Zone,
    zones: &Zones,
    whole: bool,
) -> Result<Understood> {
    let mut all = Reader::new(text, now, zone, zones);
    all.whole = whole;
    let before = all.reminders();
    let (url, guests) = all.links();
    all.times();
    let people = all.people();
    let place = all.place();
    let title = all.title();
    let timing = all.timing()?;
    let mut rule = all.found.rule.clone();
    if let Some(rule) = &mut rule {
        all.ending(rule, &timing);
    }
    Ok(Understood {
        title,
        timing,
        rule,
        place,
        url,
        people,
        guests,
        before,
        parts: all.pieces(text),
    })
}

/// Only how something repeats, such as "every 2 weeks on Monday". Nothing, if
/// there are words in it that mean something else.
pub fn repeats(text: &str, zones: &Zones) -> Option<Rule> {
    let zone = Zone::utc();
    let now = days::FIRST.at(0, 0, 0, 0);
    let mut all = Reader::new(text, now, &zone, zones);
    if !text.to_lowercase().starts_with("every") && all.words.len() > 1 {
        all = Reader::new(&format!("every {text}"), now, &zone, zones);
    }
    all.times();
    let clear = all
        .words
        .iter()
        .zip(&all.taken)
        .all(|(word, taken)| taken.is_some() || ["on", "and"].contains(&word.text.as_str()));
    all.found.rule.filter(|_| clear)
}

impl<'a> Reader<'a> {
    fn new(text: &str, now: DateTime, zone: &'a Zone, zones: &'a Zones) -> Self {
        let words = split(text);
        Self {
            taken: vec![None; words.len()],
            words,
            now,
            zone,
            zones,
            whole: false,
            found: Found::default(),
        }
    }

    fn word(&self, at: usize) -> &str {
        match (self.words.get(at), self.taken.get(at)) {
            (Some(word), Some(None)) => &word.text,
            _ => "",
        }
    }

    fn is(&self, at: usize, any: &[&str]) -> bool {
        any.contains(&self.word(at))
    }

    fn take(&mut self, from: usize, to: usize, what: &'static str) {
        for taken in &mut self.taken[from..to] {
            *taken = Some(what);
        }
    }

    /// "remind me 1 hour before", "alert 10 min before".
    fn reminders(&mut self) -> Vec<i64> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.words.len() {
            let start = i;
            i += 1;
            if !self.is(start, &["remind", "reminder", "alert", "alarm"]) {
                continue;
            }
            let mut at = start + 1;
            while self.is(at, &["me", "of", "at"]) {
                at += 1;
            }
            if let Some((minutes, next)) = self.length(at) {
                let next = next + usize::from(self.is(next, &["before", "earlier", "ahead"]));
                self.take(start, next, "reminder");
                out.push(minutes);
                i = next;
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn links(&mut self) -> (Option<String>, Vec<String>) {
        let (mut url, mut guests) = (None, Vec::new());
        for i in 0..self.words.len() {
            let written = self.words[i].as_written.clone();
            let lower = written.to_lowercase();
            if url.is_none() && (lower.starts_with("https://") || lower.starts_with("http://")) {
                url = Some(written);
                self.take(i, i + 1, "link");
            } else if let Some((name, host)) = lower.split_once('@')
                && !name.is_empty()
                && host.contains('.')
            {
                let from = if i > 0 && self.is(i - 1, &["with", "and", "invite"]) {
                    i - 1
                } else {
                    i
                };
                guests.push(written);
                self.take(from, i + 1, "people");
            }
        }
        (url, guests)
    }

    /// Everything about when.
    fn times(&mut self) {
        type Read<'a> = fn(&mut Reader<'a>, usize) -> Option<usize>;
        let all: [(Read<'a>, &'static str); 5] = [
            (Self::rule, "repeats"),
            (Self::day_range, "day"),
            (Self::day, "day"),
            (Self::time_range, "time"),
            (Self::duration, "time"),
        ];
        let mut i = 0;
        while i < self.words.len() {
            let next = all
                .iter()
                .find_map(|(read, what)| Some((read(self, i)?, *what)));
            match next {
                Some((next, what)) if next > i => {
                    self.take(i, next, what);
                    i = next;
                }
                _ => i += 1,
            }
        }
    }

    /// "3 days", "an hour", "1.5 hours", "1h30", in minutes.
    fn length(&self, at: usize) -> Option<(i64, usize)> {
        let unit = |word: &str| match word {
            "m" | "min" | "mins" | "minute" | "minutes" => Some(1.0),
            "h" | "hr" | "hrs" | "hour" | "hours" => Some(60.0),
            "day" | "days" => Some(1440.0),
            "week" | "weeks" => Some(10_080.0),
            _ => None,
        };
        let word = self.word(at);
        if word == "half" {
            let next = at + 1 + usize::from(self.is(at + 1, &["an", "a"]));
            return self.is(next, &["hour"]).then_some((30, next + 1));
        }
        // "1h", "90min" and "1h30" are one word.
        let digits = word
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(word.len());
        if digits > 0 && digits < word.len() {
            let number: f64 = word[..digits].parse().ok()?;
            let rest = &word[digits..];
            let (name, more) = rest.split_at(
                rest.find(|c: char| c.is_ascii_digit())
                    .unwrap_or(rest.len()),
            );
            let more = if more.is_empty() {
                0.0
            } else {
                more.trim_end_matches(['m', 'i', 'n']).parse().ok()?
            };
            return Some(((number * unit(name)? + more) as i64, at + 1)).filter(|(m, _)| *m > 0);
        }
        let number = match word {
            "a" | "an" | "one" => 1.0,
            _ => amount(word)?,
        };
        let mut minutes = number * unit(self.word(at + 1))?;
        let mut next = at + 2;
        if self.is(next, &["and"]) && self.is(next + 1, &["a"]) && self.is(next + 2, &["half"]) {
            minutes += unit(self.word(at + 1))? / 2.0;
            next += 3;
        }
        Some((minutes as i64, next)).filter(|(m, _)| *m > 0)
    }

    /// "for 2 hours", "all day", and for something that repeats "for 6 weeks".
    fn duration(&mut self, at: usize) -> Option<usize> {
        if self.is(at, &["all", "whole"]) && self.is(at + 1, &["day"]) {
            self.found.whole_day = true;
            return Some(at + 2);
        }
        if self.is(at, &["all-day"]) {
            self.found.whole_day = true;
            return Some(at + 1);
        }
        if !self.is(at, &["for"]) {
            return None;
        }
        let unit = match self.word(at + 2) {
            "day" | "days" => Some(Freq::Daily),
            "week" | "weeks" => Some(Freq::Weekly),
            "month" | "months" => Some(Freq::Monthly),
            "year" | "years" => Some(Freq::Yearly),
            _ => None,
        };
        if let (Some(unit), Some(number)) = (unit, count(self.word(at + 1)))
            && (self.found.rule.is_some() || unit > Freq::Weekly)
        {
            self.found.lasts = Some((number, unit));
            return Some(at + 3);
        }
        let (minutes, next) = self.length(at + 1)?;
        self.found.long = Some(minutes);
        Some(next)
    }

    fn weekday(&self, at: usize) -> Option<(u8, bool)> {
        let word = self.word(at).trim_end_matches('.');
        let found = WEEKDAYS.iter().position(|day| {
            let day = day.to_lowercase();
            let short = match day.as_str() {
                "tuesday" => ["tue", "tues"],
                "wednesday" => ["wed", "weds"],
                "thursday" => ["thu", "thurs"],
                other => [&other[..3], &other[..3]].map(|s| match s {
                    "mon" => "mon",
                    "fri" => "fri",
                    "sat" => "sat",
                    _ => "sun",
                }),
            };
            word == day || short.contains(&word) || word.strip_suffix('s') == Some(day.as_str())
        })?;
        Some((u8::try_from(found).ok()?, word.ends_with("days")))
    }

    fn month(&self, at: usize) -> Option<i8> {
        let word = self.word(at).trim_end_matches('.');
        let found = MONTHS.iter().position(|month| {
            let month = month.to_lowercase();
            word == month || word == &month[..3] || (month == "september" && word == "sept")
        })?;
        i8::try_from(found + 1).ok()
    }

    /// "monday, wednesday and friday".
    fn weekdays(&self, at: usize) -> Option<(Vec<u8>, bool, usize)> {
        let (first, mut many) = self.weekday(at)?;
        let (mut all, mut next) = (vec![first], at + 1);
        loop {
            let after = next + usize::from(self.is(next, &["and", "&"]));
            let Some((day, plural)) = self.weekday(after) else {
                break;
            };
            all.push(day);
            many |= plural;
            next = after + 1;
        }
        all.sort_unstable();
        all.dedup();
        Some((all, many, next))
    }

    fn rule(&mut self, at: usize) -> Option<usize> {
        if self.found.rule.is_some() {
            return self.rule_end(at);
        }
        let (rule, next) = self.pattern(at)?;
        self.found.rule = Some(rule);
        Some(next)
    }

    /// "until march 3", "10 times", after a rule.
    fn rule_end(&mut self, at: usize) -> Option<usize> {
        if self.is(at, &["until", "till", "through"])
            && let Some((day, next, _)) = self.one_day(at + 1)
        {
            let rule = self.found.rule.as_mut()?;
            rule.ends = Ends::Until(Until::Day(day));
            return Some(next);
        }
        let times = count(self.word(at)).filter(|_| self.is(at + 1, &["times", "occurrences"]));
        let rule = self.found.rule.as_mut()?;
        rule.ends = Ends::After(u32::try_from(times?).ok()?);
        Some(at + 2)
    }

    fn pattern(&self, at: usize) -> Option<(Rule, usize)> {
        let simple = |freq| Some((Rule::new(freq), at + 1));
        let workdays = || {
            let mut rule = Rule::new(Freq::Weekly);
            rule.weekdays = (0..5).map(|d| (0, d)).collect();
            rule
        };
        match self.word(at) {
            "daily" => return simple(Freq::Daily),
            "weekly" => return simple(Freq::Weekly),
            "monthly" => return simple(Freq::Monthly),
            "yearly" | "annually" => return simple(Freq::Yearly),
            "biweekly" | "fortnightly" => {
                let mut rule = Rule::new(Freq::Weekly);
                rule.every = 2;
                return Some((rule, at + 1));
            }
            "weekdays" => return Some((workdays(), at + 1)),
            "every" | "each" => {}
            "first" | "1st" | "second" | "2nd" | "third" | "3rd" | "fourth" | "4th" | "last" => {
                let (nth, day, next) = self.nth_weekday(at)?;
                let mut rule = Rule::new(Freq::Monthly);
                rule.weekdays = vec![(nth, day)];
                let each = self.is(next, &["of"])
                    && self.is(next + 1, &["each", "every"])
                    && self.is(next + 2, &["month"]);
                return each.then_some((rule, next + 3));
            }
            // "tuesdays", "on tuesdays and thursdays".
            word => {
                let from = at + usize::from(word == "on");
                let (all, many, next) = self.weekdays(from)?;
                let mut rule = Rule::new(Freq::Weekly);
                rule.weekdays = all.into_iter().map(|d| (0, d)).collect();
                return many.then_some((rule, next));
            }
        }
        let mut at = at + 1;
        let mut every = 1;
        if self.is(at, &["other", "second"]) && self.nth_weekday(at).is_none() {
            every = 2;
            at += 1;
        } else if let Some(n) = count(self.word(at)).filter(|n| (1..=1000).contains(n)) {
            every = u32::try_from(n).ok()?;
            at += 1;
        }
        let with = |mut rule: Rule, next| {
            rule.every = every;
            Some((rule, next))
        };
        if self.is(at, &["weekday", "workday", "weekdays", "workdays"]) {
            return with(workdays(), at + 1);
        }
        if let Some((nth, day, next)) = self.nth_weekday(at) {
            let mut rule = Rule::new(Freq::Monthly);
            rule.weekdays = vec![(nth, day)];
            return with(rule, self.of_the_month(next));
        }
        if let Some((all, _, next)) = self.weekdays(at) {
            let mut rule = Rule::new(Freq::Weekly);
            rule.weekdays = all.into_iter().map(|d| (0, d)).collect();
            return with(rule, next);
        }
        if let Some(day) = ordinal(self.word(at)) {
            let mut rule = Rule::new(Freq::Monthly);
            rule.month_days = vec![day];
            return with(rule, self.of_the_month(at + 1));
        }
        let freq = match self.word(at) {
            "day" | "days" => Freq::Daily,
            "week" | "weeks" => Freq::Weekly,
            "month" | "months" => Freq::Monthly,
            "year" | "years" => Freq::Yearly,
            "hour" | "hours" => Freq::Hourly,
            _ => return None,
        };
        let mut rule = Rule::new(freq);
        let mut next = at + 1;
        let on = next + usize::from(self.is(next, &["on"]));
        let on = on + usize::from(self.is(on, &["the"]));
        match freq {
            Freq::Weekly => {
                if let Some((all, _, after)) = self.weekdays(on) {
                    rule.weekdays = all.into_iter().map(|d| (0, d)).collect();
                    next = after;
                }
            }
            Freq::Monthly => {
                if let Some((nth, day, after)) = self.nth_weekday(on) {
                    rule.weekdays = vec![(nth, day)];
                    next = after;
                } else if let Some(day) = ordinal(self.word(on)) {
                    rule.month_days = vec![day];
                    next = on + 1;
                } else if self.is(on, &["last"]) && self.is(on + 1, &["day"]) {
                    rule.month_days = vec![-1];
                    next = on + 2;
                }
            }
            _ => {}
        }
        with(rule, next)
    }

    /// "first monday", "last friday".
    fn nth_weekday(&self, at: usize) -> Option<(i16, u8, usize)> {
        let nth = match self.word(at) {
            "first" | "1st" => 1,
            "second" | "2nd" => 2,
            "third" | "3rd" => 3,
            "fourth" | "4th" => 4,
            "last" => -1,
            _ => return None,
        };
        Some((nth, self.weekday(at + 1)?.0, at + 2))
    }

    fn of_the_month(&self, at: usize) -> usize {
        let of = self.is(at, &["of", "in"])
            && self.is(at + 1, &["the", "each", "every"])
            && self.is(at + 2, &["month"]);
        if of { at + 3 } else { at }
    }

    fn today(&self) -> Date {
        self.now.date()
    }

    /// The next time this day of the year comes.
    fn in_year(&self, month: i8, day: i8, year: Option<i16>) -> Option<Date> {
        let today = self.today();
        match year {
            Some(year) => Date::new(year, month, day).ok(),
            // Up to four years, for February 29.
            None => (0..=8)
                .filter_map(|n| Date::new(today.year() + n, month, day).ok())
                .find(|d| *d >= today),
        }
    }

    /// A day somebody names, and whether it was only a weekday.
    fn one_day(&self, at: usize) -> Option<(Date, usize, bool)> {
        let today = self.today();
        let after = |n: i64| days::later(today, n);
        let sure = |day: Option<Date>, next| Some((day?, next, false));
        match self.word(at) {
            "today" => return sure(Some(today), at + 1),
            "tomorrow" | "tmrw" | "tomorow" => return sure(after(1), at + 1),
            "yesterday" => return sure(after(-1), at + 1),
            "day" if self.is(at + 1, &["after"]) && self.is(at + 2, &["tomorrow"]) => {
                return sure(after(2), at + 3);
            }
            "in" => {
                let n = count(self.word(at + 1))
                    .or_else(|| self.is(at + 1, &["a", "an"]).then_some(1))?;
                let unit = match self.word(at + 2) {
                    "day" | "days" => return sure(after(n), at + 3),
                    "week" | "weeks" => return sure(after(n.checked_mul(7)?), at + 3),
                    "month" | "months" => jiff::Span::new().try_months(n).ok()?,
                    "year" | "years" => jiff::Span::new().try_years(n).ok()?,
                    _ => return None,
                };
                return sure(today.checked_add(unit).ok(), at + 3);
            }
            "next" | "this" | "coming" => {
                let next = self.is(at, &["next"]);
                let monday = -i64::from(weekday_of(today));
                if let Some((day, _)) = self.weekday(at + 1) {
                    // This week's, or next week's. Not simply the one after.
                    let week = if next { 7 } else { 0 };
                    let found = monday + week + i64::from(day);
                    return sure(
                        after(if !next && found < 0 { found + 7 } else { found }),
                        at + 2,
                    );
                }
                return match self.word(at + 1) {
                    "week" if next => sure(after(monday + 7), at + 2),
                    "month" if next => sure(today.last_of_month().tomorrow().ok(), at + 2),
                    "weekend" => sure(after(monday + 5 + if next { 7 } else { 0 }), at + 2),
                    _ => None,
                };
            }
            _ => {}
        }
        if let Some((day, false)) = self.weekday(at) {
            let days = (i64::from(day) - i64::from(weekday_of(today))).rem_euclid(7);
            let next = at + 1;
            // "friday december 25" says it twice.
            let exact = self.one_day(next + usize::from(self.is(next, &["the"])));
            if let Some((date, next, false)) = exact.filter(|(date, _, _)| weekday_of(*date) == day)
            {
                return Some((date, next, false));
            }
            return Some((after(days)?, next, true));
        }
        if let Some(day) = numbers(self.word(at), self.zone, today) {
            return sure(Some(day), at + 1);
        }
        let year = |at: usize| {
            self.word(at)
                .parse::<i16>()
                .ok()
                .filter(|y| (1900..=2999).contains(y))
        };
        if let Some(month) = self.month(at) {
            let day = day_of_month(self.word(at + 1))?;
            let year = year(at + 2);
            return sure(
                self.in_year(month, day, year),
                at + 2 + usize::from(year.is_some()),
            );
        }
        let day = day_of_month(self.word(at))?;
        let of = at + 1 + usize::from(self.is(at + 1, &["of"]));
        if let Some(month) = self.month(of) {
            let year = year(of + 1);
            return sure(
                self.in_year(month, day, year),
                of + 1 + usize::from(year.is_some()),
            );
        }
        // "the 15th", in this month or a later one.
        ordinal(self.word(at)).filter(|n| *n > 0)?;
        let mut month = today.first_of_month();
        for _ in 0..13 {
            if let Ok(found) = Date::new(month.year(), month.month(), day)
                && found >= today
            {
                return sure(Some(found), at + 1);
            }
            month = month.last_of_month().tomorrow().ok()?;
        }
        None
    }

    fn day(&mut self, at: usize) -> Option<usize> {
        if self.found.first.is_some() {
            return None;
        }
        // "in 2 hours" is a time and a day at once.
        if self.is(at, &["in"])
            && let Some((minutes, next)) = self.length(at + 1)
            && minutes < 1440
        {
            let from = self.zone.moment(self.now) + minutes * 60_000;
            // To the whole minute.
            self.found.moment = Some(from.div_euclid(60_000) * 60_000);
            return Some(next);
        }
        let evening = self.is(at, &["tonight"]);
        if evening {
            self.found.first = Some(self.today());
            self.found.evening = true;
            self.found.start.get_or_insert(Clock::Sure(at_hour(19)));
            return Some(at + 1);
        }
        let from = at + usize::from(self.is(at, &["on", "the"]));
        let from = from + usize::from(from > at && self.is(from, &["the"]));
        let (day, next, loose) = self.one_day(from)?;
        (self.found.first, self.found.loose) = (Some(day), loose);
        let part = match self.word(next) {
            "morning" => 9,
            "afternoon" => 14,
            "evening" | "night" => 19,
            _ => return Some(next),
        };
        self.found.evening = part == 19;
        if self.found.start.is_none() {
            self.found.start = Some(Clock::Sure(at_hour(part)));
        }
        Some(next + 1)
    }

    /// "dec 24 to 26", "24-26 december", "monday to wednesday".
    fn day_range(&mut self, at: usize) -> Option<usize> {
        const TO: [&str; 5] = ["to", "-", "until", "till", "through"];
        if self.found.first.is_some() {
            return None;
        }
        let from = at + usize::from(self.is(at, &["from", "on"]));
        // "24-26 december": the month comes after both.
        if let (Some(a), true, Some(b)) = (
            day_of_month(self.word(from)),
            self.is(from + 1, &TO),
            day_of_month(self.word(from + 2)),
        ) && let Some(month) = self.month(from + 3)
        {
            let year = self
                .word(from + 4)
                .parse::<i16>()
                .ok()
                .filter(|y| (1900..=2999).contains(y));
            let first = self.in_year(month, a, year)?;
            self.found.first = Some(first);
            self.found.last = Date::new(first.year(), month, b)
                .ok()
                .filter(|last| *last >= first);
            return Some(from + 4 + usize::from(year.is_some()));
        }
        let (first, next, loose) = self.one_day(from)?;
        if !self.is(next, &TO) {
            return None;
        }
        let (last, next) = match day_of_month(self.word(next + 1)) {
            // "dec 24 to 26", unless a month follows, which makes it "to 2 jan".
            Some(day) if self.month(next + 2).is_none() && !loose => {
                (Date::new(first.year(), first.month(), day).ok()?, next + 2)
            }
            _ => {
                let (mut last, next, loose) = self.one_day(next + 1)?;
                while loose && last < first {
                    last = days::later(last, 7)?;
                }
                (last, next)
            }
        };
        if last < first {
            return None;
        }
        (self.found.first, self.found.last) = (Some(first), Some(last));
        Some(next)
    }

    /// A time on a clock. `asked` says that a word before it promises one, so a
    /// bare number is enough.
    fn clock(&self, at: usize, asked: bool) -> Option<(Clock, usize)> {
        match self.word(at) {
            "noon" | "midday" => return Some((Clock::Sure(at_hour(12)), at + 1)),
            "midnight" => return Some((Clock::Sure(at_hour(0)), at + 1)),
            "half" if self.is(at + 1, &["past"]) => {
                let (Clock::Half(hour, 0), next) = self.clock(at + 2, true)? else {
                    return None;
                };
                return Some((Clock::Half(hour, 30), next));
            }
            "quarter" if self.is(at + 1, &["past", "to"]) => {
                let (Clock::Half(hour, 0), next) = self.clock(at + 2, true)? else {
                    return None;
                };
                let past = self.is(at + 1, &["past"]);
                let before = if hour == 1 { 12 } else { hour - 1 };
                return Some((
                    if past {
                        Clock::Half(hour, 15)
                    } else {
                        Clock::Half(before, 45)
                    },
                    next,
                ));
            }
            _ => {}
        }
        let word = self.word(at);
        let (digits, mut half) = match word.strip_suffix("am").or_else(|| word.strip_suffix("a.m"))
        {
            Some(digits) => (digits, Some(false)),
            None => match word.strip_suffix("pm").or_else(|| word.strip_suffix("p.m")) {
                Some(digits) => (digits, Some(true)),
                None => (word, None),
            },
        };
        let mut next = at + 1;
        if half.is_none() {
            half = match self.word(next) {
                "am" | "a.m" => Some(false),
                "pm" | "p.m" => Some(true),
                _ => None,
            };
            next += usize::from(half.is_some());
        }
        let (hour, minute, exact) = match digits.split_once([':', '.', 'h']) {
            Some((hour, minute)) if minute.len() == 2 => (
                hour,
                minute.parse::<i8>().ok()?,
                digits.contains([':', 'h']) || half.is_some(),
            ),
            None => (digits, 0, false),
            _ => return None,
        };
        let short = !hour.is_empty() && hour.len() <= 2 && hour.bytes().all(|b| b.is_ascii_digit());
        let hour = hour.parse::<i8>().ok().filter(|_| short)?;
        let o_clock = self.is(next, &["o'clock", "oclock"]);
        next += usize::from(o_clock && half.is_none());
        if !(exact || half.is_some() || asked || o_clock) || !(0..60).contains(&minute) {
            return None;
        }
        let clock = match half {
            Some(late) if (1..=12).contains(&hour) => {
                Clock::Sure(at_time(hour % 12 + if late { 12 } else { 0 }, minute))
            }
            Some(_) => return None,
            // "9:30" could be either, "09:30" and "15:30" could not.
            None if (1..=12).contains(&hour)
                && !(exact && (self.whole || digits.starts_with('0'))) =>
            {
                Clock::Half(hour, minute)
            }
            None if (0..24).contains(&hour) => Clock::Sure(at_time(hour, minute)),
            None => return None,
        };
        Some((clock, next))
    }

    /// "at 3", "3-4pm", "from 9 to 5", "until 6".
    fn time_range(&mut self, at: usize) -> Option<usize> {
        if self.found.start.is_some()
            && self.is(at, &["until", "till", "to"])
            && self.found.end.is_none()
        {
            let (end, next) = self.clock(at + 1, true)?;
            self.found.end = Some(end);
            return Some(self.zone_after(next));
        }
        let evening = matches!(self.found.start, Some(Clock::Sure(t)) if t.minute() == 0)
            && self.found.first.is_some();
        if self.found.start.is_some() && !evening {
            return None;
        }
        let asks = self.is(at, &["at", "from", "@", "around", "by"]);
        let from = at + usize::from(asks);
        // "3-4pm": the second one says that both are times.
        let range = |next: usize| self.is(next, &["-", "to", "until", "till"]);
        let pair = || {
            let (start, next) = self.clock(from, true)?;
            let (end, after) = self.clock(next + 1, true).filter(|_| range(next))?;
            let sure =
                asks || self.clock(from, false).is_some() || self.clock(next + 1, false).is_some();
            sure.then_some((start, end, after))
        };
        if let Some((start, end, next)) = pair() {
            (self.found.start, self.found.end) = (Some(start), Some(end));
            return Some(self.zone_after(next));
        }
        let (start, next) = self.clock(from, asks)?;
        // "from" and "by" promise more than a time.
        self.found.start = Some(start);
        Some(self.zone_after(next))
    }

    /// "CET", "Tokyo time".
    fn zone_after(&mut self, at: usize) -> usize {
        let short = match self.word(at) {
            "utc" | "gmt" => "UTC",
            "cet" | "cest" => "Europe/Berlin",
            "bst" => "Europe/London",
            "et" | "est" | "edt" => "America/New_York",
            "ct" | "cst" | "cdt" => "America/Chicago",
            "mt" | "mst" | "mdt" => "America/Denver",
            "pt" | "pst" | "pdt" => "America/Los_Angeles",
            "jst" => "Asia/Tokyo",
            _ => "",
        };
        if let Some(zone) = self.zones.get(short).filter(|_| !short.is_empty()) {
            self.found.zone = Some(zone);
            return at + 1;
        }
        let from = at + usize::from(self.is(at, &["in"]));
        for words in 1..=2 {
            if !self.is(from + words, &["time"]) {
                continue;
            }
            let city: Vec<&str> = (from..from + words).map(|i| self.word(i)).collect();
            let city = format!("/{}", city.join("_"));
            let found = self
                .zones
                .names()
                .into_iter()
                .find(|name| name.to_lowercase().ends_with(&city));
            if let Some(zone) = found.and_then(|name| self.zones.get(&name)) {
                self.found.zone = Some(zone);
                return from + words + 1;
            }
        }
        at
    }

    fn capital(&self, at: usize) -> bool {
        let word = self.words.get(at).filter(|_| self.taken[at].is_none());
        word.is_some_and(|w| w.as_written.chars().next().is_some_and(char::is_uppercase))
    }

    /// Names after "with". They stay in the title.
    fn people(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..self.words.len() {
            if !self.is(i, &["with"]) {
                continue;
            }
            let mut at = i + 1;
            loop {
                let from = at;
                while self.capital(at) && (at == from || !self.words[at - 1].stops) {
                    at += 1;
                }
                // A name in small letters is one word.
                if at == from
                    && !self.word(at).is_empty()
                    && !self.is(at, &["the", "a", "my", "our", "at", "in", "and"])
                {
                    at += 1;
                }
                if at == from {
                    break;
                }
                let name: Vec<&str> = self.words[from..at]
                    .iter()
                    .map(|w| w.as_written.as_str())
                    .collect();
                out.push(name.join(" "));
                let more = self.is(at, &["and", "&"]);
                if !more && !self.words[at - 1].stops {
                    break;
                }
                at += usize::from(more);
            }
        }
        out
    }

    /// "at the harbor", "in room 3", "@ Dana's".
    fn place(&mut self) -> Option<String> {
        for i in 0..self.words.len() {
            let at = self.is(i, &["at", "@"]);
            let within = self.is(i, &["in"])
                && (self.capital(i + 1) || self.is(i + 1, &["the", "room", "my", "our"]));
            if !at && !within {
                continue;
            }
            let mut end = i + 1;
            while end < self.words.len()
                && self.taken[end].is_none()
                && !self.is(end, &["with", "about", "for", "on"])
            {
                end += 1;
                if self.words[end - 1].stops {
                    break;
                }
            }
            if end > i + 1 {
                let words: Vec<&str> = self.words[i + 1..end]
                    .iter()
                    .map(|w| w.as_written.as_str())
                    .collect();
                let place = capital(&words.join(" "));
                self.take(i, end, "place");
                return Some(place);
            }
        }
        None
    }

    /// Everything that is left.
    fn title(&self) -> String {
        const LOOSE: [&str; 9] = ["on", "at", "from", "in", "@", "-", "and", "by", "for"];
        let mut left: Vec<(usize, &Word)> = Vec::new();
        for (i, word) in self.words.iter().enumerate() {
            if self.taken[i].is_none() {
                left.push((i, word));
            }
        }
        // A small word that led to something that is gone now.
        let leads = |i: usize| self.taken.get(i + 1).is_none_or(Option::is_some);
        left.retain(|(i, word)| !(LOOSE.contains(&word.text.as_str()) && leads(*i)));
        let title: Vec<&str> = left
            .iter()
            .map(|(_, word)| word.as_written.as_str())
            .collect();
        let title = capital(
            title
                .join(" ")
                .trim_matches(|c: char| c == ',' || c == '-' || c.is_whitespace()),
        );
        if title.is_empty() {
            "New event".into()
        } else {
            title
        }
    }

    fn timing(&self) -> Result<Timing> {
        let found = &self.found;
        let zone = found.zone.clone().unwrap_or_else(|| self.zone.clone());
        let long = found.long.unwrap_or(60);
        if let Some(from) = found.moment {
            let clock = |at| zone.clock(at);
            let (from, to) = (clock(from), clock(from + long * 60_000));
            return Timing::Clock {
                from,
                to,
                zone,
                to_zone: None,
            }
            .checked();
        }
        let now = zone.clock(self.zone.moment(self.now));
        let says_day = found.first.is_some() || found.rule.is_some();
        if found.whole_day || (found.start.is_none() && says_day) {
            let first = self.first_day(now.date(), None);
            let last = match (found.last, found.lasts) {
                (Some(last), _) => last,
                (None, Some((n, unit))) if found.rule.is_none() => {
                    let after = crate::words::read::add(first, n, unit);
                    after.and_then(|d| days::later(d, -1)).unwrap_or(first)
                }
                (None, _) => {
                    days::later(first, (found.long.unwrap_or(0) - 1).div_euclid(1440).max(0))
                        .unwrap_or(first)
                }
            };
            return Timing::Days { first, last }.checked();
        }
        let Some(start) = found.start else {
            // Nothing about when: the next whole hour.
            let next = days::seconds(now).div_euclid(3600) * 3600 + 3600;
            let from = days::clock(next).unwrap_or(now);
            let to = zone.clock(zone.moment(from) + long * 60_000);
            return Timing::Clock {
                from,
                to,
                zone,
                to_zone: None,
            }
            .checked();
        };
        let (start, end) = match (start, found.end) {
            // "3-4pm" is one afternoon, and "11-1pm" starts in the morning.
            (Clock::Half(hour, minute), Some(Clock::Sure(end))) => {
                let same = at_time(hour % 12 + if end.hour() >= 12 { 12 } else { 0 }, minute);
                let other = at_time(hour % 12 + if end.hour() >= 12 { 0 } else { 12 }, minute);
                (if same < end { same } else { other }, Some(end))
            }
            (start, Some(Clock::Half(hour, minute))) => {
                let start = start.likely(found.evening);
                let (early, late) = (at_time(hour % 12, minute), at_time(hour % 12 + 12, minute));
                (start, Some(if early > start { early } else { late }))
            }
            (start, end) => (
                start.likely(found.evening),
                end.map(|end| end.likely(found.evening)),
            ),
        };
        let first = self.first_day(now.date(), Some((start, now.time())));
        let from = first.to_datetime(start);
        let to = match (end, found.last) {
            (Some(end), last) => {
                let day = last.unwrap_or(first);
                let after = last.is_none() && end <= start;
                let day = if after {
                    days::later(day, 1).unwrap_or(day)
                } else {
                    day
                };
                day.to_datetime(end)
            }
            (None, Some(last)) => last.to_datetime(start),
            (None, None) => zone.clock(zone.moment(from) + long * 60_000),
        };
        Timing::Clock {
            from,
            to,
            zone,
            to_zone: None,
        }
        .checked()
    }

    /// The day it starts, which is not over yet.
    fn first_day(&self, today: Date, time: Option<(Time, Time)>) -> Date {
        let found = &self.found;
        let gone = |day: Date| day == today && time.is_some_and(|(start, now)| start <= now);
        let Some(rule) = &found.rule else {
            return match found.first {
                Some(day) if found.loose && gone(day) => days::later(day, 7).unwrap_or(day),
                Some(day) => day,
                None if gone(today) => days::later(today, 1).unwrap_or(today),
                None => today,
            };
        };
        let mut day = found.first.unwrap_or(today);
        if found.first.is_none() && gone(day) {
            day = days::later(day, 1).unwrap_or(day);
        }
        walk::first(rule, day.at(12, 0, 0, 0)).date()
    }

    /// When a rule stops, for "for 6 weeks" and "until march".
    fn ending(&self, rule: &mut Rule, timing: &Timing) {
        let start = timing.start();
        if let Some((n, unit)) = self.found.lasts
            && let Some(day) = add(start.date(), n, unit).and_then(|d| days::later(d, -1))
        {
            rule.ends = Ends::Until(Until::Day(day));
        }
        let Ends::Until(Until::Day(day)) = rule.ends else {
            return;
        };
        if !timing.is_days() {
            let last = day.at(23, 59, 59, 0);
            let moment =
                Timestamp::from_millisecond(timing.zone().moment(last)).unwrap_or(Timestamp::MAX);
            rule.ends = Ends::Until(if timing.zone().is_floating() {
                Until::Clock(last)
            } else {
                Until::Moment(moment)
            });
        }
    }

    fn pieces(&self, text: &str) -> Vec<Piece> {
        let letters: Vec<char> = text.chars().collect();
        let mut out: Vec<Piece> = Vec::new();
        for (word, taken) in self.words.iter().zip(&self.taken) {
            let Some(what) = taken else { continue };
            match out.last_mut() {
                Some(last)
                    if last.what == *what
                        && letters[last.to..word.from]
                            .iter()
                            .all(|c| !c.is_alphanumeric()) =>
                {
                    last.to = word.to;
                }
                _ => out.push(Piece {
                    what,
                    text: String::new(),
                    from: word.from,
                    to: word.to,
                }),
            }
        }
        for piece in &mut out {
            piece.text = letters[piece.from..piece.to].iter().collect();
        }
        out
    }
}

fn add(day: Date, n: i64, unit: Freq) -> Option<Date> {
    let span = jiff::Span::new();
    let span = match unit {
        Freq::Daily => return days::later(day, n),
        Freq::Weekly => return days::later(day, n.checked_mul(7)?),
        Freq::Monthly => span.try_months(n),
        _ => span.try_years(n),
    };
    day.checked_add(span.ok()?).ok()
}

fn at_hour(hour: i8) -> Time {
    at(hour, 0)
}

fn at_time(hour: i8, minute: i8) -> Time {
    at(hour, minute)
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}

/// Splits at spaces, and at a dash between two things such as `3-4pm`.
fn split(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let letters: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < letters.len() {
        if letters[i].is_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < letters.len() && !letters[i].is_whitespace() {
            i += 1;
        }
        let word: String = letters[start..i].iter().collect();
        let dash = |c: char| c == '-' || c == '–' || c == '—';
        let starts = |c: Option<&char>| c.is_some_and(char::is_ascii_digit);
        let cut = (start + 1..i.saturating_sub(1))
            .find(|at| dash(letters[*at]) && starts(letters.get(at + 1)));
        let single = word.chars().filter(|c| dash(*c)).count() == 1;
        let ranges = [Some((start, i)), None, None];
        let pieces = match cut.filter(|_| single && letters[start].is_ascii_digit()) {
            Some(at) => [Some((start, at)), Some((at, at + 1)), Some((at + 1, i))],
            None => ranges,
        };
        for (from, to) in pieces.into_iter().flatten() {
            out.extend(one_word(&letters, from, to));
        }
    }
    out
}

fn one_word(letters: &[char], mut from: usize, mut to: usize) -> Option<Word> {
    if to == from + 1 && matches!(letters[from], '-' | '–' | '—' | '@' | '&') {
        let as_written = letters[from].to_string();
        let text = if letters[from] == '–' || letters[from] == '—' {
            "-".into()
        } else {
            as_written.clone()
        };
        return Some(Word {
            text,
            as_written,
            from,
            to,
            stops: false,
        });
    }
    let end = to;
    while from < to && matches!(letters[from], '(' | '[' | '"' | '“' | '\'' | ',') {
        from += 1;
    }
    while to > from
        && matches!(
            letters[to - 1],
            ',' | ';' | ':' | '.' | '!' | '?' | ')' | ']' | '"' | '”'
        )
    {
        to -= 1;
    }
    // A question mark belongs to the title, and a comma does not.
    let shown = letters[to..end]
        .iter()
        .take_while(|c| matches!(c, '!' | '?'))
        .count();
    let as_written: String = letters[from..to + shown].iter().collect();
    let text: String = letters[from..to].iter().collect::<String>().to_lowercase();
    (from < to).then_some(Word {
        text,
        as_written,
        from,
        to,
        stops: to < end,
    })
}

fn amount(word: &str) -> Option<f64> {
    word.parse::<f64>()
        .ok()
        .filter(|n| *n > 0.0 && *n < 10_000.0)
        .or_else(|| count(word).map(|n| n as f64))
}

/// A whole number, also in words.
fn count(word: &str) -> Option<i64> {
    const NAMES: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    let named = NAMES
        .iter()
        .position(|name| *name == word)
        .and_then(|n| i64::try_from(n + 1).ok());
    let plain = word.bytes().all(|b| b.is_ascii_digit()) && word.len() <= 4;
    named
        .or_else(|| word.parse().ok().filter(|_| plain))
        .filter(|n| *n > 0)
}

/// `15th`.
fn ordinal(word: &str) -> Option<i16> {
    let digits = ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|end| word.strip_suffix(end))?;
    digits.parse().ok().filter(|n| (1..=31).contains(n))
}

/// `24` or `24th`.
fn day_of_month(word: &str) -> Option<i8> {
    let plain = word
        .parse::<i16>()
        .ok()
        .filter(|_| word.bytes().all(|b| b.is_ascii_digit()) && word.len() <= 2);
    let day = ordinal(word).or(plain).filter(|n| (1..=31).contains(n))?;
    i8::try_from(day).ok()
}

/// `2026-12-24`, `24.12.2026`, `24/12` or `12/24`.
fn numbers(word: &str, zone: &Zone, today: Date) -> Option<Date> {
    if let Ok(day) = word.parse::<Date>()
        && word.len() == 10
    {
        return Some(day);
    }
    let mark = ['/', '.'].into_iter().find(|mark| word.contains(*mark))?;
    let parts: Vec<&str> = word.trim_end_matches(mark).split(mark).collect();
    let all: Vec<i16> = parts
        .iter()
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let (a, b, year) = match all.as_slice() {
        [a, b] => (*a, *b, None),
        [a, b, year] => (*a, *b, Some(if *year < 100 { year + 2000 } else { *year })),
        _ => return None,
    };
    // `3.30` is more often a time.
    if mark == '.' && year.is_none() && !word.ends_with('.') {
        return None;
    }
    // In America the month comes first, unless that makes no sense.
    let american = mark == '/'
        && zone
            .name
            .as_deref()
            .is_some_and(|z| z.starts_with("America/"));
    let (day, month) = match (a, b) {
        (a, b) if b > 12 => (b, a),
        (a, b) if a > 12 => (a, b),
        (a, b) if american => (b, a),
        (a, b) => (a, b),
    };
    let (day, month) = (i8::try_from(day).ok()?, i8::try_from(month).ok()?);
    match year {
        Some(year) => Date::new(year, month, day).ok(),
        None => (0..=8)
            .filter_map(|n| Date::new(today.year() + n, month, day).ok())
            .find(|d| *d >= today),
    }
}
