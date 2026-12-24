//! Time zones inside a file. Most name a place. Some describe their own rules,
//! and then we look for the place that has the same ones.

use crate::days;
use crate::rule::{Ends, Rule};
use crate::walk::Walk;
use crate::zones::{Zone, Zones};
use jiff::civil::DateTime;
use jiff::tz::Offset;
use jiff::{Timestamp, tz::TimeZone};
use nbk_formats::component::{Component, Property};
use nbk_formats::ics::When;
use std::collections::{BTreeMap, BTreeSet};

/// One line of what a file says about a zone: from this moment on, clocks are
/// this many seconds ahead.
type Turn = (i64, i64);

/// The place that a zone in a file is about.
pub fn find(name: &str, described: Option<&Component>, year: i16, zones: &Zones) -> Option<Zone> {
    if let Some(zone) = zones.find(name) {
        return Some(zone);
    }
    let described = described?;
    let place = described
        .text("X-LIC-LOCATION")
        .or_else(|| described.text("X-MICROSOFT-OLSON-TZID"));
    if let Some(zone) = place.and_then(|place| zones.find(&place)) {
        return Some(zone);
    }
    let turns = turns(described, year);
    let ahead = |at: i64| {
        let now = turns.iter().rev().find(|(from, _)| *from <= at);
        now.or(turns.first()).map(|(_, ahead)| *ahead)
    };
    // Twice a month, so a different week for changing clocks shows.
    let days = (0..12).flat_map(|month| [(month, 1), (month, 15)]);
    let probes: Vec<i64> = days
        .map(|(m, d)| days::of(year.into(), m + 1, d) * days::DAY + 43_200)
        .collect();
    let offsets: Vec<i64> = probes.iter().filter_map(|at| ahead(*at)).collect();
    if offsets.len() != probes.len() {
        return None;
    }
    let same = |zone: &Zone| {
        let shown = |at: &i64| days::seconds(zone.clock(at * 1000)) - at;
        probes.iter().map(shown).eq(offsets.iter().copied())
    };
    // The larger places first.
    let known = include_str!("../windows-zones.txt").lines();
    let known = known
        .filter_map(|line| line.split_once('\t'))
        .map(|(_, name)| name.to_owned());
    let mut all = known
        .chain(zones.names())
        .filter_map(|name| zones.get(&name));
    all.find(same).or_else(|| {
        let offset = i32::try_from(offsets[0]).ok()?;
        Some(Zone::fixed(Offset::from_seconds(offset).ok()?))
    })
}

/// When clocks change according to the file, around one year.
fn turns(described: &Component, year: i16) -> Vec<Turn> {
    let mut out = Vec::new();
    for part in &described.components {
        let seconds = |name: &str| part.get(name).and_then(|p| offset(&p.value));
        let (Some(before), Some(after)) = (seconds("TZOFFSETFROM"), seconds("TZOFFSETTO")) else {
            continue;
        };
        let Some(Ok(When::Floating(start))) = part.get("DTSTART").map(Property::when) else {
            continue;
        };
        let mut all = vec![start];
        if let Some(rule) = part.get("RRULE").and_then(|p| p.value.parse::<Rule>().ok()) {
            let until = match rule.ends {
                Ends::Until(until) => Some(until.on_clock(&TimeZone::UTC)),
                _ => None,
            };
            let from = days::clock(days::of(i64::from(year) - 1, 1, 1) * days::DAY);
            let near = Walk::new(&rule, start, until, from).take_while(|at| at.year() <= year + 1);
            all.extend(near.take(50));
        }
        for more in part.all("RDATE").filter_map(|p| p.whens().ok()).flatten() {
            if let When::Floating(at) = more {
                all.push(at);
            }
        }
        out.extend(
            all.into_iter()
                .map(|at| (days::seconds(at) - before, after)),
        );
    }
    out.sort_unstable();
    out
}

/// `+0130`, in seconds.
fn offset(text: &str) -> Option<i64> {
    let (sign, digits) = text.trim().split_at_checked(1)?;
    let number = |at: usize| {
        digits
            .get(at..at + 2)
            .map_or(Some(0), |d| d.parse::<i64>().ok())
    };
    let size = number(0)? * 3600 + number(2)? * 60 + number(4)?;
    match sign {
        "+" => Some(size),
        "-" => Some(-size),
        _ => None,
    }
}

