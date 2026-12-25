//! Lists of what has to be done, what is broken and who is out there.

use crate::Size;
use crate::script::Script;
use crate::when::LAUNCH;
use nbk_core::Level;
use nbk_driver::{Value, json};

const TASKS: &str = "/launch/tasks";
const BUGS: &str = "/booking/bugs";
const OUTSIDE: &str = "/company/people outside";
const HULLS: &str = "/workshop/hulls";

fn call(at: &str, action: &str, on: Value, input: Value) -> Value {
    json!({ "ref": at, "action": action, "on": on, "input": input })
}

/// A row that was added, by the name others use for it here.
fn row(name: &str) -> String {
    format!("{{{{got row {name}}}}}")
}

pub fn write(s: &mut Script) {
    s.make(
        s.at(-14, 9, 28),
        "mika",
        TASKS,
        "table",
        json!({ "template": "tasks" }),
    );
    tasks(s);
    if s.size == Size::Tiny {
        return;
    }
    s.make(
        s.at(-28, 9, 41),
        "sam",
        BUGS,
        "table",
        json!({ "template": "bugs" }),
    );
    // Jo finds most of them, and only reads the rest of that folder.
    s.share(s.at(-28, 9, 42), "sam", BUGS, "jo", Level::Write);
    bugs(s);
    s.make(
        s.at(-43, 10, 0),
        "ines",
        OUTSIDE,
        "table",
        json!({ "template": "contacts" }),
    );
    outside(s);
    s.make(
        s.at(-41, 7, 30),
        "lee",
        HULLS,
        "table",
        json!({ "template": "empty" }),
    );
    hulls(s);
}

