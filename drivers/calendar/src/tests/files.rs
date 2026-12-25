//! Files of other programs, and our own there and back.

use super::chance::Chance;
use super::editing::{RULES, part, step};
use crate::ics::{Sheet, read, write, write_all};
use crate::series::Series;
use crate::timing::Timing;
use crate::zones::Zones;
use nbk_driver::Value;

fn sheets(bytes: &[u8]) -> Vec<Sheet> {
    let file = nbk_formats::ics::read(bytes).unwrap();
    let found = read(&file, &Zones::default()).unwrap();
    assert!(found.left_out.is_empty(), "{:?}", found.left_out);
    found.sheets
}

fn text<'a>(sheet: &'a Sheet, field: &str) -> &'a str {
    sheet.series.parts[0]
        .fields
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Names of what is kept without being understood.
fn kept(sheet: &Sheet) -> Vec<&str> {
    let extra = sheet.series.parts[0]
        .fields
        .get("extra")
        .and_then(|e| e["properties"].as_array());
    extra
        .into_iter()
        .flatten()
        .filter_map(|p| p["name"].as_str())
        .collect()
}

fn clock(timing: &Timing) -> (String, String, String, Option<String>) {
    let Timing::Clock {
        from,
        to,
        zone,
        to_zone,
    } = timing
    else {
        panic!("whole days")
    };
    let name = |zone: &crate::zones::Zone| zone.name.clone().unwrap_or_default();
    (
        from.to_string(),
        to.to_string(),
        name(zone),
        to_zone.as_ref().map(name),
    )
}

#[test]
fn google() {
    let all = sheets(include_bytes!("../../tests/files/google.ics"));
    let [planning, christmas] = &all[..] else {
        panic!("{} events", all.len())
    };
    assert_eq!(
        (
            text(planning, "title"),
            text(planning, "place"),
            text(planning, "status")
        ),
        ("Planning", "Room 3", "sure")
    );
    assert_eq!(
        text(planning, "notes"),
        "<b>Agenda</b>\nBring notes, please"
    );
    assert_eq!(kept(planning), ["X-GOOGLE-CONFERENCE", "CREATED"]);
    let own: Vec<_> = planning
        .series
        .own
        .iter()
        .map(|(key, own)| (key.to_string(), own.gone, own.fields.get("title")))
        .collect();
    let long = Value::from("Planning, the long one");
    assert_eq!(
        own,
        [
            ("20261224".to_owned(), true, None),
            ("20261229".to_owned(), false, Some(&long))
        ]
    );
    let moved = planning
        .series
        .own
        .values()
        .nth(1)
        .unwrap()
        .timing
        .as_ref()
        .unwrap();
    assert_eq!(clock(moved).0, "2026-12-29T14:00:00");
    let answers: Vec<_> = planning
        .guests
        .iter()
        .map(|g| (g.called(), g.answer.as_deref()))
        .collect();
    assert_eq!(answers, [("Dana", Some("yes")), ("Room 3", Some("yes"))]);
    assert_eq!(planning.answers[0].1.answer.as_deref(), Some("maybe"));
    // Two whole days, each year.
    let days = &christmas.series.parts[0];
    assert!(
        matches!(&days.timing, Timing::Days { first, last } if first.day() == 25 && last.day() == 26)
    );
    assert_eq!(days.fields.get("busy"), Some(&Value::Bool(false)));
}

#[test]
fn outlook() {
    let all = sheets(include_bytes!("../../tests/files/outlook.ics"));
    let timing = clock(&all[0].series.parts[0].timing);
    // One zone by its Windows name, the other only by what it does.
    assert_eq!(
        (timing.0.as_str(), timing.2.as_str()),
        ("2027-01-12T14:00:00", "Europe/Berlin")
    );
    let there = Zones::default().get(timing.3.as_deref().unwrap()).unwrap();
    let new_york = Zones::default().get("America/New_York").unwrap();
    for day in [
        "2027-01-12",
        "2027-03-20",
        "2027-07-01",
        "2027-11-05",
        "2027-11-10",
    ] {
        let at = format!("{day}T12:00:00").parse().unwrap();
        assert_eq!(
            there.moment(at),
            new_york.moment(at),
            "{day} in {:?}",
            there.name
        );
    }
    assert_eq!(all[0].reminders, [15]);
    assert_eq!(kept(&all[0]), ["PRIORITY", "X-MICROSOFT-CDO-BUSYSTATUS"]);
}

