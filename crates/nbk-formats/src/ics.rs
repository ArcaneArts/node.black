//! Calendar files, `.ics`, as [RFC 5545] describes them and as programs really
//! write them.
//!
//! This gives components and properties. What a repeating event means, and what
//! a time zone's name stands for, is for the calendar.
//!
//! [RFC 5545]: https://www.rfc-editor.org/rfc/rfc5545

use crate::component::{self, Component, Components, Property};
use crate::{Error, Result};
use jiff::{Span, Timestamp, civil, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Reads a calendar file. Lines that make no sense are listed and skipped, and
/// a file that stops halfway says so in [`Components::cut`].
///
/// Most files hold one `VCALENDAR`. Some hold several, and some only the event.
pub fn read(file: &[u8]) -> Result<Components> {
    let what = "a calendar file";
    let found = component::read(file, what)?;
    let ours = |c: &Component| c.name.starts_with('V') && c.name != "VCARD";
    match found.components.iter().any(ours) {
        true => Ok(found),
        false => Err(Error::not_that(what)),
    }
}

/// Writes a calendar file.
pub fn write(components: &[Component]) -> String {
    component::write(components)
}

/// When something is, the way the file says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// A whole day, the same day everywhere.
    Day(civil::Date),
    /// A time on the clock of whoever is looking.
    Floating(civil::DateTime),
    /// An exact moment.
    Utc(Timestamp),
    /// A time on the clock of one place.
    Zoned {
        /// What the clock says there.
        at: civil::DateTime,
        /// The zone as the file names it. Often `Europe/Amsterdam`, sometimes
        /// `W. Europe Standard Time`, or a name explained by a `VTIMEZONE` in
        /// the same file.
        zone: String,
    },
}

/// A stretch of time, such as when somebody is busy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Period {
    /// Its start.
    pub start: When,
    /// Its end.
    pub end: End,
}

/// How a file says when something ends.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// At this time.
    At(When),
    /// After this long.
    After(Span),
}

impl PartialEq for End {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::At(a), Self::At(b)) => a == b,
            (Self::After(a), Self::After(b)) => a.fieldwise() == b.fieldwise(),
            _ => false,
        }
    }
}

impl fmt::Display for When {
    /// As the value of a property. The zone goes in a parameter, which
    /// [`Property::of_when`] takes care of.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Day(day) => write!(f, "{}", day.strftime("%Y%m%d")),
            Self::Floating(at) | Self::Zoned { at, .. } => {
                write!(f, "{}", at.strftime("%Y%m%dT%H%M%S"))
            }
            Self::Utc(at) => write!(f, "{}", at.strftime("%Y%m%dT%H%M%SZ")),
        }
    }
}

impl Property {
    /// With a time, or a whole day.
    pub fn of_when(name: &str, when: &When) -> Self {
        let plain = Self::new(name, when.to_string());
        match when {
            When::Day(_) => plain.with("VALUE", "DATE"),
            When::Zoned { zone, .. } => plain.with("TZID", zone),
            When::Floating(_) | When::Utc(_) => plain,
        }
    }

    /// The value as a time, such as the start of an event.
    pub fn when(&self) -> Result<When> {
        when(self.value.trim(), self.param("TZID"))
    }
    /// The value as several times, such as the days a repeating event skips.
    pub fn whens(&self) -> Result<Vec<When>> {
        let all = self.value.split(',').map(str::trim);
        all.filter(|v| !v.is_empty())
            .map(|v| when(v, self.param("TZID")))
            .collect()
    }
    /// The value as stretches of time, such as when somebody is busy.
    pub fn periods(&self) -> Result<Vec<Period>> {
        let zone = self.param("TZID");
        let one = |text: &str| {
            let wrong = || Error::damaged(format!("{text:?} is not a stretch of time"));
            let (start, end) = text.split_once('/').ok_or_else(wrong)?;
            Ok(Period {
                start: when(start, zone)?,
                end: match length(end) {
                    Some(long) => End::After(long),
                    None => End::At(when(end, zone)?),
                },
            })
        };
        let all = self.value.split(',').map(str::trim);
        all.filter(|v| !v.is_empty()).map(one).collect()
    }
    /// The value as a length, such as `PT1H`, or `-PT15M` for a reminder that
    /// comes before.
    pub fn length(&self) -> Result<Span> {
        let wrong = || Error::damaged(format!("{:?} is not a length of time", self.value));
        length(self.value.trim()).ok_or_else(wrong)
    }
}

fn length(text: &str) -> Option<Span> {
    let unsigned = text.trim_start_matches(['+', '-']);
    let iso = unsigned.starts_with(['P', 'p']);
    iso.then(|| text.parse().ok()).flatten()
}

/// `20261224`, `20261224T123000` or `20261224T123000Z`. Dashes and colons are
/// against the rules, and understood.
fn when(text: &str, zone: Option<&str>) -> Result<When> {
    let wrong = || Error::damaged(format!("{text:?} is not a time"));
    let plain: String = text.chars().filter(|c| !matches!(c, '-' | ':')).collect();
    let (day, time) = match plain.split_once(['T', 't']) {
        Some((day, time)) => (day, Some(time)),
        None => (plain.as_str(), None),
    };
    let number = |text: &str, at: usize, long: usize| -> Option<i8> {
        let part = text.get(at..at + long)?;
        part.bytes().all(|b| b.is_ascii_digit()).then_some(())?;
        part.parse().ok()
    };
    let date = || {
        let year = day
            .get(..4)
            .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))?;
        let (month, of_month) = (number(day, 4, 2)?, number(day, 6, 2)?);
        civil::Date::new(year.parse().ok()?, month, of_month).ok()
    };
    let date = date().filter(|_| day.len() == 8).ok_or_else(wrong)?;
    let Some(time) = time else {
        return Ok(When::Day(date));
    };
    let (time, utc) = match time.strip_suffix(['Z', 'z']) {
        Some(time) => (time, true),
        None => (time, false),
    };
    let clock = || {
        let seconds = if time.len() == 4 {
            0
        } else {
            number(time, 4, 2)?
        };
        // A leap second is as good as the one before it.
        civil::Time::new(number(time, 0, 2)?, number(time, 2, 2)?, seconds.min(59), 0).ok()
    };
    let fits = time.len() == 4 || time.len() == 6;
    let at = date.to_datetime(clock().filter(|_| fits).ok_or_else(wrong)?);
    let exact = || {
        TimeZone::UTC
            .to_timestamp(at)
            .map(When::Utc)
            .map_err(|_| wrong())
    };
    match zone.map(str::trim).filter(|z| !z.is_empty()) {
        _ if utc => exact(),
        Some("UTC" | "Etc/UTC" | "GMT") => exact(),
        Some(zone) => Ok(When::Zoned {
            at,
            zone: zone.into(),
        }),
        None => Ok(When::Floating(at)),
    }
}
