//! Reading a calendar: whole series by ID, and everything in a stretch of time.

use crate::days::DAY;
use crate::manifest::HIDDEN;
use crate::series::{LONG, Occurrence, Series, Window, change_id};
use crate::zones::{Zone, Zones};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

/// How many IDs to ask for in one question.
const AT_ONCE: usize = 400;
/// How many records to read at once. Every page has to pass over the ones before
/// it, so many small ones get slow in a view of a whole year.
const PAGE: usize = 5000;

/// A calendar as one caller sees it.
pub struct Book<'a> {
    pub cx: &'a Cx,
    pub zones: &'a Zones,
}

/// What somebody alone knows about their private events, by record ID.
pub type Details = BTreeMap<String, Fields>;

impl<'a> Book<'a> {
    pub fn new(cx: &'a Cx, zones: &'a Zones) -> Self {
        Self { cx, zones }
    }

    /// The zone somebody asked for, or their own, or that of the calendar.
    pub async fn zone(&self, asked: Option<&str>) -> Result<Zone> {
        if let Some(name) = asked.filter(|name| !name.is_empty()) {
            return self
                .zones
                .find(name)
                .ok_or_else(|| crate::timing::unknown_zone(name));
        }
        if self.cx.caller.user.is_some()
            && let Some(own) = self.zones.find(&self.cx.caller.zone)
        {
            return Ok(own);
        }
        let settings = self.cx.settings().await?;
        let set = settings.get("zone").and_then(Value::as_str);
        Ok(set
            .and_then(|name| self.zones.find(name))
            .unwrap_or_else(Zone::utc))
    }

    /// The series an event belongs to, given any of its parts.
    pub async fn series_of(&self, event: &Record) -> Result<Series> {
        let line = match event.text("series") {
            "" => event.id.as_str(),
            line => line,
        };
        self.series(line).await
    }

    /// A series by the ID of its first part.
    pub async fn series(&self, line: &str) -> Result<Series> {
        let mut events: Vec<_> = self.cx.find("event", line).await?.into_iter().collect();
        let later = Query::of("event", 0).only("series", Is::Equal, line);
        events.extend(self.cx.all(later).await?);
        let changes = self
            .cx
            .all(Query::of("change", 0).only("series", Is::Equal, line))
            .await?;
        Series::read(line, &events, &changes, self.zones)
    }

    /// Every record a query finds, in large pages.
    async fn all(&self, mut query: Query) -> Result<Vec<Record>> {
        query.limit = PAGE;
        let mut out = Vec::new();
        loop {
            let page = self.cx.records(&query).await?;
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == PAGE;
            out.extend(page);
            if !full {
                return Ok(out);
            }
        }
    }

    /// Records that may have something in a window. What is short and falls once
    /// is found by when it ends, and everything else by its mark. So the work
    /// grows with the window and not with the calendar.
    async fn near(&self, kind: &str, from: i64, to: i64) -> Result<BTreeMap<String, Record>> {
        let short = Query::of(kind, 0)
            .only("last", Is::AtLeast, from)
            .only("last", Is::Below, to.saturating_add(LONG))
            .only("first", Is::Below, to)
            .up("last");
        let mut found = self.all(short).await?;
        // Asked for by nothing else, or a store would rather go by the time and
        // read half the calendar.
        let wide = Query::of(kind, 0).only("wide", Is::Equal, true);
        let here = |r: &Record| {
            let last = r.number("last");
            r.number("first").is_some_and(|first| first < to)
                && last.is_none_or(|last| last >= from)
        };
        found.extend(self.all(wide).await?.into_iter().filter(here));
        Ok(found.into_iter().map(|r| (r.id.clone(), r)).collect())
    }

