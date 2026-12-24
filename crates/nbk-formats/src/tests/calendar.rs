use crate::component::{Component, Property};
use crate::ics::{End, When, read, write};
use crate::{Error, Limit};
use jiff::civil::{date, datetime};

pub const WHOLE: &str = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Made up//Calendar//EN\r\n\
X-WR-CALNAME:Launch\r\n\
BEGIN:VTIMEZONE\r\n\
TZID:Europe/Amsterdam\r\n\
BEGIN:STANDARD\r\n\
DTSTART:19701025T030000\r\n\
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\r\n\
TZOFFSETFROM:+0200\r\n\
TZOFFSETTO:+0100\r\n\
END:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\n\
UID:standup@example.org\r\n\
DTSTAMP:20261201T080000Z\r\n\
DTSTART;TZID=Europe/Amsterdam:20261224T093000\r\n\
DURATION:PT15M\r\n\
RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;UNTIL=20270301T000000Z\r\n\
EXDATE;TZID=Europe/Amsterdam:20261228T093000,20261230T093000\r\n\
SUMMARY:Standup\\, with cake\\; and a very long title that has to be folded ov\r\n \
er two lines\r\n\
DESCRIPTION:First line\\nSecond line\\\\end\r\n\
CATEGORIES:Work,Food\\, drink\r\n\
ORGANIZER;CN=\"Dana; the lead\":mailto:dana@example.org\r\n\
ATTENDEE;PARTSTAT=ACCEPTED;ROLE=REQ-PARTICIPANT;CN=Lee:mailto:lee@example.org\r\n\
X-MADE-UP;X-ODD=\"a:b\",c:kept as it is\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
TRIGGER:-PT10M\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
BEGIN:VFREEBUSY\r\n\
FREEBUSY:20261224T100000Z/PT1H,20261224T140000Z/20261224T150000Z\r\n\
END:VFREEBUSY\r\n\
END:VCALENDAR\r\n";

/// Asks a file everything it can be asked.
pub fn look_at_everything(all: &[Component]) {
    for component in all {
        for p in &component.properties {
            let _ = (p.when(), p.whens(), p.periods(), p.length(), p.bytes());
            let _ = (p.text(), p.list(), p.fields(), p.parts());
        }
        look_at_everything(&component.components);
    }
}

fn event(lines: &str) -> Component {
    let file = format!("BEGIN:VEVENT\r\n{lines}\r\nEND:VEVENT\r\n");
    read(file.as_bytes()).unwrap().components.remove(0)
}

#[test]
fn reads_an_event_with_everything() {
    let found = read(WHOLE.as_bytes()).unwrap();
    assert!(
        !found.cut && found.problems.is_empty(),
        "{:?}",
        found.problems
    );
    let event = found.find("vevent").next().unwrap();
    assert_eq!(
        event.text("SUMMARY").unwrap(),
        "Standup, with cake; and a very long title that has to be folded over two lines"
    );
    assert_eq!(
        event.text("DESCRIPTION").unwrap(),
        "First line\nSecond line\\end"
    );
    assert_eq!(
        event.get("CATEGORIES").unwrap().list(),
        ["Work", "Food, drink"]
    );
    assert_eq!(
        event.get("ORGANIZER").unwrap().param("CN"),
        Some("Dana; the lead")
    );
    let odd = event.get("X-MADE-UP").unwrap();
    assert_eq!(odd.params("X-ODD").collect::<Vec<_>>(), ["a:b", "c"]);

    let zone = "Europe/Amsterdam".to_owned();
    let start = When::Zoned {
        at: datetime(2026, 12, 24, 9, 30, 0, 0),
        zone,
    };
    assert_eq!(event.get("DTSTART").unwrap().when(), Ok(start));
    assert_eq!(event.get("EXDATE").unwrap().whens().unwrap().len(), 2);
    assert_eq!(
        event
            .get("DURATION")
            .unwrap()
            .length()
            .unwrap()
            .get_minutes(),
        15
    );
    let rule = event.get("RRULE").unwrap().parts();
    assert_eq!(
        rule[2],
        ("BYDAY".to_owned(), vec!["MO".to_owned(), "WE".to_owned()])
    );
    let alarm = event.inside("VALARM").next().unwrap();
    assert_eq!(
        alarm
            .get("TRIGGER")
            .unwrap()
            .length()
            .unwrap()
            .get_minutes(),
        -10
    );
    let busy = found.find("VFREEBUSY").next().unwrap();
    let busy = busy.get("FREEBUSY").unwrap().periods().unwrap();
    assert!(matches!(busy[0].end, End::After(_)) && matches!(busy[1].end, End::At(When::Utc(_))));
}

#[test]
fn writing_what_was_read_gives_the_same_file() {
    let found = read(WHOLE.as_bytes()).unwrap();
    let written = write(&found.components);
    assert_eq!(read(written.as_bytes()).unwrap(), found);
    assert!(
        written.split("\r\n").all(|line| line.len() <= 75),
        "{written}"
    );
    // Only the place of the fold may differ.
    let flat = |text: &str| text.replace("\r\n ", "");
    assert_eq!(flat(&written), flat(WHOLE));
}

