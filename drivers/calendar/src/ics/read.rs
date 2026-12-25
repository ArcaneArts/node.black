//! From a file to [`Sheet`]s.

use super::{Guest, OURS, Sheet, keep, zone};
use crate::days;
use crate::manifest::COLORS;
use crate::series::{Key, Own, PLAIN, Part, Series};
use crate::timing::Timing;
use crate::zones::{Zone, Zones};
use jiff::civil::DateTime;
use jiff::{Span, Unit};
use nbk_driver::{Error, Fields, Result, Value};
use nbk_formats::component::{Component, Components, Property};
use nbk_formats::ics::{End, When};
use std::collections::BTreeMap;

/// What was in a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    /// What it wants to be: an invitation (`REQUEST`), an answer (`REPLY`), or
    /// nothing in particular.
    pub method: Option<String>,
    pub sheets: Vec<Sheet>,
    /// What could not be taken in, in words. Never quiet about it.
    pub left_out: Vec<String>,
}

/// More times than this is not a calendar but an attack.
const MOST_CHANGES: usize = 20_000;

/// What every part of a file needs.
struct File<'a> {
    zones: &'a Zones,
    described: BTreeMap<String, &'a Component>,
}

/// Everything in a file that has been taken apart already.
pub fn read(file: &Components, zones: &Zones) -> Result<Found> {
    if file.cut {
        return Err(Error::bad_input(
            "file",
            "stops halfway, so something would be missing",
        ));
    }
    let named = |c: &'_ Component| c.text("TZID");
    let described = file
        .find("VTIMEZONE")
        .filter_map(|c| Some((named(c)?, c)))
        .collect();
    let all = File { zones, described };
    let method = file.components.iter().find_map(|c| c.text("METHOD"));
    let mut out = Found {
        method: method.map(|m| m.trim().to_ascii_uppercase()),
        ..Found::default()
    };
    // The same event can come in several pieces, in any order.
    let mut order: Vec<String> = Vec::new();
    let mut events: BTreeMap<String, Vec<&Component>> = BTreeMap::new();
    for (i, event) in file.find("VEVENT").enumerate() {
        // Without a name of its own, every import would add it again. So it gets
        // one from what it says.
        let uid = event.text("UID").unwrap_or_else(|| made_up(event, i));
        let pieces = events.entry(uid.clone()).or_default();
        if pieces.is_empty() {
            order.push(uid);
        }
        pieces.push(event);
    }
    for uid in order {
        let pieces = &events[&uid];
        match all.sheet(&uid, pieces) {
            Ok(sheet) => out.sheets.push(sheet),
            Err(e) => {
                let title = pieces.iter().find_map(|p| p.text("SUMMARY"));
                let title = title.unwrap_or_else(|| "an event without a title".into());
                out.left_out.push(format!("{title}: {e}"));
            }
        }
    }
    let others = ["VTODO", "VJOURNAL"]
        .map(|name| file.find(name).count())
        .iter()
        .sum::<usize>();
    if others > 0 {
        out.left_out.push(format!(
            "{others} tasks or notes, which a calendar here does not hold"
        ));
    }
    Ok(out)
}

fn made_up(event: &Component, place: usize) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let start = event.get("DTSTART").map_or("", |p| p.value.as_str());
    let title = event.get("SUMMARY").map_or("", |p| p.value.as_str());
    for byte in start.bytes().chain(title.bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let place = if start.is_empty() { place } else { 0 };
    format!("{hash:016x}-{place}@no-uid")
}

