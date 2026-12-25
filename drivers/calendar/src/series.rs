//! An event with everything that belongs to it, and what falls when.
//!
//! Three things keep an occurrence from getting lost or doubled, also when two
//! people change the same series while apart:
//!
//! - **Every changed occurrence is a record of its own**, called a change, and
//!   its ID comes from the series and the [`Key`] of the occurrence. Two
//!   different ones never touch the same record, and the same one always does.
//! - **A key is the day an occurrence first fell on.** When the whole series
//!   moves by a day, the part it is in remembers the shift. So a change made
//!   before the move still finds its occurrence after it.
//! - **"This and later" adds a part** and says from which key it counts. The part
//!   before it ends where the next one starts, whatever its own rule says. So
//!   two parts can never both have the same occurrence.

use crate::days::{self, DAY};
use crate::rule::{Ends, Rule, Until};
use crate::timing::Timing;
use crate::walk::Walk;
use crate::zones::{Zone, Zones};
use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use nbk_driver::{Change, Error, Fields, Record, Result, Value};
use std::collections::BTreeMap;
use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

/// What a changed occurrence can have of its own. Apart from when it is.
pub const PLAIN: [&str; 9] = [
    "title", "place", "notes", "url", "links", "tags", "color", "busy", "status",
];

/// What is longer than this, or falls more than once, is marked, so a calendar
/// can find everything else by when it ends. In milliseconds.
pub const LONG: i64 = 31 * DAY * 1000;

/// What a part of a series has that follows from the rest.
const WORKED_OUT: [&str; 8] = [
    "repeats", "also", "shift", "since", "series", "first", "last", "wide",
];

/// Which occurrence: the day it first fell on, with the time if there can be
/// several on a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    day: Date,
    time: Option<Time>,
}

impl Display for Key {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.day.strftime("%Y%m%d"))?;
        self.time
            .map_or(Ok(()), |time| write!(f, "t{}", time.strftime("%H%M%S")))
    }
}

impl FromStr for Key {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        let bad = || {
            Error::bad_input(
                "key",
                format!("{text:?} is not one of the times this falls on"),
            )
        };
        let (day, time) = text
            .split_once('t')
            .map_or((text, None), |(day, time)| (day, Some(time)));
        let day = Date::strptime("%Y%m%d", day).map_err(|_| bad())?;
        let time = time
            .map(|t| Time::strptime("%H%M%S", t).map_err(|_| bad()))
            .transpose()?;
        Ok(Self { day, time })
    }
}

impl Key {
    /// For when only the day is known.
    pub fn day(day: Date) -> Self {
        Self { day, time: None }
    }
}

/// An event, or the part of a series that has the same rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub id: String,
    /// Everything that is not worked out from the rest.
    pub fields: Fields,
    pub timing: Timing,
    pub rule: Option<Rule>,
    /// Times added by hand, on the clock of the event.
    pub also: Vec<DateTime>,
    /// How many days it moved since its keys were given out.
    pub shift: i64,
    /// The first key this part has. The first part has none.
    pub since: Option<Key>,
}

/// What one occurrence has of its own.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Own {
    /// Somebody took it out.
    pub gone: bool,
    pub fields: Fields,
    /// What the series has and this one does not.
    pub blank: Vec<String>,
    pub timing: Option<Timing>,
}

/// An event with all of its parts and changes.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    /// The ID of the first part. Changes, guests and reminders belong to this.
    pub line: String,
    pub parts: Vec<Part>,
    pub own: BTreeMap<Key, Own>,
}

/// One time that something falls.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    /// Which part of the series, by its place in the list.
    pub part: usize,
    /// Which one. `None` if it does not repeat.
    pub key: Option<Key>,
    pub timing: Timing,
    /// When it would be if nobody had moved it.
    pub planned: Timing,
    /// The key its change was saved under.
    pub changed: Option<Key>,
}

/// The time somebody is looking at, and the clock they go by.
#[derive(Debug, Clone)]
pub struct Window {
    pub from: i64,
    pub to: i64,
    pub viewer: Zone,
}

impl Window {
    /// Whether something overlaps it. A moment without length counts at its
    /// start.
    pub fn has(&self, (start, end): (i64, i64)) -> bool {
        start < self.to && (end > self.from || (start == end && start >= self.from))
    }
}

fn clamped(seconds: i64) -> DateTime {
    let last = days::LAST.at(23, 59, 59, 0);
    let clock = days::clock(seconds);
    clock.unwrap_or(if seconds < 0 {
        days::FIRST.at(0, 0, 0, 0)
    } else {
        last
    })
}

