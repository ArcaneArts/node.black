//! From a [`Sheet`] to a file.

use super::{Guest, Sheet, kept, zone};
use crate::days;
use crate::rule::Ends;
use crate::series::{Occurrence, Part};
use crate::timing::Timing;
use crate::zones::Zone;
use jiff::Timestamp;
use jiff::civil::DateTime;
use nbk_driver::{Fields, Time, Value};
use nbk_formats::component::{Component, Property};
use nbk_formats::ics::{self, When};
use std::collections::BTreeMap;

/// One event as a file.
pub fn write(sheet: &Sheet, method: Option<&str>) -> String {
    write_all(std::slice::from_ref(sheet), method, None)
}

/// Several events, or a whole calendar.
pub fn write_all(sheets: &[Sheet], method: Option<&str>, name: Option<&str>) -> String {
    let mut out = Component::new("VCALENDAR");
    out.properties = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", "-//node.black//Calendar//EN"),
        Property::new("CALSCALE", "GREGORIAN"),
    ];
    out.properties
        .extend(method.map(|m| Property::new("METHOD", m)));
    out.properties
        .extend(name.map(|n| Property::of_text("X-WR-CALNAME", n)));
    let mut used: BTreeMap<String, (Zone, i16, i16)> = BTreeMap::new();
    let mut events = Vec::new();
    for sheet in sheets {
        events.extend(sheet_events(sheet, method));
        note_zones(sheet, &mut used);
    }
    let zones = used
        .iter()
        .map(|(name, (rules, from, to))| zone::describe(name, rules, *from, *to));
    out.components = zones.chain(events).collect();
    ics::write(&[out])
}

/// Every zone a file mentions, with the years it has to explain.
fn note_zones(sheet: &Sheet, used: &mut BTreeMap<String, (Zone, i16, i16)>) {
    let mut note = |timing: &Timing, to: i16| {
        let Timing::Clock {
            from,
            zone,
            to_zone,
            ..
        } = timing
        else {
            return;
        };
        for zone in [Some(zone), to_zone.as_ref()].into_iter().flatten() {
            let Some(name) = zone.name.clone().filter(|n| n != "UTC") else {
                continue;
            };
            let years = used.entry(name).or_insert((zone.clone(), from.year(), to));
            (years.1, years.2) = (years.1.min(from.year()), years.2.max(to));
        }
    };
    for part in &sheet.series.parts {
        let start = part.timing.start().year();
        let last = match part.rule.as_ref().map(|r| r.ends) {
            None => start + 1,
            Some(Ends::Until(until)) => until
                .on_clock(&jiff::tz::TimeZone::UTC)
                .year()
                .saturating_add(1),
            Some(_) => start.saturating_add(10),
        };
        note(&part.timing, last.min(start.saturating_add(30)));
    }
    for timing in sheet
        .series
        .own
        .values()
        .filter_map(|own| own.timing.as_ref())
    {
        note(timing, timing.start().year().saturating_add(1));
    }
}

fn sheet_events(sheet: &Sheet, method: Option<&str>) -> Vec<Component> {
    let series = &sheet.series;
    let Some(part) = series.parts.first() else {
        return Vec::new();
    };
    let mut main = event(sheet, &part.fields, &part.timing, &sheet.guests, method);
    if let Some(which) = part
        .fields
        .get("only")
        .and_then(Value::as_str)
        .and_then(only)
    {
        main.properties
            .insert(1, Property::of_when("RECURRENCE-ID", &which));
    }
    if let Some(rule) = &part.rule {
        main.properties
            .push(Property::new("RRULE", rule.to_string()));
    }
    for at in &part.also {
        main.properties
            .push(Property::of_when("RDATE", &when(*at, &part.timing)));
    }
    let mut out = Vec::new();
    for (key, own) in &series.own {
        // Without its place in the series, at the time it was meant for.
        let one = series.find(*key).unwrap_or_else(|| orphan(part, *key));
        if own.gone {
            let at = when(one.planned.start(), &part.timing);
            main.properties.push(Property::of_when("EXDATE", &at));
            continue;
        }
        let mut guests = sheet.guests.clone();
        for (_, said) in sheet.answers.iter().filter(|(k, _)| k == key) {
            if let Some(guest) = guests.iter_mut().find(|g| g.is(said)) {
                guest.answer.clone_from(&said.answer);
                guest.note.clone_from(&said.note);
            }
        }
        let mut changed = event(sheet, &series.fields(&one), &one.timing, &guests, method);
        let at = Property::of_when("RECURRENCE-ID", &when(one.planned.start(), &part.timing));
        changed.properties.insert(1, at);
        out.push(changed);
    }
    out.insert(0, main);
    out
}

/// The one time of somebody else's series that an event is about.
fn only(text: &str) -> Option<When> {
    if let Some((at, zone)) = text.strip_suffix(']').and_then(|t| t.split_once('[')) {
        let zone = zone.to_owned();
        return Some(When::Zoned {
            at: at.parse().ok()?,
            zone,
        });
    }
    if text.ends_with('Z') {
        return Some(When::Utc(text.parse().ok()?));
    }
    match text.contains('T') {
        true => Some(When::Floating(text.parse().ok()?)),
        false => Some(When::Day(text.parse().ok()?)),
    }
}

fn orphan(part: &Part, key: crate::series::Key) -> Occurrence {
    let planned = part.timing.at(part.at_key(key));
    Occurrence {
        part: 0,
        key: Some(key),
        timing: planned.clone(),
        planned,
        changed: Some(key),
    }
}

