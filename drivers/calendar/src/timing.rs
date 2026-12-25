//! When something is: whole days, or from one time on a clock to another.

use crate::days::{self, DAY};
use crate::zones::{Zone, Zones};
use jiff::civil::{Date, DateTime};
use jiff::{Span, Timestamp};
use nbk_driver::{Error, Fields, Record, Result, Value, json};

/// The fields that together say when something is. They are always written
/// together, so two edits made apart can never mix the start of one with the
/// end of the other.
pub const FIELDS: [&str; 6] = ["start", "end", "from", "to", "zone", "to_zone"];

#[derive(Debug, Clone, PartialEq)]
pub enum Timing {
    /// Whole days, the last one included. The same days for everyone.
    Days { first: Date, last: Date },
    /// From one time on a clock to another.
    Clock {
        from: DateTime,
        to: DateTime,
        zone: Zone,
        /// Where it ends, if that is somewhere else, as a flight does.
        to_zone: Option<Zone>,
    },
}

impl Timing {
    /// From the fields of a record.
    pub fn read(record: &Record, zones: &Zones) -> Result<Self> {
        let bad = |field: &str| Error::bad_input(field, "is not a day or a time");
        if let Some(first) = record.fields.get("start").and_then(Value::as_str) {
            let day = |text: &str| text.parse::<Date>().ok().filter(|d| *d >= days::FIRST);
            let first = day(first).ok_or_else(|| bad("start"))?;
            let last = day(record.text("end")).ok_or_else(|| bad("end"))?;
            return Self::Days { first, last }.checked();
        }
        let start = record.number("start").ok_or_else(|| bad("start"))?;
        let end = record.number("end").ok_or_else(|| bad("end"))?;
        let clock = |field: &str| {
            record
                .text(field)
                .parse::<DateTime>()
                .map_err(|_| bad(field))
        };
        let (from, to) = (clock("from")?, clock("to")?);
        let zone = |field: &str, at, moment| match record.text(field) {
            "" => None,
            name => Some(
                zones
                    .get(name)
                    .unwrap_or_else(|| Zone::unknown(name, at, moment)),
            ),
        };
        Self::Clock {
            from,
            to,
            zone: zone("zone", from, start).unwrap_or_else(Zone::floating),
            to_zone: zone("to_zone", to, end),
        }
        .checked()
    }

    /// Itself, if it makes sense.
    pub fn checked(self) -> Result<Self> {
        let whole = |at: DateTime| at.subsec_nanosecond() == 0 && at.year() >= 1;
        let (start, end) = self.span(&Zone::utc());
        match &self {
            Self::Clock { from, to, .. } if !whole(*from) || !whole(*to) => Err(Error::bad_input(
                "start",
                "must be a whole second in the years 1 to 9999",
            )),
            Self::Clock { .. } if end < start => {
                Err(Error::bad_input("end", "is before the start"))
            }
            Self::Days { first, last } if last < first => {
                Err(Error::bad_input("end", "is before the start"))
            }
            _ => Ok(self),
        }
    }

    /// Into the fields of a record, clearing what does not apply.
    pub fn write(&self, fields: &mut Fields) {
        for field in FIELDS {
            fields.remove(field);
        }
        let mut set = |field: &str, value: Value| fields.insert(field.into(), value);
        match self {
            Self::Days { first, last } => {
                set("start", first.to_string().into());
                set("end", last.to_string().into());
            }
            Self::Clock {
                from,
                to,
                zone,
                to_zone,
            } => {
                // Without a zone of its own, as if it were in UTC.
                let (start, end) = self.span(&Zone::utc());
                set("start", start.into());
                set("end", end.into());
                set("from", from.to_string().into());
                set("to", to.to_string().into());
                if let Some(name) = &zone.name {
                    set("zone", name.clone().into());
                }
                if let Some(name) = to_zone.as_ref().and_then(|z| z.name.clone()) {
                    set("to_zone", name.into());
                }
            }
        }
    }