impl Part {
    pub fn read(record: &Record, zones: &Zones) -> Result<Self> {
        let rule = match record.text("repeats") {
            "" => None,
            text => Some(text.parse()?),
        };
        let clock = |text: &str| {
            text.parse::<DateTime>()
                .map_err(|_| Error::bad_input("also", "is not a time"))
        };
        let mut also = record
            .texts("also")
            .into_iter()
            .map(clock)
            .collect::<Result<Vec<_>>>()?;
        also.sort_unstable();
        let since = match record.text("since") {
            "" => None,
            text => Some(text.parse()?),
        };
        let shift = record.number("shift").unwrap_or_default();
        if shift.abs() > 4_000_000 {
            return Err(Error::bad_input("shift", "is too far"));
        }
        let mut fields = record.fields.clone();
        for field in crate::timing::FIELDS.iter().chain(&WORKED_OUT) {
            fields.remove(*field);
        }
        Ok(Self {
            id: record.id.clone(),
            fields,
            timing: Timing::read(record, zones)?,
            rule,
            also,
            shift,
            since,
        })
    }

    /// As a record of the series with this ID.
    pub fn record(&self, line: &str) -> Record {
        let mut out = Record {
            kind: "event".into(),
            id: self.id.clone(),
            fields: self.fields.clone(),
        };
        self.timing.write(&mut out.fields);
        let mut set = |field: &str, value: Value| out.fields.insert(field.into(), value);
        if let Some(rule) = &self.rule {
            set("repeats", rule.to_string().into());
        }
        if !self.also.is_empty() {
            set("also", self.also.iter().map(ToString::to_string).collect());
        }
        if self.shift != 0 {
            set("shift", self.shift.into());
        }
        if let Some(since) = self.since {
            set("since", since.to_string().into());
        }
        if self.id != line {
            set("series", line.into());
        }
        let (first, last) = self.reach();
        set("first", first.into());
        if let Some(last) = last {
            set("last", last.into());
        }
        let long = last.is_none_or(|last| last - first > LONG);
        if self.repeats() || self.since.is_some() || self.id != line || long {
            set("wide", true.into());
        }
        out
    }

    /// From the start of the first to the end of the last, or without an end.
    /// Only to find what might matter, so whole days count as if in UTC.
    fn reach(&self) -> (i64, Option<i64>) {
        let utc = Zone::utc();
        let (first, end) = self.timing.span(&utc);
        let ends = |at: DateTime| self.timing.at(at).span(&utc).1;
        let last = match self.rule.as_ref().map(|r| (r, r.ends)) {
            None => Some(end),
            Some((_, Ends::Never)) => None,
            Some((_, Ends::Until(until))) => Some(ends(until.on_clock(self.zone().rules(&utc)))),
            // A very long count is as good as none.
            Some((rule, Ends::After(count))) => (count <= 5000)
                .then(|| self.walk(rule, None).last())
                .flatten()
                .map(ends),
        };
        let also = self.also.last().map(|at| ends(*at));
        (first, last.map(|last| last.max(also.unwrap_or(last))))
    }

    fn zone(&self) -> Zone {
        self.timing.zone()
    }

