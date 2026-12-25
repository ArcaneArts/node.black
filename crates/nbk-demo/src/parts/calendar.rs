//! What is planned. Every date counts from the day the demo starts, so there is
//! always something this week and the next.

use crate::Size;
use crate::script::Script;
use crate::when::LAUNCH;
use nbk_core::Level;
use nbk_driver::{Value, json};

const LAUNCHING: &str = "/launch/dates";
const COMPANY: &str = "/company/calendar";
const WORKSHOP: &str = "/workshop/machines and glue";
const ROWS: &str = "/booking/test rows";

/// One event, as somebody would type it.
struct Event {
    /// The working day and the hour it was written down.
    written: (i32, i8),
    who: &'static str,
    at: &'static str,
    title: &'static str,
    /// The working day it is on.
    day: i32,
    /// When it starts and how long it takes. Nothing for a whole day.
    time: Option<(&'static str, &'static str)>,
    /// Place, notes, guests and so on.
    more: Value,
}

fn events() -> Vec<Event> {
    let one = |written, who, at, title, day, time, more| Event {
        written,
        who,
        at,
        title,
        day,
        time,
        more,
    };
    let all = json!(["sam", "lee", "mika", "ines", "jo"]);
    vec![
        // The launch.
        one(
            (-14, 10),
            "mika",
            LAUNCHING,
            "Launch call",
            -10,
            Some(("15:00", "PT30M")),
            json!({ "repeats": "every week", "guests": all, "place": "The long table",
                "notes": "Bring what is stuck, not what is done.", "before": [10] }),
        ),
        one(
            (-13, 11),
            "dana",
            LAUNCHING,
            "We open",
            LAUNCH,
            None,
            json!({ "notes": "Orders from 10:00. See {{ref /launch/launch brief.md}}", "color": "red",
                "links": ["{{ref /launch/launch brief.md}}"] }),
        ),
        one(
            (-13, 11),
            "dana",
            LAUNCHING,
            "Orders open",
            LAUNCH,
            Some(("10:00", "PT2H")),
            json!({ "guests": all, "place": "Office" }),
        ),
        one(
            (-13, 12),
            "sam",
            LAUNCHING,
            "Test rows start",
            8,
            None,
            json!({ "color": "teal" }),
        ),
        one(
            (-9, 12),
            "mika",
            LAUNCHING,
            "Poster to the printer",
            3,
            Some(("12:00", "PT15M")),
            json!({ "notes": "They need it before noon or it takes a day longer." }),
        ),
        one(
            (-6, 18),
            "mika",
            LAUNCHING,
            "Evening shot, if the sky is clear",
            1,
            Some(("15:30", "PT2H")),
            json!({ "guests": ["lee"], "place": "Breakwater", "status": "maybe" }),
        ),
        one(
            (-2, 17),
            "dana",
            LAUNCHING,
            "Send the letter to the 212",
            LAUNCH - 1,
            Some(("17:00", "PT30M")),
            json!({ "links": ["{{ref /launch/letter to the waiting list.md}}"] }),
        ),
        // Everybody.
        one(
            (-59, 16),
            "dana",
            COMPANY,
            "Weekly",
            -58,
            Some(("10:00", "PT45M")),
            json!({ "repeats": "every week", "guests": all, "place": "The long table" }),
        ),
        one(
            (-40, 9),
            "ines",
            COMPANY,
            "Floor gets oiled, workshop closed",
            6,
            None,
            json!({ "color": "orange" }),
        ),
        one(
            (-30, 9),
            "ines",
            COMPANY,
            "Bills",
            4,
            Some(("09:00", "PT1H")),
            json!({ "repeats": "every month" }),
        ),
        one(
            (-21, 9),
            "jo",
            COMPANY,
            "Jo at the dentist",
            1,
            Some(("08:30", "PT1H30M")),
            json!({}),
        ),
        one(
            (-8, 10),
            "ines",
            COMPANY,
            "Insurer looks at the jetty",
            5,
            Some(("11:00", "PT1H")),
            json!({ "guests": ["jo", "dana", "anna@harbor-mutual.example"], "place": "Jetty" }),
        ),
        one(
            (-3, 17),
            "dana",
            COMPANY,
            "Cake",
            0,
            Some(("15:15", "PT30M")),
            json!({ "place": "Kitchen" }),
        ),
        // Machines. Two things at once are meant to be seen here.
        one(
            (-12, 8),
            "lee",
            WORKSHOP,
            "Glue, hull 9",
            -3,
            Some(("08:00", "PT4H")),
            json!({ "guests": ["jo"] }),
        ),
        one(
            (-3, 12),
            "lee",
            WORKSHOP,
            "Hull 9, back left, again",
            1,
            Some(("08:00", "PT2H")),
            json!({}),
        ),
        one(
            (-3, 12),
            "lee",
            WORKSHOP,
            "Glue, hull 10",
            3,
            Some(("08:00", "PT4H")),
            json!({ "guests": ["jo"] }),
        ),
        one(
            (-1, 8),
            "lee",
            WORKSHOP,
            "Spruce arrives",
            2,
            Some(("10:00", "PT1H")),
            json!({ "guests": ["jo", "sam"], "notes": "Birger says before noon. 60 lengths, four people if we find four." }),
        ),
        one(
            (-1, 9),
            "mika",
            WORKSHOP,
            "Bandsaw, kit no. 1",
            3,
            Some(("10:30", "PT3H")),
            json!({}),
        ),
        // The jetty.
        one(
            (-28, 11),
            "sam",
            ROWS,
            "Test rows",
            9,
            Some(("14:00", "PT4H")),
            json!({ "repeats": "every week", "place": "Jetty, posts 1 to 3" }),
        ),
        one(
            (-2, 13),
            "jo",
            ROWS,
            "Greta and one more",
            9,
            Some(("14:00", "PT30M")),
            json!({ "notes": "Hull 6" }),
        ),
        one(
            (-2, 13),
            "jo",
            ROWS,
            "Ola",
            9,
            Some(("14:00", "PT30M")),
            json!({ "notes": "Hull 7. Has rowed before." }),
        ),
        one(
            (-1, 15),
            "jo",
            ROWS,
            "Pia, brings a dog",
            11,
            Some(("10:00", "PT30M")),
            json!({ "notes": "Hull 7" }),
        ),
        // Own ones.
        one(
            (-20, 18),
            "sam",
            "/avatars/sam/calendar",
            "Choir",
            -17,
            Some(("19:30", "PT1H30M")),
            json!({ "repeats": "every week" }),
        ),
        one(
            (-4, 18),
            "sam",
            "/avatars/sam/calendar",
            "Row with Jo",
            2,
            Some(("12:15", "PT45M")),
            json!({}),
        ),
        one(
            (-15, 18),
            "dana",
            "/avatars/dana/calendar",
            "Bank",
            2,
            Some(("14:00", "PT45M")),
            json!({ "notes": "About the 40 kits. Take the budget.", "before": [60, 1440] }),
        ),
        one(
            (-9, 18),
            "dana",
            "/avatars/dana/calendar",
            "Away",
            27,
            None,
            json!({ "private": true }),
        ),
    ]
}