    /// Every series that has something in a window, with the changes that matter
    /// there. Not for editing, since other changes are missing.
    pub async fn within(&self, window: &Window) -> Result<Vec<Series>> {
        let day = DAY * 1000;
        let from = window.from.saturating_sub(day);
        let to = window.to.saturating_add(day);
        let found = self.near("event", from, to).await?;
        let is_part = |r: &Record| {
            let of = ["repeats", "series", "since", "also"];
            of.iter().any(|f| r.fields.contains_key(*f))
        };
        let shift = found.values().filter_map(|r| r.number("shift"));
        let shift = shift.map(i64::abs).max().unwrap_or(0);
        let (repeating, single): (Vec<_>, Vec<_>) = found.into_values().partition(is_part);

        // Moved into the window from outside, and changed in it.
        let moved = self.near("change", from, to).await?;
        let mut events: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        let mut changes: BTreeMap<String, BTreeMap<String, Record>> = BTreeMap::new();
        let mut lines: BTreeSet<String> = repeating.iter().map(line_of).collect();
        lines.extend(moved.values().map(|r| r.text("series").to_owned()));
        if !lines.is_empty() {
            let (low, high) = keys(window, shift);
            let here = Query::of("change", 0)
                .only("key", Is::AtLeast, low)
                .only("key", Is::Below, high)
                .up("key");
            let here = self.all(here).await?;
            for record in here.into_iter().chain(moved.into_values()) {
                let of = changes.entry(record.text("series").to_owned()).or_default();
                of.insert(record.id.clone(), record);
            }
            // Where a part ends depends on the one after it, wherever that is.
            let later = Query::of("event", 0)
                .only("series", Is::AtLeast, "")
                .up("series");
            for record in self.all(later).await? {
                if lines.contains(record.text("series")) {
                    events.entry(line_of(&record)).or_default().push(record);
                }
            }
            for record in repeating
                .into_iter()
                .filter(|r| r.text("series").is_empty())
            {
                events.entry(record.id.clone()).or_default().push(record);
            }
            let first = |line: &&String| {
                let parts = events.get(*line).map_or(&[][..], Vec::as_slice);
                !parts.iter().any(|r| r.id == **line)
            };
            let missing: Vec<&str> = lines.iter().filter(first).map(String::as_str).collect();
            let mut more = Vec::new();
            for some in missing.chunks(AT_ONCE) {
                more.extend(self.cx.find_all("event", some).await?);
            }
            for record in more {
                events.entry(record.id.clone()).or_default().push(record);
            }
        }
        // One that cannot be read must not hide all the others.
        let read = |line: &String, events: &[Record]| {
            let changes = changes.get(line).map(|all| all.values().cloned().collect());
            let changes: Vec<Record> = changes.unwrap_or_default();
            Series::read(line, events, &changes, self.zones).ok()
        };
        let whole = events
            .iter()
            .filter_map(|(line, events)| read(line, events));
        let alone = single.iter().filter(|r| !events.contains_key(&r.id));
        let alone = alone.filter_map(|r| read(&r.id, std::slice::from_ref(r)));
        Ok(whole.chain(alone).collect())
    }

    /// What the caller alone knows about their private events.
    pub async fn details(&self) -> Result<Details> {
        if self.cx.caller.user.is_none() {
            return Ok(Details::new());
        }
        let all = self.cx.all(Query::of("detail", 0)).await?;
        Ok(all.into_iter().map(|r| (r.id, r.fields)).collect())
    }
}

/// The first part of the series an event is in.
fn line_of(event: &Record) -> String {
    match event.text("series") {
        "" => event.id.clone(),
        line => line.to_owned(),
    }
}

/// The keys that can matter in a window.
fn keys(window: &Window, shift: i64) -> (String, String) {
    let day = |moment: i64, by: i64| {
        let day = moment.div_euclid(DAY * 1000).saturating_add(by);
        let limit = |day: i64| {
            day.clamp(
                crate::days::number(crate::days::FIRST),
                crate::days::number(crate::days::LAST),
            )
        };
        let day = crate::days::date(limit(day)).unwrap_or(crate::days::LAST);
        day.strftime("%Y%m%d").to_string()
    };
    // More than a month, for a series that found its place by month.
    let room = 40 + shift;
    (day(window.from, -room), day(window.to, room))
}

/// What an occurrence says to whoever knows these details.
pub fn fields_of(series: &Series, one: &Occurrence, details: &Details) -> Fields {
    let mut out = series.fields(one);
    if out.get("private") != Some(&Value::Bool(true)) {
        return out;
    }
    let part = &series.parts[one.part];
    let change = one
        .changed
        .or(one.key)
        .map(|key| change_id(&series.line, key));
    let ids = [Some(series.line.clone()), Some(part.id.clone()), change];
    for more in ids.iter().flatten().filter_map(|id| details.get(id)) {
        for field in HIDDEN {
            if let Some(value) = more.get(field) {
                out.insert(field.into(), value.clone());
            }
        }
    }
    out.retain(|_, value| !crate::series::is_empty(value));
    out
}