    fn walk<'a>(&self, rule: &'a Rule, from: Option<DateTime>) -> Walk<'a> {
        let until = match rule.ends {
            Ends::Until(until) => Some(until.on_clock(self.zone().rules(&Zone::utc()))),
            _ => None,
        };
        Walk::new(rule, self.timing.start(), until, from)
    }

    pub fn repeats(&self) -> bool {
        self.rule.is_some() || !self.also.is_empty()
    }

    /// Whether a day alone is not enough to say which one is meant.
    fn needs_time(&self) -> bool {
        !self.timing.is_days()
            && (!self.also.is_empty() || self.rule.as_ref().is_some_and(Rule::many_a_day))
    }

    /// The key of an occurrence, from when it falls now.
    pub fn key(&self, at: DateTime) -> Key {
        Key {
            day: days::later(at.date(), -self.shift).unwrap_or(at.date()),
            time: self.needs_time().then(|| at.time()),
        }
    }

    /// The day something with this key falls on now.
    fn day(&self, key: Key) -> Date {
        days::later(key.day, self.shift).unwrap_or(key.day)
    }

    /// When something with this key would fall, going by the start of the series.
    pub fn at_key(&self, key: Key) -> DateTime {
        self.day(key)
            .to_datetime(key.time.unwrap_or(self.timing.start().time()))
    }

    /// Every time it falls, from one time to another, both included. Without
    /// looking at what comes after this part.
    fn falls(&self, from: DateTime, to: DateTime, most: usize) -> Vec<DateTime> {
        let mut out: Vec<DateTime> = match &self.rule {
            Some(rule) => self
                .walk(rule, Some(from))
                .take_while(|at| *at <= to)
                .take(most)
                .collect(),
            None => vec![self.timing.start()],
        };
        out.extend(&self.also);
        out.retain(|at| *at >= from && *at <= to);
        out.sort_unstable();
        out.dedup();
        out.truncate(most);
        out
    }

    /// Moves it the way one of its occurrences was moved.
    pub fn follow(&mut self, before: &Timing, after: &Timing) -> Result<()> {
        let (old, old_zone) = (self.timing.start(), self.zone());
        self.timing = self.timing.follow(before, after).checked()?;
        let (new, zone) = (self.timing.start(), self.zone());
        let moved = days::number(new.date()) - days::number(old.date());
        let seconds = days::seconds(new) - days::seconds(old);
        self.shift += moved;
        if let Some(rule) = &self.rule {
            let mut rule = rule.shifted(moved, old.date())?.at_time(old, new)?;
            // The end moves just as far, or the last one would fall out.
            if let Ends::Until(until) = rule.ends {
                let last = until.on_clock(old_zone.rules(&Zone::utc()));
                rule.ends = Ends::Until(match until {
                    Until::Day(day) => Until::Day(days::later(day, moved).unwrap_or(days::LAST)),
                    _ => ending(clamped(days::seconds(last) + seconds), &self.timing, &zone),
                });
            }
            self.rule = Some(rule);
        }
        for at in &mut self.also {
            *at = clamped(days::seconds(*at) + seconds);
        }
        Ok(())
    }

    /// Moves the start to the first time the rule would pick, or everybody
    /// would see one that does not fit the rule they just chose.
    pub fn snap(&mut self) {
        if let Some(rule) = &self.rule {
            self.timing = self
                .timing
                .at(crate::walk::first(rule, self.timing.start()));
        }
    }

    /// How many fall before one of them, as a count in a rule sees it.
    fn count_before(&self, at: DateTime) -> u32 {
        let before = self
            .rule
            .as_ref()
            .map(|rule| self.walk(rule, None).take_while(|a| *a < at).count());
        u32::try_from(before.unwrap_or(0)).unwrap_or(u32::MAX)
    }

    /// Ends the rule just before one of its occurrences.
    fn cut(&mut self, at: DateTime) {
        self.also.retain(|a| *a < at);
        let zone = self.zone();
        let needs_time = self.needs_time();
        let before = self.count_before(at);
        let Some(rule) = &mut self.rule else { return };
        if let Ends::After(count) = rule.ends
            && count <= before
        {
            return;
        }
        // The end of the day before leaves room for a change of the rules of
        // the place.
        let last = if needs_time {
            days::seconds(at) - 1
        } else {
            days::seconds(at).div_euclid(DAY) * DAY - 1
        };
        let last = clamped(last);
        if let Ends::Until(until) = rule.ends
            && until.on_clock(zone.rules(&Zone::utc())) <= last
        {
            return;
        }
        rule.ends = Ends::Until(ending(last, &self.timing, &zone));
    }
}

/// The last second that counts, the way RFC 5545 wants it written.
fn ending(last: DateTime, timing: &Timing, zone: &Zone) -> Until {
    if timing.is_days() {
        Until::Day(last.date())
    } else if zone.is_floating() {
        Until::Clock(last)
    } else {
        Until::Moment(Timestamp::from_millisecond(zone.moment(last)).unwrap_or(Timestamp::MAX))
    }
}

impl Own {
    pub fn read(record: &Record, zones: &Zones) -> Result<Self> {
        let has = record.fields.contains_key("start");
        let mut fields = record.fields.clone();
        fields.retain(|field, _| PLAIN.contains(&field.as_str()) || KEPT.contains(&field.as_str()));
        Ok(Self {
            gone: record.yes("gone"),
            fields,
            blank: record
                .texts("blank")
                .into_iter()
                .map(str::to_owned)
                .collect(),
            timing: has.then(|| Timing::read(record, zones)).transpose()?,
        })
    }