pub fn write(s: &mut Script) {
    let calendars: &[(i32, &str, &str)] = match s.size {
        Size::Tiny => &[(-14, "mika", LAUNCHING)],
        Size::Normal => &[
            (-14, "mika", LAUNCHING),
            (-60, "dana", COMPANY),
            (-50, "lee", WORKSHOP),
            (-28, "sam", ROWS),
            (-20, "sam", "/avatars/sam/calendar"),
            (-15, "dana", "/avatars/dana/calendar"),
        ],
    };
    for (days, who, path) in calendars {
        s.make(s.at(*days, 9, 27), who, path, "calendar", json!({}));
    }
    if s.size == Size::Normal {
        s.share(s.at(-28, 9, 43), "sam", ROWS, "jo", Level::Write);
        s.share(s.at(-59, 15, 0), "dana", COMPANY, "jo", Level::Write);
    }
    let zone = s.when.zone();
    for (n, event) in events().into_iter().enumerate() {
        if !calendars.iter().any(|(_, _, path)| *path == event.at) {
            continue;
        }
        let mut input = event.more;
        // The tiny one does not have every file.
        if s.size == Size::Tiny && !input["links"].is_null() {
            continue;
        }
        let day = format!("{{{{iso {}}}}}", event.day);
        input["title"] = event.title.into();
        match event.time {
            Some((clock, long)) => {
                input["start"] = format!("{day}T{clock}").into();
                input["end"] = long.into();
                input["zone"] = zone.clone().into();
            }
            None => input["start"] = day.into(),
        }
        let add = json!({ "ref": event.at, "action": "add", "input": input });
        let (days, hour) = event.written;
        // A minute apart, in the order they are written here.
        let at = s.at(days, hour, 0) + n as i64 * 60_000;
        s.run(at, event.who, "call", add);
        s.keep(&format!("event {}", event.title), "/reply/id");
    }
    let answer = |at: &str, title: &str, answer: &str, note: &str| {
        let on = format!("{{{{got event {title}}}}}");
        let input = json!({ "answer": answer, "note": note });
        json!({ "ref": at, "action": "answer", "on": on, "input": input })
    };
    for (days, hour, who, says, note) in [
        (-13, 9, "sam", "yes", ""),
        (-13, 13, "ines", "yes", ""),
        (-13, 14, "jo", "maybe", "If nobody is on the jetty"),
        (-12, 8, "lee", "yes", "After the glue"),
    ] {
        s.run(
            s.at(days, hour, 45),
            who,
            "call",
            answer(LAUNCHING, "Launch call", says, note),
        );
    }
    if s.size == Size::Tiny {
        return;
    }
    s.run(
        s.at(-5, 9, 0),
        "lee",
        "call",
        answer(
            LAUNCHING,
            "Evening shot, if the sky is clear",
            "yes",
            "The hat is ready",
        ),
    );
    s.run(
        s.at(-1, 8, 31),
        "sam",
        "call",
        answer(WORKSHOP, "Spruce arrives", "yes", "With gloves"),
    );
    s.run(
        s.at(-1, 8, 32),
        "jo",
        "call",
        answer(WORKSHOP, "Spruce arrives", "yes", ""),
    );
}