    /// When it starts and ends, in milliseconds, for somebody in a zone. The
    /// end is the first moment after it.
    pub fn span(&self, viewer: &Zone) -> (i64, i64) {
        match self {
            Self::Days { first, last } => {
                let after = days::later(*last, 1).unwrap_or(*last);
                let midnight = |day: Date| viewer.moment(day.at(0, 0, 0, 0));
                (midnight(*first), midnight(after))
            }
            Self::Clock {
                from,
                to,
                zone,
                to_zone,
            } => {
                let of = |zone: &Zone, at| {
                    if zone.is_floating() {
                        viewer.moment(at)
                    } else {
                        zone.moment(at)
                    }
                };
                (of(zone, *from), of(to_zone.as_ref().unwrap_or(zone), *to))
            }
        }
    }

    /// The same length, starting at another time on the same clock. Hours count
    /// as hours, also in a night when clocks change.
    pub fn at(&self, start: DateTime) -> Self {
        match self {
            Self::Days { first, last } => {
                let long = days::number(*last) - days::number(*first);
                let first = start.date();
                let last = days::later(first, long).unwrap_or(days::LAST);
                Self::Days { first, last }
            }
            Self::Clock { zone, to_zone, .. } => {
                let (from, to) = self.span(&Zone::utc());
                let end = zone.moment(start) + (to - from);
                Self::Clock {
                    from: start,
                    to: to_zone.as_ref().unwrap_or(zone).clock(end),
                    zone: zone.clone(),
                    to_zone: to_zone.clone(),
                }
            }
        }
    }

    /// What the clock says when it starts. Midnight for whole days.
    pub fn start(&self) -> DateTime {
        match self {
            Self::Days { first, .. } => first.at(0, 0, 0, 0),
            Self::Clock { from, .. } => *from,
        }
    }

    pub fn is_days(&self) -> bool {
        matches!(self, Self::Days { .. })
    }

    /// Its zone. Whole days have none, like seven in the morning anywhere.
    pub fn zone(&self) -> Zone {
        match self {
            Self::Days { .. } => Zone::floating(),
            Self::Clock { zone, .. } => zone.clone(),
        }
    }

    /// How long it is, in milliseconds.
    pub fn length(&self) -> i64 {
        let (start, end) = self.span(&Zone::utc());
        end - start
    }

    /// Moves this the way somebody moved another one: by as much, to the same
    /// zone, and to the same length if it had the same length before.
    pub fn follow(&self, before: &Self, after: &Self) -> Self {
        let moved = days::seconds(after.start()) - days::seconds(before.start());
        let start = days::seconds(self.start()) + moved;
        let start = if after.is_days() {
            start.div_euclid(DAY) * DAY
        } else {
            start
        };
        let start = days::clock(start).unwrap_or(self.start());
        // Turning days into hours or back leaves only the new length.
        let same = self.is_days() == after.is_days() && self.length() != before.length();
        if !same {
            return after.at(start);
        }
        match (self, after) {
            (Self::Clock { to_zone, .. }, Self::Clock { zone, .. }) => {
                let moved = Self::Clock {
                    from: start,
                    to: start,
                    zone: zone.clone(),
                    to_zone: to_zone.clone(),
                };
                let end = zone.moment(start) + self.length();
                moved.until(end)
            }
            _ => self.at(start),
        }
    }

    /// The same start, ending at another moment.
    fn until(self, end: i64) -> Self {
        match self {
            Self::Clock {
                from,
                zone,
                to_zone,
                ..
            } => Self::Clock {
                from,
                to: to_zone.as_ref().unwrap_or(&zone).clock(end),
                zone,
                to_zone,
            },
            days => days,
        }
    }

    /// For people and programs: the exact moments, or days, and what the clock
    /// says in its own zone.
    pub fn show(&self, viewer: &Zone) -> Fields {
        let mut out = Fields::new();
        self.write(&mut out);
        if let Self::Clock { zone, to_zone, .. } = self {
            let (start, end) = self.span(viewer);
            let own = |zone: &Zone, at| {
                let zone = if zone.is_floating() { viewer } else { zone };
                json!(zone.clock(at).to_string())
            };
            out.insert("start".into(), start.into());
            out.insert("end".into(), end.into());
            // A skipped hour shows as the time it really is.
            out.insert("from".into(), own(zone, start));
            out.insert("to".into(), own(to_zone.as_ref().unwrap_or(zone), end));
        }
        out
    }
}