    pub fn record(&self, line: &str, key: Key) -> Record {
        let mut out = Record {
            kind: "change".into(),
            id: change_id(line, key),
            fields: self.fields.clone(),
        };
        if let Some(timing) = &self.timing {
            timing.write(&mut out.fields);
            let (first, last) = timing.span(&Zone::utc());
            out.fields.insert("first".into(), first.into());
            out.fields.insert("last".into(), last.into());
            if last - first > LONG {
                out.fields.insert("wide".into(), true.into());
            }
        }
        out.fields.insert("series".into(), line.into());
        out.fields.insert("key".into(), key.to_string().into());
        if self.gone {
            out.fields.insert("gone".into(), true.into());
        }
        if !self.blank.is_empty() {
            out.fields.insert("blank".into(), self.blank.clone().into());
        }
        out
    }

    /// Whether it says nothing that the series does not say.
    pub fn is_nothing(&self) -> bool {
        let says = self
            .fields
            .keys()
            .any(|f| f != "touched" && f != "sequence");
        !self.gone && !says && self.blank.is_empty() && self.timing.is_none()
    }

    /// Gives it a value of its own, or none if the series has the same.
    pub fn set(&mut self, field: &str, value: &Value, series: Option<&Value>) {
        self.fields.remove(field);
        self.blank.retain(|f| f != field);
        let empty = is_empty(value);
        if empty && series.is_some_and(|v| !is_empty(v)) {
            self.blank.push(field.to_owned());
            self.blank.sort_unstable();
        } else if !empty && series != Some(value) {
            self.fields.insert(field.to_owned(), value.clone());
        }
    }
}

/// What else a change keeps.
const KEPT: [&str; 3] = ["extra", "sequence", "touched"];

pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    }
}

pub fn change_id(line: &str, key: Key) -> String {
    format!("{line}_{key}")
}

impl Series {
    /// From its records. Without any part there is nothing to show.
    pub fn read(line: &str, events: &[Record], changes: &[Record], zones: &Zones) -> Result<Self> {
        let mut parts = events
            .iter()
            .map(|r| Part::read(r, zones))
            .collect::<Result<Vec<_>>>()?;
        parts.sort_by_key(|p| p.since);
        let own = |record: &Record| Ok((record.text("key").parse()?, Own::read(record, zones)?));
        Ok(Self {
            line: line.to_owned(),
            parts,
            own: changes.iter().map(own).collect::<Result<_>>()?,
        })
    }

    /// A new one.
    pub fn new(part: Part) -> Self {
        Self {
            line: part.id.clone(),
            parts: vec![part],
            own: BTreeMap::new(),
        }
    }

    pub fn records(&self) -> Vec<Record> {
        let parts = self.parts.iter().map(|p| p.record(&self.line));
        let own = self
            .own
            .iter()
            .map(|(key, own)| own.record(&self.line, *key));
        parts.chain(own).collect()
    }

    /// Whether there can be more than one of it.
    pub fn repeats(&self) -> bool {
        self.parts.len() > 1 || self.parts.iter().any(|p| p.repeats() || p.since.is_some())
    }

    /// The first key of the part after this one.
    pub fn end_of(&self, part: usize) -> Option<Key> {
        self.parts.get(part + 1).and_then(|p| p.since)
    }

    /// The part that has a key.
    pub fn part_of(&self, key: Key) -> Option<usize> {
        self.parts
            .iter()
            .rposition(|p| p.since.is_none_or(|since| since <= key))
    }

    /// When a part falls, without the ones that belong to the next part. A cut
    /// is what `UNTIL` says too, unless two people cut at the same time.
    fn falls(&self, part: usize, from: DateTime, to: DateTime, most: usize) -> Vec<DateTime> {
        let mut out = self.parts[part].falls(from, to, most);
        if let Some(end) = self.end_of(part) {
            out.retain(|at| self.parts[part].key(*at) < end);
        }
        out
    }