fn written(offset: Offset) -> String {
    let (sign, size) = (
        if offset.seconds() < 0 { '-' } else { '+' },
        offset.seconds().abs(),
    );
    let mut out = format!("{sign}{:02}{:02}", size / 3600, size / 60 % 60);
    if size % 60 != 0 {
        out += &format!("{:02}", size % 60);
    }
    out
}

/// The rules of a zone over some years, for programs that do not know the name.
pub fn describe(name: &str, zone: &Zone, from: i16, to: i16) -> Component {
    let rules = zone.rules(zone);
    let mut out = Component::new("VTIMEZONE");
    out.properties.push(Property::new("TZID", name));
    let start = jiff::civil::date(from.clamp(1, 9990), 1, 1).at(0, 0, 0, 0);
    let first = rules.to_timestamp(start).unwrap_or(Timestamp::MIN);
    let now = rules.to_offset(first);

    // What it is like at the start.
    let abbreviation = rules.to_offset_info(first).abbreviation().to_owned();
    out.components
        .push(turn(false, start, now, now, &abbreviation, None));

    // The same change every year becomes one rule.
    type Same = (Offset, Offset, bool, String, i8, i8, jiff::civil::Time);
    let mut all: BTreeMap<String, (Same, Vec<DateTime>)> = BTreeMap::new();
    let mut before = now;
    for change in rules.following(first).take(600) {
        let clock = before.to_datetime(change.timestamp());
        if clock.year() > to {
            break;
        }
        let after = change.offset();
        let same = (
            before,
            after,
            change.dst().is_dst(),
            change.abbreviation().to_owned(),
            clock.month(),
            clock.weekday().to_monday_zero_offset(),
            clock.time(),
        );
        if before != after {
            let group = all.entry(format!("{same:?}")).or_insert((same, Vec::new()));
            group.1.push(clock);
        }
        before = after;
    }
    for ((before, after, summer, name, month, weekday, _), at) in all.into_values() {
        for (run, nth) in runs(&at) {
            let last = run[run.len() - 1];
            let rule = nth.filter(|_| run.len() > 1).map(|nth| {
                let day = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
                    [usize::from(weekday.unsigned_abs() % 7)];
                let until = match last.year() >= to - 1 {
                    true => String::new(),
                    false => {
                        let end = before.to_timestamp(last).unwrap_or(Timestamp::MAX);
                        format!(";UNTIL={}", end.strftime("%Y%m%dT%H%M%SZ"))
                    }
                };
                format!("FREQ=YEARLY;BYMONTH={month};BYDAY={nth}{day}{until}")
            });
            out.components
                .push(turn(summer, run[0], before, after, &name, rule));
        }
    }
    out
}

fn turn(
    summer: bool,
    at: DateTime,
    before: Offset,
    after: Offset,
    name: &str,
    rule: Option<String>,
) -> Component {
    let mut out = Component::new(if summer { "DAYLIGHT" } else { "STANDARD" });
    out.properties = vec![
        Property::new("DTSTART", at.strftime("%Y%m%dT%H%M%S").to_string()),
        Property::new("TZOFFSETFROM", written(before)),
        Property::new("TZOFFSETTO", written(after)),
        Property::of_text("TZNAME", name),
    ];
    out.properties
        .extend(rule.map(|rule| Property::new("RRULE", rule)));
    out
}

/// Splits changes into years in a row that all fall on, say, the last Sunday.
fn runs(all: &[DateTime]) -> Vec<(Vec<DateTime>, Option<i8>)> {
    let places = |at: &DateTime| -> BTreeSet<i8> {
        let mut out = BTreeSet::from([(at.day() - 1) / 7 + 1]);
        if at.day() + 7 > at.days_in_month() {
            out.insert(-1);
        }
        out
    };
    let mut out: Vec<(Vec<DateTime>, BTreeSet<i8>)> = Vec::new();
    for at in all {
        let mine = places(at);
        if let Some((run, common)) = out.last_mut() {
            let still: BTreeSet<i8> = common.intersection(&mine).copied().collect();
            if run[run.len() - 1].year() + 1 == at.year() && !still.is_empty() {
                run.push(*at);
                *common = still;
                continue;
            }
        }
        out.push((vec![*at], mine));
    }
    out.into_iter()
        .map(|(run, common)| (run, common.first().copied()))
        .collect()
}