#[test]
fn text_from_a_person_cannot_add_a_property() {
    let title = "Lunch\r\nATTENDEE:mailto:lee@example.org";
    let mut event = Component::new("VEVENT");
    event.set(Property::of_text("SUMMARY", title));
    event.set(Property::new("LOCATION", title).with("CN", title));
    let again = read(write(&[event]).as_bytes())
        .unwrap()
        .components
        .remove(0);
    assert!(again.get("ATTENDEE").is_none());
    assert_eq!(
        again.text("SUMMARY").unwrap(),
        "Lunch\nATTENDEE:mailto:lee@example.org"
    );
}

#[test]
fn times_survive_being_written() {
    for when in [
        When::Day(date(2026, 12, 24)),
        When::Floating(datetime(2026, 12, 24, 12, 30, 0, 0)),
        When::Utc("2026-12-24T11:30:00Z".parse().unwrap()),
        When::Zoned {
            at: datetime(2026, 12, 24, 12, 30, 0, 0),
            zone: "Europe/Amsterdam".into(),
        },
    ] {
        let p = Property::of_when("DTSTART", &when);
        assert_eq!(p.when(), Ok(when.clone()));
        let event = Component {
            properties: vec![p],
            ..Component::new("VEVENT")
        };
        let again = read(write(&[event]).as_bytes()).unwrap();
        assert_eq!(again.components[0].get("DTSTART").unwrap().when(), Ok(when));
    }
}

#[test]
fn reads_what_programs_really_write() {
    // Bare line ends, lower case, a letter folded in half, dashes in a date.
    let file = b"begin:vcalendar\nbegin:vevent\nsummary:Caf\xc3\n \xa9 \ndtstart:2026-12-24T12:30:00Z\nend:vevent\nend:vcalendar";
    let found = read(file).unwrap();
    let lunch = found.find("VEVENT").next().unwrap();
    assert_eq!(lunch.text("SUMMARY").unwrap(), "Café ");
    assert!(matches!(
        lunch.get("DTSTART").unwrap().when(),
        Ok(When::Utc(_))
    ));
    assert_eq!(lunch.properties[0].name, "SUMMARY");

    let folder = event_text("LOCATION:C:\\Users\\sam");
    assert_eq!(
        folder, "C:\\Users\\sam",
        "a backslash that means nothing stays"
    );
    let quote = event(r#"ATTENDEE;CN="Lee:mailto:lee@example.org"#);
    assert_eq!(quote.properties[0].value, "mailto:lee@example.org");
}

fn event_text(line: &str) -> String {
    event(line).properties[0].text()
}

#[test]
fn a_long_text_with_forgotten_folds_is_kept() {
    let file = "BEGIN:VEVENT\nDESCRIPTION:one\ntwo\nthree words here\nSUMMARY:Lunch\nEND:VEVENT\n";
    let found = read(file.as_bytes()).unwrap();
    let event = &found.components[0];
    assert_eq!(
        event.text("DESCRIPTION").unwrap(),
        "one\ntwo\nthree words here"
    );
    assert_eq!(event.text("SUMMARY").unwrap(), "Lunch");
    assert_eq!(
        found.problems.iter().map(|p| p.line).collect::<Vec<_>>(),
        [3, 4]
    );
}

#[test]
fn says_when_a_file_stops_halfway() {
    let end = WHOLE.find("END:VEVENT").unwrap();
    let found = read(&WHOLE.as_bytes()[..end]).unwrap();
    assert!(found.cut);
    assert_eq!(found.find("VEVENT").count(), 1);
    // At every place: never a crash, and never a cut file that looks whole.
    for end in 0..WHOLE.len() - 2 {
        if let Ok(found) = read(&WHOLE.as_bytes()[..end]) {
            assert!(found.cut, "at {end}");
        }
    }
}

#[test]
fn refuses_other_files_and_endless_nesting() {
    let not = Err(Error::not_that("a calendar file"));
    assert_eq!(read(b""), not);
    assert_eq!(read(b"Dear Sam,\nlunch: friday\n"), not);
    assert_eq!(read(b"BEGIN:VCARD\nFN:Dana\nEND:VCARD\n"), not);
    let deep = "BEGIN:VEVENT\n".repeat(100_000);
    assert_eq!(read(deep.as_bytes()), Err(Error::too_much(Limit::Nesting)));
}

#[test]
fn refuses_times_that_do_not_exist() {
    for value in [
        "20260230",
        "20261224T250000",
        "2026",
        "",
        "tomorrow",
        "20261224T12",
        "+2026122",
    ] {
        assert!(Property::new("DTSTART", value).when().is_err(), "{value:?}");
    }
    assert!(
        Property::new("DTSTART", "20161231T235960Z").when().is_ok(),
        "a leap second"
    );
    for value in ["", "15 minutes", "P", "PT99999999999999999999H"] {
        assert!(
            Property::new("DURATION", value).length().is_err(),
            "{value:?}"
        );
    }
}

#[test]
fn a_name_cannot_change_what_a_line_means() {
    let odd = event("X-MADE-UP;X-\"ODD=\"a:b\",c:kept as it is");
    let again = read(write(std::slice::from_ref(&odd)).as_bytes()).unwrap();
    assert_eq!(again.components, [odd]);
    let sly = Property::new("NOTE:x\r\nATTENDEE", "sam").with("A:b;C", "d");
    let event = Component {
        properties: vec![sly],
        ..Component::new("VEVENT")
    };
    let written = write(&[event]);
    assert_eq!(written.lines().nth(1), Some("NOTEXATTENDEE;ABC=d:sam"));
}
