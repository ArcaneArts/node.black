//! Time zones by name.
//!
//! An event keeps what its clock says and the name of the place. The exact
//! moment follows from that and from the rules of the place, which governments
//! change. So a meeting at nine stays at nine.

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone, TimeZoneDatabase};
use std::collections::BTreeMap;

/// Every zone there is. The rules come with the program and never from the
/// computer, or two computers could disagree about the same event.
#[derive(Debug, Clone)]
pub struct Zones {
    all: TimeZoneDatabase,
    version: String,
    changed: BTreeMap<String, TimeZone>,
}

/// The clock an event goes by.
#[derive(Debug, Clone)]
pub struct Zone {
    /// Its name, or `None` for the clock of whoever is looking.
    pub name: Option<String>,
    rules: TimeZone,
}

/// Rules do not count, since they follow from the name.
impl PartialEq for Zone {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Default for Zones {
    fn default() -> Self {
        Self {
            all: TimeZoneDatabase::bundled(),
            version: jiff_tzdb::VERSION.to_owned(),
            changed: BTreeMap::new(),
        }
    }
}

impl Zones {
    /// The same, with other rules for one place. For testing what happens when
    /// a government changes its mind.
    pub fn with_rules(mut self, name: &str, rules: TimeZone) -> Self {
        self.version.push('+');
        self.changed.insert(name.to_owned(), rules);
        self
    }

    /// Which edition of the rules this is.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// A zone by its own name, such as `Europe/Amsterdam`, or a fixed distance
    /// from UTC, such as `+02:00`.
    pub fn get(&self, name: &str) -> Option<Zone> {
        if let Some(rules) = self.changed.get(name) {
            return Some(Zone {
                name: Some(name.to_owned()),
                rules: rules.clone(),
            });
        }
        if let Some(offset) = offset(name) {
            return Some(Zone::fixed(offset));
        }
        let rules = self.all.get(name).ok()?;
        let name = rules.iana_name().unwrap_or(name).to_owned();
        Some(Zone {
            name: Some(name),
            rules,
        })
    }

    /// A zone by whatever name a file uses for it: its own, the one Windows has,
    /// or one with something in front, such as `/mozilla.org/Europe/Paris`.
    pub fn find(&self, name: &str) -> Option<Zone> {
        let name = name.trim().trim_matches('"');
        if let Some(zone) = self.get(name) {
            return Some(zone);
        }
        if let Some(own) = windows(name) {
            return self.get(own);
        }
        let mut rest = name;
        while let Some((_, after)) = rest.split_once('/') {
            rest = after;
            if let Some(zone) = self.get(rest) {
                return Some(zone);
            }
        }
        None
    }

    /// Every name, for choosing one.
    pub fn names(&self) -> Vec<String> {
        self.all.available().map(|name| name.to_string()).collect()
    }
}

/// `+02:00` or `-0330`, in seconds.
fn offset(name: &str) -> Option<Offset> {
    let (back, digits) = match name.strip_prefix('+') {
        Some(rest) => (1, rest),
        None => (-1, name.strip_prefix('-')?),
    };
    let digits: String = digits.chars().filter(|c| *c != ':').collect();
    let number = |range| digits.get(range).and_then(|d: &str| d.parse::<i32>().ok());
    let (hours, minutes) = (number(0..2)?, number(2..4)?);
    let fits = digits.len() == 4 && hours < 24 && minutes < 60;
    fits.then(|| Offset::from_seconds(back * (hours * 3600 + minutes * 60)).ok())?
}

/// From [Unicode's table](https://github.com/unicode-org/cldr).
fn windows(name: &str) -> Option<&'static str> {
    let all = include_str!("windows-zones.txt").lines();
    let mut all = all.filter_map(|line| line.split_once('\t'));
    all.find(|(theirs, _)| theirs.eq_ignore_ascii_case(name))
        .map(|(_, ours)| ours)
}

impl Zone {
    /// No place at all: seven in the morning wherever you wake up.
    pub fn floating() -> Self {
        Self {
            name: None,
            rules: TimeZone::UTC,
        }
    }

    pub fn utc() -> Self {
        Self {
            name: Some("UTC".into()),
            rules: TimeZone::UTC,
        }
    }