struct Task {
    /// When it was written down, and by whom.
    written: (i32, i8),
    by: &'static str,
    name: &'static str,
    title: &'static str,
    who: &'static [&'static str],
    /// The working day it is due.
    due: i32,
    priority: &'static str,
    /// Text, links, and what it is part of or waits for.
    more: Value,
    /// When somebody started, and when it was done.
    started: Option<(i32, i8, &'static str)>,
    done: Option<(i32, i8, &'static str)>,
}

fn tasks(s: &mut Script) {
    let task = |written, by, name, title, who, due, priority, more, started, done| Task {
        written,
        by,
        name,
        title,
        who,
        due,
        priority,
        more,
        started,
        done,
    };
    let all = [
        task(
            (-14, 10),
            "mika",
            "photos",
            "Pictures for the website",
            &["mika"],
            2,
            "High",
            json!({ "text": "Six shots, see the list. The evening one is missing.", "links": ["{{ref /launch/shot list.md}}"] }),
            Some((-7, 8, "mika")),
            None,
        ),
        task(
            (-14, 10),
            "mika",
            "evening",
            "Evening shot from the breakwater",
            &["mika", "lee"],
            1,
            "High",
            json!({ "parent": row("photos") }),
            None,
            None,
        ),
        task(
            (-14, 10),
            "mika",
            "fog",
            "Boat at the jetty, early",
            &["mika"],
            -7,
            "Normal",
            json!({ "parent": row("photos") }),
            None,
            Some((-7, 11, "mika")),
        ),
        task(
            (-13, 10),
            "dana",
            "service",
            "Test rows can be booked",
            &["sam"],
            7,
            "Urgent",
            json!({ "text": "One day before we said we would. So that I can sleep." }),
            Some((-12, 9, "sam")),
            None,
        ),
        task(
            (-13, 11),
            "dana",
            "letter",
            "Letter to the waiting list",
            &["dana"],
            LAUNCH - 1,
            "Normal",
            json!({ "links": ["{{ref /launch/letter to the waiting list.md}}"] }),
            Some((-2, 16, "dana")),
            None,
        ),
        task(
            (-13, 12),
            "ines",
            "prices",
            "Prices, final",
            &["ines"],
            -11,
            "High",
            json!({ "links": ["{{ref /launch/price list.csv}}"] }),
            None,
            Some((-11, 15, "ines")),
        ),
        task(
            (-12, 9),
            "mika",
            "poster",
            "Poster to the printer",
            &["mika"],
            3,
            "High",
            json!({}),
            Some((-9, 11, "mika")),
            None,
        ),
        task(
            (-12, 10),
            "jo",
            "phone",
            "Who answers the phone on Saturdays?",
            &["dana"],
            -3,
            "Normal",
            json!({}),
            None,
            Some((-3, 11, "dana")),
        ),
        task(
            (-10, 9),
            "lee",
            "boats",
            "Twelve boats we can promise",
            &["lee"],
            LAUNCH - 1,
            "Urgent",
            json!({ "text": "Eight are realistic. The other four in May, and the letter says so." }),
            Some((-10, 10, "lee")),
            None,
        ),
        task(
            (-10, 9),
            "lee",
            "spruce",
            "Spruce in the yard",
            &["lee"],
            2,
            "Urgent",
            json!({}),
            None,
            None,
        ),
        task(
            (-9, 16),
            "jo",
            "manual",
            "Manual that somebody else than Lee understands",
            &["jo", "mika"],
            4,
            "Normal",
            json!({ "text": "I build a small one with it and write down where I get stuck.", "links": ["{{ref /workshop/building manual.md}}"] }),
            Some((-6, 9, "jo")),
            None,
        ),
        task(
            (-8, 11),
            "ines",
            "insurer",
            "Insurer says yes to test rows",
            &["ines", "jo"],
            5,
            "Urgent",
            json!({ "text": "She comes to look at the jetty herself." }),
            Some((-3, 12, "jo")),
            None,
        ),
        task(
            (-6, 9),
            "dana",
            "newsletter",
            "A page in the Slipway Letter",
            &["dana"],
            -1,
            "Normal",
            json!({}),
            None,
            None,
        ),
        task(
            (-3, 11),
            "claude",
            "kits",
            "Say how many kits to cut",
            &["dana"],
            1,
            "Normal",
            json!({ "text": "38 by my count, so 40. It could be ten more or fewer.", "links": ["{{ref /launch/how many kits.ipynb}}"] }),
            None,
            None,
        ),
        task(
            (-2, 17),
            "sam",
            "row link",
            "Address in the letter leads somewhere",
            &["sam"],
            8,
            "Low",
            json!({ "blocked_by": [row("service")] }),
            None,
            None,
        ),
    ];
    for task in all {
        let links = |more: &Value| !more["links"].is_null();
        if s.size == Size::Tiny && (links(&task.more) || task.written.0 < -13) {
            continue;
        }
        let who: Vec<_> = task
            .who
            .iter()
            .map(|who| format!("{{{{user {who}}}}}"))
            .collect();
        let mut input = task.more;
        // Written down first, and linked once somebody works on it, because the
        // file is often not there before.
        let mut links = Value::Null;
        if task.started.is_some() || task.done.is_some() {
            links = input["links"].take();
        }
        if let Some(fields) = input.as_object_mut() {
            fields.retain(|_, value| !value.is_null());
        }
        input["title"] = task.title.into();
        input["who"] = who.into();
        input["due"] = format!("{{{{iso {}}}}}", task.due).into();
        input["priority"] = task.priority.into();
        let at = s.at(task.written.0, task.written.1, 20);
        s.run(at, task.by, "call", call(TASKS, "add", Value::Null, input));
        s.keep(&format!("row {}", task.name), "/reply/id");
        for (change, status) in [(task.started, "Doing"), (task.done, "Done")] {
            let Some((days, hour, who)) = change else {
                continue;
            };
            let mut set = json!({ "status": status });
            if !links.is_null() {
                set["links"] = links.take();
            }
            let set = call(TASKS, "set", json!(row(task.name)), set);
            s.run(s.at(days, hour, 50), who, "call", set);
        }
    }
}

fn bugs(s: &mut Script) {
    for (days, hour, who, name, title, input) in [
        (
            -28,
            10,
            "jo",
            "hours",
            "Change of hours shows up only after a restart",
            json!({ "severity": "Minor", "status": "Fixed", "who": ["{{user sam}}"], "found_in": "first" }),
        ),
        (
            -20,
            14,
            "lee",
            "wind",
            "Wind is 0 when the station says nothing",
            json!({ "severity": "Major", "status": "Fixed", "who": ["{{user claude}}"] }),
        ),
        (
            -12,
            15,
            "mika",
            "phone",
            "Times are cut off on a small phone",
            json!({ "severity": "Cosmetic", "status": "In progress", "who": ["{{user sam}}"] }),
        ),
        (
            -5,
            15,
            "jo",
            "same",
            "Two people get the same boat",
            json!({ "severity": "Critical", "status": "Confirmed", "who": ["{{user claude}}"],
                "text": "Lee and I both have hull 7 at two o'clock.\n\n1. Pick a time and wait eleven minutes on the page with the name\n2. Somebody else picks the same time\n3. Both write their names" }),
        ),
        (
            -2,
            11,
            "jo",
            "back",
            "Going back in the browser holds a second slot",
            json!({ "severity": "Major", "status": "New", "text": "After that nobody can take either of them for ten minutes." }),
        ),
        (
            -1,
            9,
            "claude",
            "slow",
            "Station answers after 31 seconds, the page waits as long",
            json!({ "severity": "Minor", "status": "Confirmed", "who": ["{{user sam}}"] }),
        ),
    ] {
        let mut input = input;
        input["title"] = title.into();
        s.run(
            s.at(days, hour, 24),
            who,
            "call",
            call(BUGS, "add", Value::Null, input),
        );
        s.keep(&format!("row bug {name}"), "/reply/id");
    }
    let fixed = json!({ "status": "Fixed" });
    s.run(
        s.at(-4, 11, 42),
        "sam",
        "call",
        call(BUGS, "set", json!(row("bug same")), fixed),
    );
}

fn outside(s: &mut Script) {
    for tag in ["Wood", "Metal", "Office", "Press", "Neighbors", "Kit"] {
        let add = call(OUTSIDE, "add_option", json!("tags"), json!({ "name": tag }));
        s.run(s.at(-43, 10, 2), "ines", "call", add);
    }
    let people = json!([
        { "title": "Birger", "organization": "Aldersund Timber", "role": "Knows every plank", "email": "orders@aldersund.example", "phone": "+00 555 0142", "tags": ["Wood"], "last_contact": "{{iso -1}}" },
        { "title": "Marit Kell", "organization": "Kell and Daughters", "role": "Runs the foundry", "email": "hello@kell.example", "phone": "+00 555 0119", "tags": ["Metal"], "last_contact": "{{iso -3}}" },
        { "title": "Anna Roos", "organization": "Harbor Mutual", "role": "Insurance", "email": "anna@harbor-mutual.example", "tags": ["Office"], "last_contact": "{{iso -3}}" },
        { "title": "Tomas Reiter", "organization": "Slipway Letter", "role": "Writes about boats", "email": "tomas@slipway-letter.example", "tags": ["Press"], "last_contact": "{{iso -5}}" },
        { "title": "Olav", "organization": "The yard across the water", "role": "Lends us clamps", "phone": "+00 555 0168", "tags": ["Neighbors"], "last_contact": "{{iso -21}}" },
        { "title": "Pia Verbeek", "organization": "Harbor school", "role": "Teaches woodwork", "email": "verbeek@harborschool.example", "tags": ["Kit"] }
    ]);
    let add = json!({ "rows": people });
    s.run(
        s.at(-1, 14, 30),
        "ines",
        "call",
        call(OUTSIDE, "add_many", Value::Null, add),
    );
    s.share(s.at(-43, 10, 5), "dana", OUTSIDE, "jo", Level::Write);
}

/// A table somebody made from nothing, with a formula and a rule.
fn hulls(s: &mut Script) {
    // The one status of a table has the ID `status`, whatever it is called.
    for (minute, field) in [
        json!({ "name": "Number", "type": "number" }),
        json!({ "name": "State", "type": "status", "options": [
            { "name": "Planks", "group": "todo" }, { "name": "Glued", "group": "doing" },
            { "name": "Oiled", "group": "doing", "color": "yellow" }, { "name": "Ready", "group": "done" },
        ] }),
        json!({ "name": "Weight", "type": "number", "digits": 1, "note": "In kilos, without oars" }),
        json!({ "name": "Goes to", "type": "text" }),
        json!({ "name": "Too heavy", "type": "formula", "formula": "if({Weight} > 40, {Weight} - 40, 0)" }),
    ]
    .into_iter()
    .enumerate()
    {
        let at = s.at(-41, 7, 31 + minute as i8);
        s.run(at, "lee", "call", call(HULLS, "add_field", Value::Null, field));
    }
    let board = json!({ "name": "Where they are", "type": "board", "group": "status" });
    s.run(
        s.at(-41, 7, 45),
        "lee",
        "call",
        call(HULLS, "add_view", Value::Null, board),
    );
    let rule = json!({
        "name": "A boat is ready", "when": "changed", "field": "status", "value": "Ready", "on": true,
        "do": [{ "tell": { "user": "{{user dana}}" }, "text": "{title} is ready" }],
    });
    s.run(
        s.at(-41, 7, 46),
        "lee",
        "call",
        call(HULLS, "add_rule", Value::Null, rule),
    );
    for (days, number, weight, state, to) in [
        (-41, 5, Some(41.5), "Ready", "Nobody. Wrong oarlocks"),
        (-38, 6, Some(40.3), "Ready", "Test rows"),
        (-8, 7, Some(39.2), "Ready", "Test rows, then the poster"),
        (-8, 8, Some(39.4), "Oiled", ""),
        (-3, 9, None, "Glued", "Bubble in the seam, back left"),
        (-3, 10, None, "Planks", ""),
        (-1, 11, None, "Planks", ""),
    ] {
        let mut input = json!({ "title": format!("Hull {number}"), "number": number, "status": "Planks", "goes_to": to });
        if let Some(weight) = weight {
            input["weight"] = weight.into();
        }
        s.run(
            s.at(days, 12, 10),
            "lee",
            "call",
            call(HULLS, "add", Value::Null, input),
        );
        s.keep(&format!("row hull {number}"), "/reply/id");
        let set = call(
            HULLS,
            "set",
            json!(row(&format!("hull {number}"))),
            json!({ "status": state }),
        );
        s.run(s.at(days, 12, 12), "lee", "call", set);
    }
}
