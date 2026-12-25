//! Sentences people type, and what they should become.

use crate::rule::Rule;
use crate::words::{Understood, describe, repeats, understood};
use crate::zones::Zones;

/// Thursday, a day before Christmas, ten in the morning.
const NOW: &str = "2026-12-24T10:00:00";

fn read(text: &str, zone: &str) -> Understood {
    read_with(text, zone, false)
}

/// `whole` is a clock with 24 hours.
fn read_with(text: &str, zone: &str, whole: bool) -> Understood {
    let zones = Zones::default();
    understood(
        text,
        NOW.parse().unwrap(),
        &zones.get(zone).unwrap(),
        &zones,
        whole,
    )
    .unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn short(found: &Understood) -> String {
    let mut fields = nbk_driver::Fields::new();
    found.timing.write(&mut fields);
    let text = |field: &str| {
        fields
            .get(field)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let (from, to) = if found.timing.is_days() {
        (text("start"), text("end"))
    } else {
        (text("from"), text("to"))
    };
    let brief = |text: String| text.strip_suffix(":00").map_or(text.clone(), str::to_owned);
    let mut out = format!("{} | {} {}", found.title, brief(from), brief(to));
    for (name, value) in [("in", &found.place), ("url", &found.url)] {
        out += &value
            .as_ref()
            .map(|v| format!(" | {name} {v}"))
            .unwrap_or_default();
    }
    out += &found
        .rule
        .as_ref()
        .map(|r| format!(" | {r}"))
        .unwrap_or_default();
    for (name, all) in [("with", &found.people), ("ask", &found.guests)] {
        if !all.is_empty() {
            out += &format!(" | {name} {}", all.join("+"));
        }
    }
    if !found.before.is_empty() {
        out += &format!(" | remind {:?}", found.before);
    }
    out
}

#[test]
fn sentences() {
    let wrong: Vec<_> = [
        ("lunch with Dana friday 12:30 at the harbor", "Lunch with Dana | 2026-12-25T12:30 2026-12-25T13:30 | in The harbor | with Dana"),
        ("Standup every weekday 9:15 for 15 min", "Standup | 2026-12-25T09:15 2026-12-25T09:30 | FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"),
        ("Board meeting dec 28 3-4pm", "Board meeting | 2026-12-28T15:00 2026-12-28T16:00"),
        ("Board meeting dec 28 11-1pm", "Board meeting | 2026-12-28T11:00 2026-12-28T13:00"),
        ("dinner tonight", "Dinner | 2026-12-24T19:00 2026-12-24T20:00"),
        ("dinner tonight at 8 in Rotterdam", "Dinner | 2026-12-24T20:00 2026-12-24T21:00 | in Rotterdam"),
        ("Call mom in 2 hours", "Call mom | 2026-12-24T12:00 2026-12-24T13:00"),
        ("Holiday from dec 27 to jan 2", "Holiday | 2026-12-27 2027-01-02"),
        ("Team offsite 24-26 january", "Team offsite | 2027-01-24 2027-01-26"),
        ("Fair monday to wednesday", "Fair | 2026-12-28 2026-12-30"),
        (
            "1:1 with Lee every other tuesday at 3pm until march 1",
            "1:1 with Lee | 2026-12-29T15:00 2026-12-29T16:00 | FREQ=WEEKLY;INTERVAL=2;UNTIL=20270301T225959Z;BYDAY=TU | with Lee",
        ),
        ("Dentist 14.01.2027 10:30", "Dentist | 2027-01-14T10:30 2027-01-14T11:30"),
        ("Rent every month on the 1st", "Rent | 2027-01-01 2027-01-01 | FREQ=MONTHLY;BYMONTHDAY=1"),
        ("Book club first monday of every month 20:00", "Book club | 2027-01-04T20:00 2027-01-04T21:00 | FREQ=MONTHLY;BYDAY=1MO"),
        ("Party saturday 10pm to 2am", "Party | 2026-12-26T22:00 2026-12-27T02:00"),
        ("Buy milk", "Buy milk | 2026-12-24T11:00 2026-12-24T12:00"),
        (
            "Meeting with dana@example.com tomorrow noon remind me 1 hour before",
            "Meeting | 2026-12-25T12:00 2026-12-25T13:00 | ask dana@example.com | remind [60]",
        ),
        (
            "Yoga tuesdays and thursdays 18:00 for 6 weeks",
            "Yoga | 2026-12-24T18:00 2026-12-24T19:00 | FREQ=WEEKLY;UNTIL=20270203T225959Z;BYDAY=TU,TH",
        ),
        ("Tea at half past 3", "Tea | 2026-12-24T15:30 2026-12-24T16:30"),
        ("Tea at quarter to 1 tomorrow", "Tea | 2026-12-25T12:45 2026-12-25T13:45"),
        ("Conference all day tomorrow", "Conference | 2026-12-25 2026-12-25"),
        ("Breakfast at 9", "Breakfast | 2026-12-25T09:00 2026-12-25T10:00"),
        ("Review next friday 14:00-15:30", "Review | 2027-01-01T14:00 2027-01-01T15:30"),
        ("Birthday of Sam january 5", "Birthday of Sam | 2027-01-05 2027-01-05"),
        ("Leap party feb 29", "Leap party | 2028-02-29 2028-02-29"),
        ("Demo thursday 9am", "Demo | 2026-12-31T09:00 2026-12-31T10:00"),
        ("Demo thursday 4pm", "Demo | 2026-12-24T16:00 2026-12-24T17:00"),
        ("Read chapter 3-4", "Read chapter 3 - 4 | 2026-12-24T11:00 2026-12-24T12:00"),
        ("Call https://meet.example.com/x tomorrow 10:00", "Call | 2026-12-25T10:00 2026-12-25T11:00 | url https://meet.example.com/x"),
        ("friday 12:30", "New event | 2026-12-25T12:30 2026-12-25T13:30"),
        ("Gym daily at 7am 10 times", "Gym | 2026-12-25T07:00 2026-12-25T08:00 | FREQ=DAILY;COUNT=10"),
        ("What now? tomorrow 9am", "What now? | 2026-12-25T09:00 2026-12-25T10:00"),
    ]
    .into_iter()
    .filter_map(|(text, wanted)| {
        let got = short(&read(text, "Europe/Amsterdam"));
        (got != wanted).then(|| format!("{text}\n  wanted {wanted}\n  got    {got}"))
    })
    .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn places_have_their_own_ways() {
    let there = read("Review on 1/2 at 4", "America/New_York");
    assert_eq!(short(&there), "Review | 2027-01-02T16:00 2027-01-02T17:00");
    let here = read("Review on 1/2 at 4", "Europe/Amsterdam");
    assert_eq!(short(&here), "Review | 2027-02-01T16:00 2027-02-01T17:00");
    let call = read("Call tomorrow 9am Tokyo time", "Europe/Amsterdam");
    assert_eq!(call.timing.zone().name.as_deref(), Some("Asia/Tokyo"));
    assert_eq!(
        read("Call tomorrow 9am PST", "Europe/Amsterdam")
            .timing
            .zone()
            .name
            .as_deref(),
        Some("America/Los_Angeles")
    );
}

#[test]
fn says_what_it_took_each_word_for() {
    let text = "Lunch with Dana friday 12:30 at the harbor, every week";
    let found = read(text, "Europe/Amsterdam");
    let parts: Vec<_> = found
        .parts
        .iter()
        .map(|p| (p.what, p.text.as_str()))
        .collect();
    assert_eq!(
        parts,
        [
            ("day", "friday"),
            ("time", "12:30"),
            ("place", "at the harbor"),
            ("repeats", "every week")
        ]
    );
    for part in &found.parts {
        let there: String = text
            .chars()
            .skip(part.from)
            .take(part.to - part.from)
            .collect();
        assert_eq!(there, part.text);
    }
}

#[test]
fn nothing_people_type_breaks_it() {
    let zones = Zones::default();
    let zone = zones.get("Europe/Amsterdam").unwrap();
    let words = [
        "every",
        "other",
        "until",
        "at",
        "-",
        "3",
        "3pm",
        "12:60",
        "25:00",
        "in",
        "9999",
        "years",
        "days",
        "for",
        "é",
        "🎂",
        "31",
        "feb",
        "30",
        "to",
        "from",
        "@",
        "with",
        "and",
        "half",
        "past",
        "quarter",
        "next",
        "week",
        "99th",
        "0th",
        "1/1/1",
        "9999-12-31",
        "a",
        ",",
        "times",
        "remind",
        "before",
        ".",
        "h",
        "1h30",
        "0",
        "hours",
        "tuesday",
        "last",
        "of",
        "month",
        "friday",
    ];
    let chance = &mut super::chance::Chance::new(7);
    for _ in 0..6000 {
        let text: Vec<_> = (0..=chance.below(7)).map(|_| *chance.one(&words)).collect();
        let text = text.join(" ");
        // An error is fine for the year 12000. A crash is not.
        let _ = understood(&text, NOW.parse().unwrap(), &zone, &zones, false);
        let _ = repeats(&text, &zones);
    }
}

#[test]
fn seven_is_in_the_morning_on_a_clock_with_24_hours() {
    for (text, twelve, whole) in [
        ("Run friday 7:00", "19:00", "07:00"),
        ("Run friday 7:30-8:15", "19:30", "07:30"),
        // Nobody writes this for the evening.
        ("Run friday 07:00", "07:00", "07:00"),
        ("Run friday 7:00pm", "19:00", "19:00"),
        // Said and not read off a clock, so it is whichever is likely.
        ("Dinner friday at 7", "19:00", "19:00"),
        ("Standup friday 9:15", "09:15", "09:15"),
    ] {
        for (clock, starts) in [(false, twelve), (true, whole)] {
            let found = short(&read_with(text, "Europe/Amsterdam", clock));
            let starts = format!("2026-12-25T{starts}");
            assert!(found.contains(&format!(" {starts} ")), "{text}: {found}");
        }
    }
}

#[test]
fn rules_in_words_and_back() {
    let zones = Zones::default();
    let zone = zones.get("Europe/Amsterdam").unwrap();
    let start = "2026-12-22T09:00:00".parse().unwrap();
    for (rule, words) in [
        ("FREQ=DAILY", "Every day"),
        ("FREQ=WEEKLY", "Every week"),
        (
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE",
            "Every 2 weeks on Monday and Wednesday",
        ),
        ("FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "Every weekday"),
        (
            "FREQ=MONTHLY;BYDAY=2TU",
            "Every month on the second Tuesday",
        ),
        ("FREQ=MONTHLY;BYMONTHDAY=15", "Every month on the 15th"),
        ("FREQ=MONTHLY;BYMONTHDAY=-1", "Every month on the last day"),
        (
            "FREQ=WEEKLY;COUNT=10;BYDAY=FR",
            "Every week on Friday, 10 times",
        ),
    ] {
        let read: Rule = rule.parse().unwrap();
        assert_eq!(describe(&read, start, &zone), words);
        assert_eq!(
            repeats(words, &zones).map(|r| r.to_string()).as_deref(),
            Some(rule),
            "{words}"
        );
    }
    for (rule, words) in [
        ("FREQ=YEARLY", "Every year on 22 December"),
        ("FREQ=MONTHLY", "Every month on the 22nd"),
        (
            "FREQ=WEEKLY;UNTIL=20270104T225959Z",
            "Every week, until 4 January 2027",
        ),
        (
            "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            "Every month on the last weekday",
        ),
        (
            "FREQ=MONTHLY;BYMONTHDAY=13;BYDAY=FR",
            "Every month on Friday, if it is the 13th",
        ),
        (
            "FREQ=YEARLY;BYMONTH=3,9;BYDAY=-1SU",
            "Every year on the last Sunday in March and September",
        ),
    ] {
        assert_eq!(describe(&rule.parse().unwrap(), start, &zone), words);
    }
    for nonsense in [
        "",
        "sometimes",
        "every blue moon",
        "every tuesday at the harbor",
    ] {
        assert_eq!(repeats(nonsense, &zones), None, "{nonsense}");
    }
}