#[test]
fn apple() {
    let all = sheets(include_bytes!("../../tests/files/apple.ics"));
    assert_eq!(text(&all[0], "place"), "De Haven\nKade 1, Rotterdam");
    assert_eq!(text(&all[0], "url"), "https://example.org/menu?a=1");
    assert_eq!(all[0].reminders, [30, 60]);
    assert!(kept(&all[0]).contains(&"X-APPLE-STRUCTURED-LOCATION"));
    let written = write(&all[0], None);
    assert!(
        written
            .replace("\r\n ", "")
            .contains(r#"X-ADDRESS="Kade 1, Rotterdam""#),
        "{written}"
    );
}

#[test]
fn what_we_write_says_what_we_read() {
    for bytes in [
        &include_bytes!("../../tests/files/google.ics")[..],
        &include_bytes!("../../tests/files/outlook.ics")[..],
        &include_bytes!("../../tests/files/apple.ics")[..],
    ] {
        let first = sheets(bytes);
        let written = write_all(&first, None, Some("Work"));
        assert_eq!(sheets(written.as_bytes()), first, "{written}");
        assert!(written.lines().all(|line| line.len() <= 75));
    }
}

/// A series as the file of one event, which can only have one part.
fn sheet(series: Series) -> Sheet {
    Sheet {
        uid: "x@nbk".into(),
        series,
        private: false,
        organizer: None,
        guests: vec![],
        answers: vec![],
        reminders: vec![],
    }
}

#[test]
fn any_series_survives_being_a_file() {
    use crate::series::Window;
    let zone = Zones::default().get("Europe/Amsterdam").unwrap();
    let moment = |text: &str| zone.moment(text.parse().unwrap());
    let window = Window {
        from: moment("2026-11-01T00:00:00"),
        to: moment("2027-04-01T00:00:00"),
        viewer: zone.clone(),
    };
    let seen = |series: &Series| {
        let mut all: Vec<_> = series
            .within(&window, 5000)
            .iter()
            .map(|one| {
                (
                    one.timing.span(&zone),
                    one.planned.span(&zone),
                    series.fields(one)["title"].clone().to_string(),
                )
            })
            .collect();
        all.sort();
        all
    };
    for seed in 0..150 {
        let chance = &mut Chance::new(seed + 1000);
        let (start, rule) = RULES[seed as usize % RULES.len()];
        let mut series = Series::new(part(start, 1, rule));
        let mut list = super::editing::list(&series.parts[0]);
        let mut did = Vec::new();
        for _ in 0..5 {
            did.push(step(chance, &mut series, &mut list, false));
        }
        for i in 0..series.parts.len() {
            let mut one = series.clone();
            one.cut(i);
            one.own.retain(|key, _| series.part_of(*key) == Some(i));
            one.parts = vec![one.parts[i].clone()];
            let written = write(&sheet(one.clone()), None);
            let back = sheets(written.as_bytes()).remove(0).series;
            assert_eq!(
                seen(&back),
                seen(&one),
                "{seed} {start} {rule}\n{}\n{written}",
                did.join("\n")
            );
        }
    }
}

#[test]
fn a_zone_in_a_file_says_the_same_as_its_name() {
    let zones = Zones::default();
    for name in [
        "Europe/Amsterdam",
        "America/New_York",
        "Australia/Lord_Howe",
        "America/Santiago",
        "Asia/Kolkata",
        "Africa/Casablanca",
    ] {
        let event = format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID={name}:20240105T090000\r\nRRULE:FREQ=DAILY;UNTIL=20270105T000000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        let written = write(&sheets(event.as_bytes())[0], None);
        // Somebody who never heard of this place.
        let unknown = written.replace(name, "Some Place");
        let found = sheets(unknown.as_bytes());
        let (there, here) = (
            found[0].series.parts[0].timing.zone(),
            zones.get(name).unwrap(),
        );
        for month in 1..=12 {
            let at = jiff::civil::date(2024, month, 20).at(12, 0, 0, 0);
            assert_eq!(
                there.moment(at),
                here.moment(at),
                "{name} in month {month} became {:?}\n{written}",
                there.name
            );
        }
    }
}

#[test]
fn a_broken_file_is_an_error_and_never_a_crash() {
    let whole = include_bytes!("../../tests/files/google.ics");
    let chance = &mut Chance::new(3);
    for _ in 0..1500 {
        let mut bytes = whole.to_vec();
        for _ in 0..=chance.below(4) {
            let at = chance.below(bytes.len());
            match chance.below(3) {
                0 => bytes[at] = *chance.one(b"\xff0:;=TZ-\n"),
                1 => drop(bytes.drain(at..(at + chance.below(60)).min(bytes.len()))),
                _ => {
                    let piece = bytes[at..(at + 40).min(bytes.len())].to_vec();
                    bytes.splice(at..at, piece);
                }
            }
        }
        if let Ok(file) = nbk_formats::ics::read(&bytes)
            && let Ok(found) = read(&file, &Zones::default())
        {
            write_all(&found.sheets, None, None);
        }
    }
}