impl File<'_> {
    fn zone(&self, name: &str, year: i16) -> Result<Zone> {
        let described = self.described.get(name).copied();
        let found = zone::find(name, described, year, self.zones);
        found.ok_or_else(|| {
            Error::bad_input(
                "file",
                format!("is in the time zone {name:?}, which nobody knows"),
            )
        })
    }

    /// What a clock says, and where that clock is.
    fn clock(&self, when: &When) -> Result<(DateTime, Zone)> {
        Ok(match when {
            When::Day(day) => (day.at(0, 0, 0, 0), Zone::floating()),
            When::Floating(at) => (*at, Zone::floating()),
            When::Utc(at) => (Zone::utc().clock(at.as_millisecond()), Zone::utc()),
            When::Zoned { at, zone } => (*at, self.zone(zone, at.year())?),
        })
    }

    /// The same moment on the clock of an event.
    fn on(&self, when: &When, timing: &Timing) -> Result<DateTime> {
        let (at, zone) = self.clock(when)?;
        let own = timing.zone();
        if matches!(when, When::Day(_)) || zone.is_floating() || own.is_floating() || zone == own {
            return Ok(at);
        }
        Ok(own.clock(zone.moment(at)))
    }

    fn timing(&self, event: &Component) -> Result<Timing> {
        let start = event
            .get("DTSTART")
            .ok_or_else(|| Error::bad_input("file", "does not say when it starts"))?;
        let start = start.when()?;
        let end = event.get("DTEND").map(Property::when).transpose()?;
        let long = event.get("DURATION").map(Property::length).transpose()?;
        if let When::Day(first) = start {
            // The day after the last one. Some programs write the same day.
            let after = match (end, long) {
                (Some(end), _) => self.clock(&end)?.0.date(),
                (None, Some(long)) => first.checked_add(long).unwrap_or(first),
                (None, None) => first,
            };
            let last = days::later(after, -1).unwrap_or(first).max(first);
            return Timing::Days { first, last }.checked();
        }
        let (from, zone) = self.clock(&start)?;
        let (to, to_zone) = match (end, long) {
            (Some(end), _) => self.clock(&end)?,
            (None, Some(long)) => (after(from, &long, &zone), zone.clone()),
            (None, None) => (from, zone.clone()),
        };
        let timing = Timing::Clock {
            from,
            to,
            to_zone: (to_zone != zone).then_some(to_zone),
            zone: zone.clone(),
        };
        // An end before the start is a mistake that some programs make.
        let nothing = Timing::Clock {
            from,
            to: from,
            zone,
            to_zone: None,
        };
        if timing.length() < 0 {
            nothing.checked()
        } else {
            timing.checked()
        }
    }

    fn sheet(&self, uid: &str, pieces: &[&Component]) -> Result<Sheet> {
        if pieces.len() > MOST_CHANGES {
            return Err(Error::bad_input(
                "file",
                "changes far too many times of one event",
            ));
        }
        let whole = |c: &&&Component| c.get("RECURRENCE-ID").is_none();
        // The newest, if a file has several.
        let version = |c: &&&Component| {
            c.get("SEQUENCE")
                .and_then(|p| p.value.trim().parse::<i64>().ok())
        };
        // Without the series itself this is one time somebody was asked for.
        let main = pieces
            .iter()
            .filter(whole)
            .max_by_key(version)
            .or(pieces.first());
        let main = main.ok_or_else(|| Error::bad_input("file", "has no event in it"))?;
        let timing = self.timing(main)?;
        let rule = main.get("RRULE").map(|p| p.value.parse()).transpose()?;
        if main.all("RRULE").count() > 1 || main.get("EXRULE").is_some() {
            return Err(Error::bad_input("file", "repeats in two ways at once"));
        }
        let mut also = Vec::new();
        for more in main.all("RDATE") {
            if more
                .param("VALUE")
                .is_some_and(|v| v.eq_ignore_ascii_case("PERIOD"))
            {
                for period in more.periods()? {
                    also.push((self.on(&period.start, &timing)?, Some(period)));
                }
            } else {
                for when in more.whens()? {
                    also.push((self.on(&when, &timing)?, None));
                }
            }
        }
        also.retain(|(at, _)| *at != timing.start());
        also.sort_by_key(|(at, _)| *at);
        also.dedup_by_key(|(at, _)| *at);
        let mut fields = fields(main);
        fields.insert("uid".into(), uid.into());
        // Asked for one time of a series, without the series itself.
        if let Some(which) = main.get("RECURRENCE-ID") {
            fields.insert("only".into(), said(&which.when()?).into());
        }
        let part = Part {
            id: String::new(),
            fields,
            rule,
            also: also.iter().map(|(at, _)| *at).collect(),
            timing,
            shift: 0,
            since: None,
        };
        let mut out = Sheet {
            uid: uid.to_owned(),
            private: is_private(main),
            organizer: main.get("ORGANIZER").map(guest),
            guests: main.all("ATTENDEE").map(guest).collect(),
            answers: Vec::new(),
            reminders: reminders(main),
            series: Series::new(part),
        };
        out.series.line = String::new();
        for (at, period) in &also {
            let Some(period) = period else { continue };
            let (from, zone) = (at, out.series.parts[0].timing.zone());
            let to = match &period.end {
                End::At(when) => self.on(when, &out.series.parts[0].timing)?,
                End::After(long) => after(*from, long, &zone),
            };
            let timing = Timing::Clock {
                from: *from,
                to,
                zone,
                to_zone: None,
            }
            .checked()?;
            if timing != out.series.parts[0].timing.at(*from) {
                let own = Own {
                    timing: Some(timing),
                    ..Own::default()
                };
                out.series.own.insert(out.series.parts[0].key(*from), own);
            }
        }
        for skipped in main.all("EXDATE") {
            for when in skipped.whens()? {
                let key = self.key(&when, &out.series.parts[0])?;
                out.series.own.insert(
                    key,
                    Own {
                        gone: true,
                        ..Own::default()
                    },
                );
            }
        }
        for piece in pieces.iter().filter(|p| !std::ptr::eq(**p, *main)) {
            let Some(which) = piece.get("RECURRENCE-ID") else {
                continue;
            };
            let key = self.key(&which.when()?, &out.series.parts[0])?;
            let own = self.own(piece, key, &out)?;
            for guest in piece.all("ATTENDEE").map(guest) {
                let before = out.guests.iter().find(|g| g.is(&guest));
                if before.is_none_or(|g| g.answer != guest.answer) {
                    out.answers.push((key, guest));
                }
            }
            if !own.is_nothing() {
                out.series.own.insert(key, own);
            }
        }
        if out.series.own.len() > MOST_CHANGES {
            return Err(Error::bad_input(
                "file",
                "changes far too many times of one event",
            ));
        }
        Ok(out)
    }

    fn key(&self, when: &When, part: &Part) -> Result<Key> {
        let at = self.on(when, &part.timing)?;
        Ok(match when {
            // Only a day, for something that has a time. Whatever is on that day.
            When::Day(day) => Key::day(*day),
            _ => part.key(at),
        })
    }

    /// What one time has of its own, compared with the rest.
    fn own(&self, piece: &Component, key: Key, sheet: &Sheet) -> Result<Own> {
        let part = &sheet.series.parts[0];
        let (all, mine) = (&part.fields, fields(piece));
        let mut own = Own::default();
        for field in PLAIN.iter().chain(&["extra"]) {
            own.set(
                field,
                mine.get(*field).unwrap_or(&Value::Null),
                all.get(*field),
            );
        }
        for field in ["sequence", "touched"] {
            if let Some(value) = mine.get(field) {
                own.fields.insert(field.into(), value.clone());
            }
        }
        let timing = self.timing(piece)?;
        let planned = sheet.series.find(key).map(|one| one.planned);
        if planned.as_ref() != Some(&timing) {
            own.timing = Some(timing);
        }
        Ok(own)
    }
}