    /// The key that the change of an occurrence was saved under. Mostly its own.
    /// But a series that got a second time on the same day, or that moved from
    /// the second Tuesday to the second Wednesday, has keys that fit less well.
    fn change_of(&self, part: usize, at: DateTime) -> Option<Key> {
        if self.own.is_empty() {
            return None;
        }
        let (own, me) = (self.parts[part].key(at), &self.parts[part]);
        if self.own.contains_key(&own) {
            return Some(own);
        }
        let day = Key {
            day: own.day,
            time: None,
        };
        let mut that_day = self
            .own
            .range(day..)
            .map(|(k, _)| *k)
            .take_while(|k| k.day == own.day);
        if let Some(near) = that_day.find(|k| k.time.is_none() != own.time.is_none()) {
            let first =
                own.time.is_none() || self.falls(part, at.date().at(0, 0, 0, 0), at, 2).len() == 1;
            return first.then_some(near);
        }
        if !me.rule.as_ref().is_some_and(Rule::once_a_month) {
            return None;
        }
        let same_month = |k: &&Key| {
            let day = me.day(**k);
            (day.year(), day.month()) == (at.year(), at.month())
        };
        let near = self
            .own
            .keys()
            .filter(same_month)
            .find(|k| self.exact(part, **k).is_none());
        near.copied()
    }

    /// When something with exactly this key falls.
    fn exact(&self, part: usize, key: Key) -> Option<DateTime> {
        let day = self.parts[part].day(key);
        let all = self.falls(part, day.at(0, 0, 0, 0), day.at(23, 59, 59, 0), 90_000);
        match key.time.filter(|_| self.parts[part].needs_time()) {
            Some(time) => all.into_iter().find(|at| at.time() == time),
            None => all.into_iter().next(),
        }
    }

    /// Whether a part really has something with this key.
    pub fn is_at(&self, part: usize, key: Key) -> bool {
        self.exact(part, key)
            .is_some_and(|at| self.parts[part].key(at) == key)
    }

    /// Everything a part has between two times, before anybody changed it.
    pub fn planned(&self, part: usize, from: DateTime, to: DateTime) -> Vec<(Key, DateTime)> {
        let all = self.falls(part, from, to, 10_000);
        all.into_iter()
            .map(|at| (self.parts[part].key(at), at))
            .collect()
    }

    /// How many a part has, up to a limit.
    pub fn count(&self, part: usize, most: u32) -> u32 {
        let me = &self.parts[part];
        let end = self.end_of(part);
        let Some(rule) = &me.rule else { return 1 };
        let mine = me
            .walk(rule, None)
            .take_while(|at| end.is_none_or(|end| me.key(*at) < end));
        u32::try_from(mine.take(most as usize).count()).unwrap_or(most)
    }

    fn occurrence(&self, part: usize, at: DateTime) -> Occurrence {
        let changed = self.change_of(part, at);
        let planned = self.parts[part].timing.at(at);
        let own = changed.and_then(|key| self.own[&key].timing.clone());
        Occurrence {
            part,
            key: self.repeats().then(|| self.parts[part].key(at)),
            timing: own.unwrap_or_else(|| planned.clone()),
            planned,
            changed,
        }
    }

    pub fn is_gone(&self, one: &Occurrence) -> bool {
        one.changed.is_some_and(|key| self.own[&key].gone)
    }

    /// One occurrence by its key, also if it was taken out. An older key finds
    /// what it became.
    pub fn find(&self, key: Key) -> Option<Occurrence> {
        let part = self.part_of(key)?;
        if let Some(at) = self.exact(part, key) {
            return Some(self.occurrence(part, at));
        }
        let me = &self.parts[part];
        if me.rule.as_ref().is_some_and(Rule::once_a_month) {
            let day = me.day(key);
            let month = (day.first_of_month(), day.last_of_month());
            let all = self.falls(part, month.0.at(0, 0, 0, 0), month.1.at(23, 59, 59, 0), 1);
            if let Some(at) = all.first() {
                return Some(self.occurrence(part, *at));
            }
        }
        // Moved by hand, and the series no longer has it.
        let timing = self.own.get(&key).filter(|own| !own.gone)?.timing.clone()?;
        Some(Occurrence {
            part,
            key: Some(key),
            planned: timing.clone(),
            timing,
            changed: Some(key),
        })
    }

    /// The first one, for something that does not repeat, or that is meant as a
    /// whole.
    pub fn first(&self) -> Option<Occurrence> {
        let first = self.parts.first()?;
        Some(self.occurrence(0, first.timing.start()))
    }