    /// A zone that never changes its clocks.
    pub fn fixed(offset: Offset) -> Self {
        let seconds = offset.seconds();
        let (sign, size) = (if seconds < 0 { '-' } else { '+' }, seconds.abs());
        let name = format!("{sign}{:02}:{:02}", size / 3600, size / 60 % 60);
        Self {
            name: Some(name),
            rules: TimeZone::fixed(offset),
        }
    }

    /// A name we do not know, with the distance from UTC it had when somebody
    /// who did know it saved the event.
    pub fn unknown(name: &str, clock: DateTime, moment: i64) -> Self {
        let distance = crate::days::seconds(clock) - moment.div_euclid(1000);
        let offset = i32::try_from(distance)
            .ok()
            .and_then(|s| Offset::from_seconds(s).ok());
        Self {
            name: Some(name.to_owned()),
            rules: offset.map_or(TimeZone::UTC, TimeZone::fixed),
        }
    }

    pub fn is_floating(&self) -> bool {
        self.name.is_none()
    }

    /// The rules, or those of whoever is looking if this has none of its own.
    pub fn rules<'a>(&'a self, viewer: &'a Zone) -> &'a TimeZone {
        if self.is_floating() {
            &viewer.rules
        } else {
            &self.rules
        }
    }

    /// When a clock here says this. A time that is skipped when clocks go
    /// forward counts as the same distance after, so nothing falls out. A time
    /// that comes twice is the first one.
    pub fn moment(&self, at: DateTime) -> i64 {
        let found = self.rules.to_timestamp(at).map(Timestamp::as_millisecond);
        // Only at the very ends of time.
        found.unwrap_or_else(|_| crate::days::seconds(at) * 1000)
    }

    /// What a clock here says at a moment.
    pub fn clock(&self, moment: i64) -> DateTime {
        let moment = Timestamp::from_millisecond(moment).unwrap_or(if moment < 0 {
            Timestamp::MIN
        } else {
            Timestamp::MAX
        });
        self.rules.to_datetime(moment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_zone_by_any_name() {
        let zones = Zones::default();
        for (theirs, ours) in [
            ("Europe/Amsterdam", "Europe/Amsterdam"),
            ("europe/amsterdam", "Europe/Amsterdam"),
            ("W. Europe Standard Time", "Europe/Berlin"),
            ("Pacific Standard Time", "America/Los_Angeles"),
            (
                "/freeassociation.sourceforge.net/Tzfile/Europe/Paris",
                "Europe/Paris",
            ),
            (
                "/mozilla.org/20050126_1/America/Argentina/Ushuaia",
                "America/Argentina/Ushuaia",
            ),
            ("-0330", "-03:30"),
            ("UTC", "UTC"),
        ] {
            let found = zones.find(theirs).unwrap_or_else(|| panic!("{theirs}"));
            assert_eq!(found.name.as_deref(), Some(ours));
        }
        for wrong in [
            "",
            "Nowhere/Land",
            "+25:00",
            "+1",
            "é",
            "Customized Time Zone",
        ] {
            assert!(zones.find(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn every_windows_name_leads_somewhere() {
        let zones = Zones::default();
        let all: Vec<_> = include_str!("windows-zones.txt").lines().collect();
        assert!(all.len() > 130);
        for line in all {
            let (theirs, _) = line.split_once('\t').unwrap();
            assert!(zones.find(theirs).is_some(), "{theirs}");
        }
    }

    #[test]
    fn skipped_and_repeated_hours() {
        let zone = Zones::default().get("Europe/Amsterdam").unwrap();
        let shown = |text: &str| zone.clock(zone.moment(text.parse().unwrap())).to_string();
        // Clocks go from 02:00 to 03:00 on 29 March 2026.
        assert_eq!(shown("2026-03-29T02:30:00"), "2026-03-29T03:30:00");
        assert_eq!(shown("2026-10-25T02:30:00"), "2026-10-25T02:30:00");
        let twice = zone.moment("2026-10-25T02:30:00".parse().unwrap());
        assert_eq!(
            twice,
            "2026-10-25T00:30:00Z"
                .parse::<Timestamp>()
                .unwrap()
                .as_millisecond()
        );
    }
}