/// A day or a time as somebody wrote it.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    Day(Date),
    Clock(DateTime, Option<Zone>),
    Moment(i64),
}

/// `2026-12-24`, `2026-12-24T09:30`, the same with `Z` or `+01:00`, or with a
/// place, `[Europe/Amsterdam]`.
pub fn said(field: &str, text: &str, zones: &Zones) -> Result<Said> {
    let bad = || {
        let why =
            format!("{text:?} is not a day such as 2026-12-24 or a time such as 2026-12-24T09:30");
        Error::bad_input(field, why)
    };
    let text = text.trim();
    let (plain, place) = match text.strip_suffix(']').and_then(|t| t.split_once('[')) {
        Some((plain, place)) => {
            let zone = zones.find(place);
            (plain, Some(zone.ok_or_else(|| unknown_zone(place))?))
        }
        None => (text, None),
    };
    if let Ok(day) = plain.parse::<Date>().map_err(|_| ())
        && plain.len() == 10
    {
        return if day >= days::FIRST {
            Ok(Said::Day(day))
        } else {
            Err(bad())
        };
    }
    let time_at = plain.find(['T', 't', ' ']).ok_or_else(bad)?;
    let exact = plain[time_at..].contains(['Z', 'z', '+', '-']);
    if exact {
        let moment: Timestamp = plain.parse().map_err(|_| bad())?;
        let moment = moment.as_second() * 1000;
        return Ok(match place {
            Some(zone) => Said::Clock(zone.clock(moment), Some(zone)),
            None => Said::Moment(moment),
        });
    }
    let at: DateTime = plain.parse().map_err(|_| bad())?;
    let at = at.with().subsec_nanosecond(0).build().map_err(|_| bad())?;
    if at.date() < days::FIRST {
        return Err(bad());
    }
    Ok(Said::Clock(at, place))
}

pub fn unknown_zone(name: &str) -> Error {
    Error::bad_input(
        "zone",
        format!("{name:?} is not a time zone such as Europe/Amsterdam"),
    )
}