    /// Everything that falls in a window, in no order. Each occurrence once.
    pub fn within(&self, window: &Window, most: usize) -> Vec<Occurrence> {
        let mut out = Vec::new();
        for (i, part) in self.parts.iter().enumerate() {
            let (zone, long) = (part.zone(), part.timing.length());
            let clock = |moment: i64| {
                let zone = if zone.is_floating() {
                    &window.viewer
                } else {
                    &zone
                };
                days::seconds(zone.clock(moment))
            };
            // A day on both sides, for hours that clocks skip or repeat.
            let from = clamped(clock(window.from.saturating_sub(long)).saturating_sub(DAY));
            let to = clamped(clock(window.to).saturating_add(DAY));
            for at in self.falls(i, from, to, most) {
                let one = self.occurrence(i, at);
                if !self.is_gone(&one) && window.has(one.timing.span(&window.viewer)) {
                    out.push(one);
                }
            }
        }
        // Moved here from somewhere else.
        for (key, own) in self.own.iter().filter(|(_, own)| !own.gone) {
            let Some(timing) = &own.timing else { continue };
            let here = window.has(timing.span(&window.viewer));
            if here
                && !out.iter().any(|one| one.changed == Some(*key))
                && let Some(one) = self.find(*key)
            {
                out.push(one);
            }
        }
        out
    }

    /// What an occurrence says, with what is its own in place of what the series
    /// says.
    pub fn fields(&self, one: &Occurrence) -> Fields {
        let mut out = self.parts[one.part].fields.clone();
        if let Some(own) = one.changed.map(|key| &self.own[&key]) {
            for field in &own.blank {
                out.remove(field);
            }
            out.extend(own.fields.clone());
        }
        out
    }

    /// Ends a part where the next one starts, in its own rule too. So another
    /// program that only knows rules sees the same.
    pub fn cut(&mut self, part: usize) {
        if let Some(end) = self.end_of(part) {
            let me = &self.parts[part];
            let at = me.day(end).to_datetime(end.time.unwrap_or(Time::MIN));
            self.parts[part].cut(at);
        }
    }

    /// Splits a series before an occurrence, and gives the place of the part that
    /// starts with it.
    pub fn split(&mut self, one: &Occurrence) -> usize {
        let (at, i) = (one.planned.start(), one.part);
        let me = &self.parts[i];
        if at <= me.timing.start() {
            return i;
        }
        let key = me.key(at);
        let mut next = me.clone();
        next.id = format!("{}_from_{key}", self.line);
        next.since = Some(key);
        next.timing = me.timing.at(at);
        next.also.retain(|a| *a > at);
        // It is another event to every other program.
        next.fields.remove("uid");
        if let Some(rule) = &mut next.rule
            && let Ends::After(count) = rule.ends
        {
            rule.ends = Ends::After(count.saturating_sub(me.count_before(at)).max(1));
        }
        self.parts.insert(i + 1, next);
        self.cut(i);
        i + 1
    }
}

/// The fields that together say when an event falls. If one changes, all of them
/// are saved. Otherwise merging two edits made apart could give one person's
/// start to the other's rule.
fn together(kind: &str) -> &'static [&'static str] {
    match kind {
        "event" => &[
            "start", "end", "from", "to", "zone", "to_zone", "first", "last", "repeats", "also",
            "shift", "wide",
        ],
        "change" => &[
            "wide", "start", "end", "from", "to", "zone", "to_zone", "first", "last",
        ],
        _ => &[],
    }
}

/// What has to be saved to get from some records to others, field by field.
pub fn difference(before: &[Record], after: &[Record]) -> Vec<Change> {
    let by_id = |all: &[Record]| -> BTreeMap<_, _> {
        all.iter()
            .map(|r| ((r.kind.clone(), r.id.clone()), r.clone()))
            .collect()
    };
    let (before, after) = (by_id(before), by_id(after));
    let mut out = Vec::new();
    for (id, new) in &after {
        let Some(old) = before.get(id) else {
            out.push(Change::Put(new.clone()));
            continue;
        };
        let mut patch = Record::new(&new.kind, &new.id);
        for (field, value) in &new.fields {
            if old.fields.get(field) != Some(value) {
                patch.fields.insert(field.clone(), value.clone());
            }
        }
        for field in old.fields.keys().filter(|f| !new.fields.contains_key(*f)) {
            patch.fields.insert(field.clone(), Value::Null);
        }
        let together = together(&new.kind);
        if together.iter().any(|f| patch.fields.contains_key(*f)) {
            for field in together {
                let value = new.fields.get(*field).cloned().unwrap_or_default();
                patch.fields.insert((*field).to_owned(), value);
            }
        }
        if !patch.fields.is_empty() {
            out.push(Change::Patch(patch));
        }
    }
    let gone = before.into_keys().filter(|id| !after.contains_key(id));
    out.extend(gone.map(|(kind, id)| Change::Remove { kind, id }));
    out
}