/// A time in a series, written the way its start is.
fn when(at: DateTime, like: &Timing) -> When {
    match like {
        Timing::Days { .. } => When::Day(at.date()),
        Timing::Clock { zone, .. } => on_clock(at, zone),
    }
}

fn on_clock(at: DateTime, zone: &Zone) -> When {
    match zone.name.as_deref() {
        None => When::Floating(at),
        Some("UTC") => When::Utc(moment(zone.moment(at))),
        Some(name) => When::Zoned {
            at,
            zone: name.to_owned(),
        },
    }
}

fn moment(at: Time) -> Timestamp {
    Timestamp::from_millisecond(at).unwrap_or(Timestamp::UNIX_EPOCH)
}

fn event(
    sheet: &Sheet,
    fields: &Fields,
    timing: &Timing,
    guests: &[Guest],
    method: Option<&str>,
) -> Component {
    let text = |field: &str| {
        fields
            .get(field)
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
    };
    let number = |field: &str| fields.get(field).and_then(Value::as_i64);
    let texts = |field: &str| {
        let all = fields.get(field).and_then(Value::as_array);
        all.into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
    };
    let mut out = Component::new("VEVENT");
    let mut add = |property: Property| out.properties.push(property);
    add(Property::new("UID", sheet.uid.clone()));
    // Never the time right now, so the same event always gives the same file.
    let touched = moment(number("touched").unwrap_or(0))
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string();
    add(Property::new("DTSTAMP", touched.clone()));
    add(Property::new("LAST-MODIFIED", touched));
    if let Some(sequence) = number("sequence") {
        add(Property::new("SEQUENCE", sequence.to_string()));
    }
    let (start, end) = match timing {
        Timing::Days { first, last } => {
            let after = days::later(*last, 1).unwrap_or(*last);
            (When::Day(*first), When::Day(after))
        }
        Timing::Clock {
            from,
            to,
            zone,
            to_zone,
        } => (
            on_clock(*from, zone),
            on_clock(*to, to_zone.as_ref().unwrap_or(zone)),
        ),
    };
    add(Property::of_when("DTSTART", &start));
    add(Property::of_when("DTEND", &end));
    for (name, field) in [
        ("SUMMARY", "title"),
        ("LOCATION", "place"),
        ("DESCRIPTION", "notes"),
    ] {
        if let Some(text) = text(field) {
            add(Property::of_text(name, text));
        }
    }
    if let Some(url) = text("url") {
        add(Property::new("URL", url).with("VALUE", "URI"));
    }
    let tags = texts("tags");
    if !tags.is_empty() {
        add(Property::of_list("CATEGORIES", tags));
    }
    for link in texts("links") {
        add(Property::new("X-NBK-LINK", link));
    }
    if let Some(color) = text("color") {
        add(Property::new("COLOR", color));
    }
    let free = fields.get("busy") == Some(&Value::Bool(false));
    add(Property::new(
        "TRANSP",
        if free { "TRANSPARENT" } else { "OPAQUE" },
    ));
    let status = match text("status") {
        Some("sure") => Some("CONFIRMED"),
        Some("maybe") => Some("TENTATIVE"),
        Some("cancelled") => Some("CANCELLED"),
        _ => (method == Some("CANCEL")).then_some("CANCELLED"),
    };
    if let Some(status) = status {
        add(Property::new("STATUS", status));
    }
    if sheet.private {
        add(Property::new("CLASS", "PRIVATE"));
    }
    if let Some(organizer) = &sheet.organizer {
        add(person("ORGANIZER", organizer, false));
    }
    for guest in guests {
        add(person("ATTENDEE", guest, method == Some("REQUEST")));
    }
    let (properties, components) = kept(fields.get("extra"));
    out.properties.extend(properties);
    out.components = components;
    if method.is_none() {
        out.components
            .extend(sheet.reminders.iter().map(|before| alarm(*before)));
    }
    out
}

fn person(name: &str, guest: &Guest, asks: bool) -> Property {
    let address = match (&guest.email, &guest.user) {
        (Some(email), _) => format!("mailto:{email}"),
        (None, Some(user)) => format!("urn:nbk:user:{user}"),
        (None, None) => "invalid:nobody".to_owned(),
    };
    let mut out = Property::new(name, address);
    if let Some(name) = &guest.name {
        out = out.with("CN", name.clone());
    }
    if let Some(user) = &guest.user {
        out = out.with("X-NBK-USER", user.clone());
    }
    if name == "ATTENDEE" {
        let said = match guest.answer.as_deref() {
            Some("yes") => "ACCEPTED",
            Some("maybe") => "TENTATIVE",
            Some("no") => "DECLINED",
            _ => "NEEDS-ACTION",
        };
        out = out.with("PARTSTAT", said);
        out = out.with(
            "ROLE",
            if guest.optional {
                "OPT-PARTICIPANT"
            } else {
                "REQ-PARTICIPANT"
            },
        );
        if asks && guest.answer.is_none() {
            out = out.with("RSVP", "TRUE");
        }
        if let Some(note) = &guest.note {
            out = out.with("X-RESPONSE-COMMENT", note.clone());
        }
    }
    out.params.extend(guest.extra.clone());
    out
}

fn alarm(before: i64) -> Component {
    let mut out = Component::new("VALARM");
    let (sign, size) = (if before > 0 { "-" } else { "" }, before.abs());
    out.properties = vec![
        Property::new("ACTION", "DISPLAY"),
        Property::of_text("DESCRIPTION", "Reminder"),
        Property::new("TRIGGER", format!("{sign}PT{size}M")),
    ];
    out
}