/// A time as text that [`crate::timing::said`] understands.
fn said(when: &When) -> String {
    match when {
        When::Day(day) => day.to_string(),
        When::Floating(at) => at.to_string(),
        When::Utc(at) => at.to_string(),
        When::Zoned { at, zone } => format!("{at}[{zone}]"),
    }
}

/// Days follow the calendar, and hours are hours.
fn after(from: DateTime, long: &Span, zone: &Zone) -> DateTime {
    let days = Span::new().weeks(long.get_weeks()).days(long.get_days());
    let on = from.checked_add(days).unwrap_or(from);
    let rest = Span::new()
        .hours(long.get_hours())
        .minutes(long.get_minutes())
        .seconds(long.get_seconds());
    let rest = rest.total(Unit::Second).unwrap_or(0.0) as i64;
    zone.clock(zone.moment(on).saturating_add(rest * 1000))
}

fn is_private(event: &Component) -> bool {
    let class = event.text("CLASS").unwrap_or_default().to_ascii_uppercase();
    class == "PRIVATE" || class == "CONFIDENTIAL"
}

/// Text without what nobody can see and no file can hold.
fn clean(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn fields(event: &Component) -> Fields {
    let mut out = Fields::new();
    let mut set = |field: &str, value: Value| {
        if !crate::series::is_empty(&value) {
            out.insert(field.into(), value);
        }
    };
    let text = |name: &str| clean(event.text(name).unwrap_or_default().trim());
    let one_line = |name: &str| text(name).split_whitespace().collect::<Vec<_>>().join(" ");
    let title = one_line("SUMMARY");
    set(
        "title",
        if title.is_empty() {
            "Untitled".into()
        } else {
            title.into()
        },
    );
    set("place", text("LOCATION").into());
    set("notes", text("DESCRIPTION").into());
    set(
        "url",
        event.get("URL").map(|p| clean(p.value.trim())).into(),
    );
    let tags = event
        .all("CATEGORIES")
        .flat_map(Property::list)
        .map(|t| clean(&t));
    set("tags", tags.collect::<Vec<_>>().into());
    let links = event.all("X-NBK-LINK").map(|p| p.value.trim().to_owned());
    set("links", links.collect::<Vec<_>>().into());
    let color = event.text("COLOR").unwrap_or_default().to_ascii_lowercase();
    let known = COLORS.contains(&color.as_str());
    set("color", if known { color.into() } else { Value::Null });
    let transparent = event
        .text("TRANSP")
        .is_some_and(|t| t.eq_ignore_ascii_case("TRANSPARENT"));
    set("busy", (!transparent).into());
    let status = event.text("STATUS").map(|s| s.to_ascii_uppercase());
    let status = match status.as_deref() {
        Some("CONFIRMED") => Some("sure"),
        Some("TENTATIVE") => Some("maybe"),
        Some("CANCELLED") => Some("cancelled"),
        _ => None,
    };
    set("status", status.into());
    let number = |name: &str| {
        event
            .get(name)
            .and_then(|p| p.value.trim().parse::<i64>().ok())
    };
    set("sequence", number("SEQUENCE").into());
    let changed = event.get("LAST-MODIFIED").or_else(|| event.get("DTSTAMP"));
    if let Some(Ok(When::Utc(at))) = changed.map(Property::when) {
        set("touched", at.as_millisecond().into());
    }
    let ours = |p: &&Property| OURS.contains(&p.name.as_str()) && (p.name != "COLOR" || known);
    let rest = event
        .properties
        .iter()
        .filter(|p| !ours(p))
        .cloned()
        .collect();
    let others = event
        .components
        .iter()
        .filter(|c| minutes(c).is_none())
        .cloned()
        .collect();
    set("extra", keep(rest, others).into());
    out
}

fn guest(property: &Property) -> Guest {
    let value = property.value.trim();
    let lower = value.to_ascii_lowercase();
    let after = |start: &str| {
        lower
            .starts_with(start)
            .then(|| value[start.len()..].trim().to_owned())
    };
    let param = |name: &str| property.param(name).map(clean).filter(|v| !v.is_empty());
    let email = after("mailto:").or_else(|| param("EMAIL"));
    let user = param("X-NBK-USER").or_else(|| after("urn:nbk:user:"));
    let said = param("PARTSTAT").map(|p| p.to_ascii_uppercase());
    let answer = match said.as_deref() {
        Some("ACCEPTED") => Some("yes"),
        Some("TENTATIVE") => Some("maybe"),
        Some("DECLINED") => Some("no"),
        _ => None,
    };
    let ours = ["CN", "X-NBK-USER", "PARTSTAT", "RSVP", "X-RESPONSE-COMMENT"];
    let role = param("ROLE").map(|r| r.to_ascii_uppercase());
    // The chair is a role of its own, and stays with what we only keep.
    let plain = matches!(
        role.as_deref(),
        None | Some("REQ-PARTICIPANT" | "OPT-PARTICIPANT")
    );
    let extra = property.params.iter();
    let extra = extra.filter(|p| !(ours.contains(&p.name.as_str()) || p.name == "ROLE" && plain));
    Guest {
        user,
        email: email.or_else(|| value.contains('@').then(|| value.to_owned())),
        name: param("CN"),
        answer: answer.map(str::to_owned),
        note: param("X-RESPONSE-COMMENT"),
        optional: role.as_deref() == Some("OPT-PARTICIPANT"),
        extra: extra.cloned().collect(),
    }
}

/// How many minutes before the start an alarm goes, if it is a plain one.
fn minutes(alarm: &Component) -> Option<i64> {
    let plain = ["DISPLAY", "AUDIO"].contains(&alarm.text("ACTION")?.to_ascii_uppercase().as_str());
    let trigger = alarm.get("TRIGGER")?;
    let to_end = trigger
        .param("RELATED")
        .is_some_and(|r| r.eq_ignore_ascii_case("END"));
    let seconds = trigger
        .length()
        .ok()?
        .total((Unit::Second, jiff::SpanRelativeTo::days_are_24_hours()));
    let seconds = seconds.ok()? as i64;
    let fits = plain && alarm.name == "VALARM" && !to_end && seconds % 60 == 0;
    fits.then_some(-seconds / 60)
}

fn reminders(event: &Component) -> Vec<i64> {
    let mut all: Vec<i64> = event.inside("VALARM").filter_map(minutes).collect();
    all.sort_unstable();
    all.dedup();
    all
}
