//! Reading a calendar: whole series by ID, and everything in a stretch of time.

use crate::days::DAY;
use crate::manifest::HIDDEN;
use crate::series::{Occurrence, Series, Window, change_id};
use crate::zones::{Zone, Zones};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

/// How many IDs to ask for in one question.
const AT_ONCE: usize = 400;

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

    /// Every series that has something in a window, with the changes that matter
    /// there. Not for editing, since other changes are missing.
    pub async fn within(&self, window: &Window) -> Result<Vec<Series>> {
        let day = DAY * 1000;
        let (from, to) = (
            window.from.saturating_sub(day),
            window.to.saturating_add(day),
        );
        let near = |kind: &str| Query::of(kind, 0).only("first", Is::Below, to);
        let mut found = self
            .cx
            .all(near("event").only("last", Is::AtLeast, from))
            .await?;
        found.extend(
            self.cx
                .all(near("event").only("last", Is::Missing, Value::Null))
                .await?,
        );

        let (single, repeating): (Vec<_>, Vec<_>) = found.into_iter().partition(|r| {
            ["repeats", "series", "since", "also"]
                .iter()
                .all(|f| !r.fields.contains_key(*f))
        });
        let line_of = |r: &Record| match r.text("series") {
            "" => r.id.clone(),
            line => line.to_owned(),
        };
        let mut lines: BTreeSet<String> = repeating.iter().map(line_of).collect();
        // Moved into the window from outside.
        let moved = self
            .cx
            .all(near("change").only("last", Is::AtLeast, from))
            .await?;
        lines.extend(moved.iter().map(|r| r.text("series").to_owned()));
        let lines: Vec<String> = lines.into_iter().collect();

        let shift = repeating
            .iter()
            .filter_map(|r| r.number("shift"))
            .map(i64::abs)
            .max();
        let (low, high) = keys(window, shift.unwrap_or(0));
        let mut events: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        let mut changes: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        for some in lines.chunks(AT_ONCE) {
            let some = || Value::from(some.to_vec());
            let of = Test::any(vec![
                Test::only(ID, Is::OneOf, some()),
                Test::only("series", Is::OneOf, some()),
            ]);
            for record in self.cx.all(Query::of("event", 0).test(of)).await? {
                events.entry(line_of(&record)).or_default().push(record);
            }
            let here = Query::of("change", 0).only("series", Is::OneOf, some());
            let here =
                here.only("key", Is::AtLeast, low.clone())
                    .only("key", Is::Below, high.clone());
            for record in self.cx.all(here).await? {
                changes
                    .entry(record.text("series").to_owned())
                    .or_default()
                    .push(record);
            }
        }
        for record in moved {
            changes
                .entry(record.text("series").to_owned())
                .or_default()
                .push(record);
        }
        // One that cannot be read must not hide all the others.
        let none = Vec::new();
        let read = |line: &String, events: &[Record]| {
            let changes = changes.get(line).unwrap_or(&none);
            Series::read(line, events, changes, self.zones).ok()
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
