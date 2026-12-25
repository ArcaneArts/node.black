//! Changing this one, this and later, and all of them, compared with a calendar
//! that simply keeps a list of everything that will ever happen.

use super::chance::Chance;
use crate::days::{self, DAY};
use crate::edit::{Which, Wish};
use crate::series::{Part, Series, Window, difference};
use crate::timing::Timing;
use crate::walk::Walk;
use crate::zones::Zones;
use nbk_driver::{Change, Fields, Record, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const HOUR: i64 = 3600;

/// One line in the plain list.
#[derive(Debug, Clone)]
pub struct Line {
    /// The day it first fell on, which never changes.
    key: String,
    planned: i64,
    long: i64,
    own_time: Option<(i64, i64)>,
    title: String,
    own_title: Option<String>,
    gone: bool,
}

type Store = BTreeMap<(String, String), Record>;

pub fn part(start: &str, hours: i64, rule: &str) -> Part {
    let zones = Zones::default();
    let zone = zones.get("Europe/Amsterdam").unwrap();
    let start = crate::timing::said("start", start, &zones).unwrap();
    let timing = crate::timing::asked(start, Some(&format!("PT{hours}H")), &zone, &zones);
    Part {
        id: "ev1".into(),
        fields: json!({ "title": "Standup" }).as_object().unwrap().clone(),
        timing: timing.unwrap(),
        rule: Some(rule.parse().unwrap()),
        also: vec![],
        shift: 0,
        since: None,
    }
}

pub fn list(part: &Part) -> Vec<Line> {
    let rule = part.rule.as_ref().unwrap();
    let until = match rule.ends {
        crate::rule::Ends::Until(until) => Some(until.on_clock(&jiff::tz::TimeZone::UTC)),
        _ => None,
    };
    let all = Walk::new(rule, part.timing.start(), until, None).take(400);
    all.map(|at| Line {
        key: at.strftime("%Y%m%d").to_string(),
        planned: days::seconds(at),
        long: part.timing.length() / 1000,
        own_time: None,
        title: "Standup".into(),
        own_title: None,
        gone: false,
    })
    .collect()
}

fn load(store: &Store) -> Series {
    let of = |kind: &str| -> Vec<Record> {
        store.values().filter(|r| r.kind == kind).cloned().collect()
    };
    Series::read("ev1", &of("event"), &of("change"), &Zones::default()).unwrap()
}

/// Saves what changed, as the core does.
fn save(store: &mut Store, changes: Vec<Change>) {
    for change in changes {
        match change {
            Change::Put(r) => drop(store.insert((r.kind.clone(), r.id.clone()), r)),
            Change::Patch(r) => {
                let Some(old) = store.get_mut(&(r.kind, r.id)) else {
                    continue;
                };
                old.fields.extend(r.fields);
                old.fields.retain(|_, v| !v.is_null());
            }
            Change::Remove { kind, id } => drop(store.remove(&(kind, id))),
            Change::Contents(_) => unreachable!(),
        }
    }
}

/// What a person sees in a stretch of time: key, start, length and title.
fn seen(series: &Series, from: i64, to: i64) -> Vec<(String, i64, i64, String)> {
    let zone = Zones::default().get("Europe/Amsterdam").unwrap();
    let moment = |clock| zone.moment(days::clock(clock).unwrap());
    let window = Window {
        from: moment(from),
        to: moment(to),
        viewer: zone.clone(),
    };
    let show = |one: &crate::series::Occurrence| {
        let title = series.fields(one)["title"].as_str().unwrap().to_owned();
        let start = days::seconds(one.timing.start());
        (
            one.key.unwrap().to_string(),
            start,
            one.timing.length() / 1000,
            title,
        )
    };
    let mut all: Vec<_> = series.within(&window, 10_000).iter().map(show).collect();
    all.sort();
    all
}

fn expected(list: &[Line], from: i64, to: i64) -> Vec<(String, i64, i64, String)> {
    let lines = list.iter().filter(|l| !l.gone).map(|l| {
        let (start, long) = l.own_time.unwrap_or((l.planned, l.long));
        (
            l.key.clone(),
            start,
            long,
            l.own_title.clone().unwrap_or_else(|| l.title.clone()),
        )
    });
    let mut all: Vec<_> = lines
        .filter(|(_, start, long, _)| *start < to && start + long > from)
        .collect();
    all.sort();
    all
}

/// Does one random thing to the series and to the list, and says what.
pub fn step(
    chance: &mut Chance,
    series: &mut Series,
    list: &mut [Line],
    days_only: bool,
) -> String {
    let there: Vec<usize> = (0..list.len().min(60)).filter(|i| !list[*i].gone).collect();
    if there.is_empty() {
        return "nothing left".into();
    }
    let i = *chance.one(&there);
    let which = *chance.one(&[
        Which::One,
        Which::One,
        Which::Later,
        Which::Later,
        Which::All,
    ]);
    let range = match which {
        Which::One => i..i + 1,
        Which::Later => i..list.len(),
        Which::All => 0..list.len(),
    };
    let key = list[i].key.parse().unwrap();
    let one = series
        .target(Some(key))
        .unwrap_or_else(|e| panic!("{key} {which:?}: {e}"));
    match chance.below(if which == Which::All { 8 } else { 10 }) {
        0..4 => {
            let title = format!("Title {}", chance.below(1000));
            let wish = Wish {
                fields: fields(json!({ "title": title })),
                ..Wish::default()
            };
            series.edit(which, &one, &wish).unwrap();
            for (at, line) in list[range].iter_mut().enumerate() {
                let edited = which != Which::All && at == 0;
                match which {
                    Which::One => line.own_title = (line.title != title).then(|| title.clone()),
                    _ => {
                        line.title.clone_from(&title);
                        if edited {
                            line.own_title = None;
                        }
                    }
                }
            }
            if which == Which::All {
                list[i].own_title = None;
            }
            format!("{which:?} {key} title {title}")
        }
        4..8 => {
            let by = i64::from(chance.below(9) as i32 - 4) * DAY;
            let by = if days_only {
                by
            } else {
                by + (chance.below(9) as i64 - 4) * HOUR / 2
            };
            let long = *chance.one(&[one.planned.length() / 1000, HOUR, 26 * HOUR]);
            let start = days::clock(list[i].planned + by).unwrap();
            let after = moved(&one.planned, start, long);
            let wish = Wish {
                timing: Some(after),
                ..Wish::default()
            };
            series.edit(which, &one, &wish).unwrap();
            let before = list[i].long;
            for line in &mut list[range] {
                if which == Which::One {
                    let own = (line.planned + by, long);
                    line.own_time = (own != (line.planned, line.long)).then_some(own);
                } else {
                    line.planned += by;
                    if line.long == before {
                        line.long = long;
                    }
                }
            }
            if which != Which::One {
                list[i].own_time = None;
            }
            format!("{which:?} {key} by {by} seconds, {long} long")
        }
        _ => {
            series.remove(which, &one);
            list[range].iter_mut().for_each(|line| line.gone = true);
            format!("{which:?} {key} removed")
        }
    }
}

fn moved(before: &Timing, start: jiff::civil::DateTime, long: i64) -> Timing {
    let Timing::Clock { zone, to_zone, .. } = before.at(start) else {
        panic!()
    };
    let to = zone.clock(zone.moment(start) + long * 1000);
    Timing::Clock {
        from: start,
        to,
        zone,
        to_zone,
    }
}

fn fields(value: Value) -> Fields {
    value.as_object().unwrap().clone()
}

pub const RULES: [(&str, &str); 7] = [
    ("2026-12-22T09:00", "FREQ=WEEKLY"),
    ("2026-12-22T09:00", "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU,SU"),
    ("2026-12-21T22:30", "FREQ=DAILY"),
    (
        "2026-12-21T09:00",
        "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR;COUNT=30",
    ),
    (
        "2026-12-21T09:00",
        "FREQ=DAILY;INTERVAL=3;UNTIL=20270315T080000Z",
    ),
    ("2026-12-21T01:00", "FREQ=DAILY;COUNT=25"),
    ("2026-12-21T09:00", "FREQ=WEEKLY;UNTIL=20270601"),
];

#[test]
fn the_same_as_a_plain_list() {
    let first = days::seconds("2026-12-01T00:00:00".parse().unwrap());
    for seed in 0..350 {
        let chance = &mut Chance::new(seed);
        let (start, rule) = RULES[seed as usize % RULES.len()];
        let part = part(start, 1, rule);
        let (mut list, series) = (list(&part), Series::new(part));
        let mut store = Store::new();
        save(&mut store, difference(&[], &series.records()));
        let mut did = vec![format!("{seed}: {start} {rule}")];
        for _ in 0..8 {
            let before = load(&store);
            let mut series = before.clone();
            did.push(step(chance, &mut series, &mut list, false));
            save(&mut store, difference(&before.records(), &series.records()));
            let after = load(&store);
            assert_eq!(after, series, "saving lost something\n{}", did.join("\n"));
            // A few windows, since looking at one week must not differ from
            // looking at a whole year.
            let from = first + (chance.below(80) as i64) * DAY;
            for (from, to) in [
                (first, first + 80 * DAY),
                (from, from + 7 * DAY),
                (from, from + DAY / 3),
            ] {
                assert_eq!(
                    seen(&after, from, to),
                    expected(&list, from, to),
                    "{} to {}\n{}",
                    days::clock(from).unwrap(),
                    days::clock(to).unwrap(),
                    did.join("\n")
                );
            }
        }
    }
}

#[test]
fn two_people_at_once_lose_and_double_nothing() {
    let (from, to) = ("2026-11-01T00:00:00", "2027-02-20T00:00:00");
    let clock = |text: &str| days::seconds(text.parse().unwrap());
    let (from, to) = (clock(from), clock(to));
    for seed in 0..500 {
        let chance = &mut Chance::new(seed);
        let (start, rule) = RULES[seed as usize % RULES.len()];
        let part = part(start, 1, rule);
        let (list, series) = (list(&part), Series::new(part));
        let mut store = Store::new();
        save(&mut store, difference(&[], &series.records()));
        let mut did = vec![format!("{seed}: {start} {rule}")];
        let (mut sent, mut removed) = (Vec::new(), BTreeSet::new());
        for who in ["Dana", "Lee"] {
            // Each starts from the same calendar and knows nothing of the other.
            let (mut mine, mut lines) = (series.clone(), list.clone());
            for _ in 0..=chance.below(3) {
                did.push(format!(
                    "{who}: {}",
                    step(chance, &mut mine, &mut lines, false)
                ));
            }
            sent.push(difference(&series.records(), &mine.records()));
            removed.extend(lines.into_iter().filter(|l| l.gone).map(|l| l.key));
        }
        sent.into_iter()
            .for_each(|changes| save(&mut store, changes));
        if store.values().all(|r| r.kind != "event") {
            continue;
        }
        let merged = load(&store);
        let mut keys: Vec<_> = seen(&merged, from, to)
            .into_iter()
            .map(|(key, ..)| key)
            .collect();
        let many = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), many, "one is doubled\n{}", did.join("\n"));
        for line in list
            .iter()
            .filter(|l| l.planned < to - 30 * DAY && !removed.contains(&l.key))
        {
            assert!(
                keys.contains(&line.key),
                "{} is lost\n{}",
                line.key,
                did.join("\n")
            );
        }
    }
}