/// When something is, from what somebody filled in. Without an end it takes an
/// hour, or the whole day. The end can also be a length, `PT45M`.
pub fn asked(start: Said, end: Option<&str>, zone: &Zone, zones: &Zones) -> Result<Timing> {
    let end = end.map(str::trim).filter(|e| !e.is_empty());
    let long = |text: &str| {
        let iso = text.starts_with(['P', 'p']);
        iso.then(|| text.parse::<Span>().ok()).flatten()
    };
    let too_far = || Error::bad_input("end", "is too far away");
    if let Said::Day(first) = start {
        let last = match end {
            None => first,
            Some(text) => match (long(text), said("end", text, zones)) {
                (Some(span), _) => {
                    let after = first.checked_add(span).map_err(|_| too_far())?;
                    days::later(after, -1).unwrap_or(first).max(first)
                }
                (None, Ok(Said::Day(last))) => last,
                (None, Ok(_)) => {
                    return Err(Error::bad_input(
                        "end",
                        "is a time, and the start is a whole day",
                    ));
                }
                (None, Err(e)) => return Err(e),
            },
        };
        return Timing::Days { first, last }.checked();
    }
    let on_clock = |said: Said, zone: &Zone| match said {
        Said::Moment(at) => (zone.clock(at), zone.clone()),
        Said::Clock(at, own) => (at, own.unwrap_or_else(|| zone.clone())),
        Said::Day(day) => (day.at(0, 0, 0, 0), zone.clone()),
    };
    let (from, zone) = on_clock(start, zone);
    let (to, to_zone) = match end {
        None => (zone.clock(zone.moment(from) + 3_600_000), zone.clone()),
        Some(text) => match long(text) {
            Some(span) => {
                // Days follow the calendar, and hours are hours.
                let days = Span::new()
                    .years(span.get_years())
                    .months(span.get_months());
                let days = days.weeks(span.get_weeks()).days(span.get_days());
                let on = from.checked_add(days).map_err(|_| too_far())?;
                let rest = Span::new()
                    .hours(span.get_hours())
                    .minutes(span.get_minutes());
                let rest = rest.seconds(span.get_seconds()).total(jiff::Unit::Second);
                let rest = rest.map_err(|_| too_far())? as i64;
                (zone.clock(zone.moment(on) + rest * 1000), zone.clone())
            }
            None => match said("end", text, zones)? {
                Said::Day(_) => {
                    return Err(Error::bad_input(
                        "end",
                        "is a whole day, and the start is a time",
                    ));
                }
                end => on_clock(end, &zone),
            },
        },
    };
    Timing::Clock {
        from,
        to,
        to_zone: (to_zone != zone).then_some(to_zone),
        zone,
    }
    .checked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(start: &str, end: Option<&str>, zone: &str) -> Result<Timing> {
        let zones = Zones::default();
        asked(
            said("start", start, &zones)?,
            end,
            &zones.get(zone).unwrap(),
            &zones,
        )
    }

    fn fields(start: &str, end: Option<&str>) -> Value {
        let mut out = Fields::new();
        timing(start, end, "Europe/Amsterdam")
            .unwrap()
            .write(&mut out);
        out.into()
    }

    #[test]
    fn what_people_and_programs_write() {
        let nine = json!({
            "start": 1_798_099_200_000_i64, "end": 1_798_102_800_000_i64,
            "from": "2026-12-24T09:00:00", "to": "2026-12-24T10:00:00", "zone": "Europe/Amsterdam",
        });
        for (start, end) in [
            ("2026-12-24T09:00", None),
            ("2026-12-24 09:00:00", Some("2026-12-24T10:00")),
            ("2026-12-24T08:00Z", Some("PT1H")),
            ("2026-12-24T03:00-05:00", Some("PT60M")),
            (
                "2026-12-24T09:00[Europe/Amsterdam]",
                Some("2026-12-24T09:00Z"),
            ),
        ] {
            assert_eq!(fields(start, end), nine, "{start} {end:?}");
        }
        assert_eq!(
            fields("2026-12-24", None),
            json!({ "start": "2026-12-24", "end": "2026-12-24" })
        );
        let three = json!({ "start": "2026-12-24", "end": "2026-12-26" });
        assert_eq!(fields("2026-12-24", Some("P3D")), three);
        assert_eq!(fields("2026-12-24", Some("2026-12-26")), three);
        // A flight that lands before it left, on the clock.
        let flight = fields(
            "2026-12-24T13:00",
            Some("2026-12-24T12:50[Atlantic/Azores]"),
        );
        assert_eq!(flight["to_zone"], "Atlantic/Azores");
    }

    #[test]
    fn what_makes_no_sense() {
        for (start, end) in [
            ("tomorrow", None),
            ("2026-02-30", None),
            ("2026-12-24T25:00", None),
            ("2026-12-24T09:00", Some("2026-12-24T08:00")),
            ("2026-12-24T09:00", Some("2026-12-24")),
            ("2026-12-24", Some("2026-12-23")),
            ("2026-12-24", Some("2026-12-24T09:00")),
            ("2026-12-24T09:00[Nowhere/Land]", None),
            ("0000-01-01", None),
            ("", None),
            ("é", None),
        ] {
            assert!(
                timing(start, end, "Europe/Amsterdam").is_err(),
                "{start} {end:?}"
            );
        }
    }

    #[test]
    fn hours_are_hours_when_clocks_change() {
        let night = timing(
            "2026-10-23T23:00",
            Some("2026-10-24T07:00"),
            "Europe/Amsterdam",
        )
        .unwrap();
        // The night in which an hour comes twice.
        let long = night.at("2026-10-24T23:00:00".parse().unwrap());
        let Timing::Clock { to, .. } = &long else {
            panic!()
        };
        assert_eq!(
            (to.to_string(), long.length()),
            ("2026-10-25T06:00:00".into(), night.length())
        );
    }

    #[test]
    fn a_name_nobody_knows_keeps_its_moment() {
        let record = Record::new("event", "a")
            .with("start", 1_798_099_200_000_i64)
            .with("end", 1_798_102_800_000_i64)
            .with("from", "2026-12-24T09:00:00")
            .with("to", "2026-12-24T10:00:00")
            .with("zone", "Moon/Base");
        let timing = Timing::read(&record, &Zones::default()).unwrap();
        let mut again = Record::new("event", "a");
        timing.write(&mut again.fields);
        assert_eq!(again, record);
    }
}
