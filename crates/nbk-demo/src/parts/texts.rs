//! Everything people write: Markdown, tables as text, settings, code and logs.

use super::content;
use crate::Size;
use crate::script::Script;
use nbk_core::Level::{Read, Write};
use nbk_driver::json;
use std::fmt::Write as _;

pub fn write(s: &mut Script) {
    handbook(s);
    brief(s);
    if s.size == Size::Tiny {
        return;
    }
    company(s);
    launch(s);
    workshop(s);
    booking(s);
    office(s);
    personal(s);
}

fn handbook(s: &mut Script) {
    let at = "/handbook.md";
    s.text(s.at(-61, 10, 30), "dana", at, content!("handbook.md"));
    let safety = "\nWhat goes for the machines is in [Before you switch anything on]\
                  ({{ref /workshop/safety.md}}).\n";
    if s.size == Size::Tiny {
        return;
    }
    s.edit(
        s.at(-55, 9, 10),
        "sam",
        at,
        "## The boathouse\n",
        "## Weather\n\nWe stop at wind force 5. Below that it is up to whoever is on the jetty.\n\n\
         - Look at the flag, then at the forecast. If they disagree, believe the flag.\n\n\
         ## The boathouse\n",
    );
    s.append(s.at(-48, 7, 40), "lee", at, safety);
    s.edit(
        s.at(-33, 13, 18),
        "dana",
        at,
        "stays at 14 degrees when nobody is in. Epoxy does not like less.",
        "stays at 14 degrees when nobody is in, also over the holidays. Epoxy does not like less.",
    );
    s.edit(
        s.at(-26, 10, 5),
        "ines",
        at,
        "what you need below 60",
        "what you need below 75",
    );
    s.edit(
        s.at(-17, 15, 30),
        "sam",
        at,
        "- Life jackets on, also in July, also for five minutes.\n",
        "- Life jackets on, also in July, also for five minutes.\n\
         - Hull 5 stays on its stand. It has the wrong oarlocks.\n",
    );
    s.edit(
        s.at(-5, 9, 50),
        "dana",
        at,
        "## Money\n",
        "- The horn on the breakwater means fog. If you hear it, nobody rows. \
         [This is how it sounds]({{ref /company/foghorn.wav}}).\n\n## Money\n",
    );
}

/// The one file that has seen the most.
fn brief(s: &mut Script) {
    let at = "/launch/launch brief.md";
    s.text(
        s.at(-30, 9, 30),
        "dana",
        at,
        content!("launch/launch brief.md"),
    );
    if s.size == Size::Tiny {
        return;
    }
    s.edit(
        s.at(-27, 14, 12),
        "sam",
        at,
        "## What has to be ready\n",
        "## Who it is for\n\nPeople who would like a boat and have no room for one. About half of \
         those who wrote to us live in a flat.\n\n## What has to be ready\n",
    );
    s.edit(
        s.at(-24, 8, 26),
        "lee",
        at,
        "- Twelve finished boats, or at least twelve we can promise a date for\n",
        "- Twelve finished boats, or at least twelve we can promise a date for. Eight are \
         realistic, the other four in May\n",
    );
    s.edit(
        s.at(-20, 11, 5),
        "sam",
        at,
        "- The booking service, so",
        "- The [booking service]({{ref /booking/how it works.md}}), so",
    );
    s.edit(
        s.at(-15, 10, 40),
        "claude",
        at,
        "About half of those who wrote to us",
        "64 of the 117 who wrote to us",
    );
    s.edit(
        s.at(-12, 17, 5),
        "dana",
        at,
        "We start selling the Plover in January. This page",
        "Orders for the Plover open on {{day launch}}, {{date launch}}, at ten. This page",
    );
    s.edit(
        s.at(-9, 9, 35),
        "mika",
        at,
        "- Pictures that were taken here\n",
        "- Pictures that were taken here. Noor does it, the list is in \
         [Shots we need]({{ref /launch/shot list.md}})\n- A manual that somebody else than Lee \
         understands\n",
    );
    // Claude gets a price wrong, and Dana takes the change back. Both stay in
    // the history. The text goes on without it.
    s.wrong_edit(
        s.at(-6, 10, 18),
        "claude",
        at,
        "## What can wait\n",
        "## What it costs\n\nThe finished boat is 4,690, the kit 1,650.\n\n## What can wait\n",
        "price in the brief",
    );
    let back = json!({ "changes": ["{{got price in the brief}}"] });
    s.run(s.at(-6, 10, 51), "dana", "undo", back);
    s.edit(
        s.at(-2, 11, 0),
        "dana",
        at,
        "Light enough that two people carry it down to the water without swearing.",
        "It weighs 39 kg, so two people carry it down to the water without swearing.",
    );
    s.append(
        s.ago(38),
        "claude",
        at,
        "\n## Open questions\n\n1. Who answers the phone on the first Saturday? Everybody is \
         listed as away.\n2. The insurer has the depth at the jetty since {{day -3}}. Is that \
         enough for the test rows, or do they answer first?\n3. The letter says that the next \
         boats are ready in May. The website says spring.\n",
    );
}

fn company(s: &mut Script) {
    let at = "/company/who does what.md";
    s.text(
        s.at(-60, 11, 0),
        "dana",
        at,
        content!("company/who does what.md"),
    );
    s.append(
        s.at(-20, 10, 20),
        "sam",
        at,
        "| Claude | The booking service, numbers, texts. It is an AI, and it says so |\n",
    );
    s.append(
        s.at(-14, 11, 40),
        "mika",
        at,
        "\nNoor takes the pictures for the launch. Not one of us, so please ask before you plan \
         something with that day.\n",
    );
    s.text(
        s.at(-40, 9, 30),
        "ines",
        "/company/closing days.md",
        content!("company/closing days.md"),
    );
    for (days, minute, who, text) in [
        (-13, 10, "ines", content!("company/weekly 1.md")),
        (-8, 25, "mika", content!("company/weekly 2.md")),
        (-3, 5, "dana", content!("company/weekly 3.md")),
    ] {
        // Dates in a name are filled in as well.
        let name = format!("/company/weekly/{{{{iso {days}}}}}.md");
        s.text(s.at(days, 10, minute), who, &name, text);
    }
    // Whoever takes the notes starts from this. What is in double braces is for
    // the Notes app to fill in.
    s.text(
        s.at(-13, 10, 55),
        "ines",
        "/company/weekly/templates/weekly.md",
        content!("company/template weekly.md"),
    );
}

fn launch(s: &mut Script) {
    let at = "/launch/questions people ask.md";
    s.text(
        s.at(-14, 14, 0),
        "jo",
        at,
        content!("launch/questions people ask.md"),
    );
    s.edit(
        s.at(-11, 9, 20),
        "lee",
        at,
        "Yes, upside down on a roof rack. Lee has done it with a small one.",
        "Yes, upside down on a roof rack, tied at four points and not two. I have done it with \
         a small one.",
    );
    s.append(
        s.at(-4, 15, 45),
        "jo",
        at,
        "\n**Do the oars come with it?**\nWith the finished boat, yes. For the kit they are 140 \
         a pair.\n",
    );

    let at = "/launch/website text.md";
    s.text(
        s.at(-13, 11, 15),
        "mika",
        at,
        content!("launch/website text.md"),
    );
    s.edit(
        s.at(-8, 13, 30),
        "claude",
        at,
        "You pick it up here or we bring it.",
        "You pick it up here, or we bring it for 120 if you live within 100 km.",
    );
    s.edit(
        s.at(-7, 9, 0),
        "mika",
        at,
        "and sits low enough that you can trail a hand in the water",
        "and sits so low that you can trail a hand in the water",
    );

    let at = "/launch/letter to the waiting list.md";
    s.text(
        s.at(-2, 16, 20),
        "dana",
        at,
        content!("launch/letter to the waiting list.md"),
    );
    s.edit(
        s.ago(97),
        "claude",
        at,
        "There are twelve finished boats and forty kits. If",
        "There are twelve finished boats and forty kits. A kit has every part cut and numbered, \
         and takes four to six weekends. If",
    );
    s.edit(
        s.ago(96),
        "claude",
        at,
        "Orders open tomorrow, {{day launch}}, at ten in the morning.",
        "Orders open tomorrow, {{day launch}}, at 10:00.",
    );

    let at = "/launch/price list.csv";
    s.text(
        s.at(-11, 14, 50),
        "ines",
        at,
        content!("launch/price list.csv"),
    );
    s.edit(
        s.at(-8, 13, 20),
        "ines",
        at,
        "up to 100 km\",110",
        "up to 100 km\",120",
    );
    s.text(
        s.at(-10, 9, 0),
        "mika",
        "/launch/press note.md",
        content!("launch/press note.md"),
    );
    s.text(
        s.at(-13, 14, 5),
        "mika",
        "/launch/shot list.md",
        content!("launch/shot list.md"),
    );
    s.text(
        s.at(-3, 9, 0),
        "claude",
        "/launch/waiting list by week.csv",
        content!("launch/waiting list by week.csv"),
    );
    s.text(
        s.at(-3, 9, 40),
        "claude",
        "/launch/how many kits.ipynb",
        content!("launch/numbers.ipynb"),
    );
    s.text(
        s.at(-9, 11, 15),
        "mika",
        "/launch/poster.svg",
        content!("launch/poster 1.svg"),
    );
    let better = json!({ "ref": "/launch/poster.svg", "text": content!("launch/poster 2.svg") });
    s.run(s.at(-4, 13, 0), "mika", "write", better);
    s.text(
        s.at(-2, 14, 0),
        "sam",
        "/launch/announcement.html",
        content!("launch/announcement.html"),
    );
}

fn workshop(s: &mut Script) {
    s.text(
        s.at(-58, 7, 30),
        "lee",
        "/workshop/safety.md",
        content!("workshop/safety.md"),
    );
    let at = "/workshop/stock.csv";
    s.text(s.at(-45, 7, 45), "lee", at, content!("workshop/stock.csv"));
    s.edit(s.at(-20, 7, 50), "lee", at, "mm\",31,48", "mm\",22,48");
    s.edit(
        s.at(-9, 16, 40),
        "mika",
        at,
        "\"Oil, 1 l\",11",
        "\"Oil, 1 l\",9",
    );
    // With the AI on the tablet.
    s.edit(
        s.at(-7, 8, 10),
        "lee's ai",
        at,
        "4 x 25\",820",
        "4 x 25\",640",
    );
    s.edit(
        s.at(-7, 8, 11),
        "lee's ai",
        at,
        "\"Sandpaper, 120\",40",
        "\"Sandpaper, 120\",28",
    );
    s.edit(
        s.at(-1, 8, 12),
        "lee",
        at,
        "\"for rails and oars\"",
        "\"for rails and oars. 60 come on {{day 2}}\"",
    );

    let at = "/workshop/building manual.md";
    s.text(
        s.at(-35, 13, 0),
        "lee",
        at,
        content!("workshop/building manual.md"),
    );
    s.edit(
        s.at(-16, 10, 30),
        "mika",
        at,
        "Glue them on the flat floor, with plastic below, or you will own a floor with a plank on it.",
        "Glue them on the flat floor. **Put plastic below them**, or you will own a floor with a \
         plank on it.",
    );
    s.edit(
        s.at(-10, 14, 15),
        "jo",
        at,
        "it feels like magic.",
        "it feels like magic.\n\nIf it leans to one side, a wire is too tight. Look at the side it \
         leans to. *(Jo: this happened to me, twice.)*",
    );
    s.edit(
        s.at(-9, 17, 0),
        "lee",
        at,
        "Three thin coats, a day between them. Thin. Really.",
        "Three thin coats, a day between them. If it is shiny while wet, it was too much.",
    );
    s.text(
        s.at(-37, 9, 5),
        "lee",
        "/workshop/cutting list.csv",
        content!("workshop/cutting list.csv"),
    );
    s.text(
        s.at(-12, 7, 40),
        "lee",
        "/workshop/hull weights.tsv",
        content!("workshop/hull weights.tsv"),
    );
    s.text(
        s.at(-44, 11, 0),
        "ines",
        "/workshop/suppliers.vcf",
        content!("workshop/suppliers.vcf"),
    );
    s.text(
        s.at(-31, 16, 30),
        "lee",
        "/workshop/steam box.yaml",
        content!("workshop/steam box.yaml"),
    );
    s.text(
        s.at(-50, 15, 0),
        "mika",
        "/workshop/lines.svg",
        content!("workshop/lines.svg"),
    );
    s.text(
        s.at(-21, 15, 0),
        "mika",
        "/workshop/offsets.json",
        content!("workshop/offsets.json"),
    );
    s.text(
        s.at(-21, 15, 4),
        "mika",
        "/workshop/from 6 to 7.diff",
        content!("workshop/from 6 to 7.diff"),
    );
    let log = humidity(s);
    s.text(s.at(-1, 7, 5), "lee", "/workshop/humidity.log", &log);
}

/// What the sensor in the workshop wrote on three days.
fn humidity(s: &Script) -> String {
    let mut out = String::new();
    for (n, days) in [-4, -3, -2].into_iter().enumerate() {
        for step in 0..56_u32 {
            let minute = step * 15;
            let (hour, minute) = (6 + minute / 60, minute % 60);
            let wave = f64::from(step) / 9.0 + n as f64;
            let (wet, warm) = (52.0 + wave.sin() * 6.0, 14.0 + (wave / 2.0).cos() * 0.9);
            let _ = write!(
                out,
                "{} {hour:02}:{minute:02}:00 INFO  humidity={wet:.1} temperature={warm:.1}",
                s.when.work(days)
            );
            out.push('\n');
            if n == 1 && step == 23 {
                let _ = writeln!(
                    out,
                    "{} {hour:02}:{minute:02}:07 WARN  probe \"back\" did not answer, trying again",
                    s.when.work(days)
                );
            }
        }
    }
    out
}

fn booking(s: &mut Script) {
    let at = "/booking/how it works.md";
    s.text(
        s.at(-28, 10, 5),
        "sam",
        at,
        content!("booking/how it works.md"),
    );
    s.append(
        s.at(-17, 9, 10),
        "sam",
        at,
        "\n## Why it is like this\n\n\
         - [One row in the table for each slot and boat]({{ref /booking/001 one row per slot.md}})\n\
         - [No accounts]({{ref /booking/002 no accounts.md}})\n\
         - [The wind decides once]({{ref /booking/003 wind decides at seven.md}})\n",
    );
    s.edit(
        s.at(-4, 11, 50),
        "claude",
        at,
        "2. They leave their name. The slot is theirs.",
        "2. They leave their name. The hold is checked again in the same step, and then the slot \
         is theirs.",
    );
    for (days, name, text) in [
        (
            -39,
            "001 one row per slot.md",
            content!("booking/001 one row per slot.md"),
        ),
        (
            -31,
            "002 no accounts.md",
            content!("booking/002 no accounts.md"),
        ),
        (
            -18,
            "003 wind decides at seven.md",
            content!("booking/003 wind decides at seven.md"),
        ),
    ] {
        s.text(s.at(days, 11, 20), "sam", &format!("/booking/{name}"), text);
    }
    let at = "/booking/settings.toml";
    s.text(
        s.at(-28, 9, 50),
        "sam",
        at,
        content!("booking/settings.toml"),
    );
    s.edit(
        s.at(-18, 11, 30),
        "sam",
        at,
        "close_above = 5 ",
        "close_above = 5.5 ",
    );
    let at = "/booking/opening hours.yaml";
    s.text(
        s.at(-28, 9, 55),
        "sam",
        at,
        content!("booking/opening hours.yaml"),
    );
    // The rest of the folder is closed to changes from Jo by now.
    s.share(s.at(-22, 18, 30), "sam", at, "jo", Write);
    s.edit(
        s.at(-10, 16, 0),
        "jo",
        at,
        "saturday:  [\"09:00\", \"13:00\"]",
        "saturday:  [\"10:00\", \"14:00\"]",
    );
    s.text(
        s.at(-25, 13, 0),
        "sam",
        "/booking/sample bookings.json",
        content!("booking/sample bookings.json"),
    );
    let day = s.when.work(-1);
    // A night in which the weather station did not answer for a while.
    let night: String = (0..240)
        .map(|n| match (n / 60, n % 60, n * 7919 % 97) {
            (hour @ 2, minute, _) => format!(
                "{day} 0{hour}:{minute:02}:20 WARN  weather: no answer from the station at the breakwater, trying again\n"
            ),
            (3, 0, _) => format!(
                "{day} 03:00:20 ERROR weather: gave up on the station at the breakwater\n\
                 thread 'weather' panicked at src/weather.rs:88:14:\n   \
                 0: booking::weather::ask\n             at ./src/weather.rs:88:14\n   \
                 1: booking::jobs::run\n             at ./src/jobs.rs:41:9\n"
            ),
            (hour, minute, took) => format!(
                "{day} 0{hour}:{minute:02}:07 INFO  booking: GET /slots answered in {took} ms\n"
            ),
        })
        .collect();
    let log = format!(
        "{night}{day} 05:12:41 INFO  letters: 0 to send\n\
         {day} 06:58:03 WARN  weather: station breakwater answered after 31.2 s\n\
         {day} 07:00:00 INFO  weather: force 3, the day is on\n\
         {day} 08:14:26 ERROR booking: connection lost while reading the name slot=trial-04 hull=7\n\
         {day} 08:14:27 INFO  booking: hold given back slot=trial-04 hull=7\n\
         {day} 08:31:55 ERROR booking: connection lost while reading the name slot=trial-05 hull=6\n\
         {day} 08:31:55 INFO  booking: hold given back slot=trial-05 hull=6\n"
    );
    s.text(s.at(-1, 8, 58), "claude", "/booking/errors.log", &log);
}

fn office(s: &mut Script) {
    s.text(
        s.at(-29, 16, 10),
        "ines",
        "/legal/the name Plover.md",
        content!("legal/the name Plover.md"),
    );
    let at = "/money/what a boat costs.md";
    s.text(
        s.at(-34, 10, 40),
        "ines",
        at,
        content!("money/what a boat costs.md"),
    );
    s.edit(
        s.at(-8, 15, 0),
        "ines",
        at,
        "| Oarlocks and oars | 171 | 0 |",
        "| Oarlocks and oars | 171 | no oars |",
    );
}

/// Own folders are nobody else's business, but people do share a page.
fn personal(s: &mut Script) {
    for (days, who, name, text) in [
        (-15, "dana", "spring.md", content!("users/dana spring.md")),
        (
            -9,
            "sam",
            "journal/{{iso -9}}.md",
            content!("users/sam day 1.md"),
        ),
        (
            -5,
            "sam",
            "journal/{{iso -5}}.md",
            content!("users/sam day 2.md"),
        ),
        (
            -2,
            "sam",
            "journal/{{iso -2}}.md",
            content!("users/sam day 3.md"),
        ),
        (
            -10,
            "sam",
            "templates/day.md",
            content!("users/sam template day.md"),
        ),
        (
            -19,
            "sam",
            "what Claude may do.md",
            content!("users/sam claude.md"),
        ),
        (-6, "lee", "yard.txt", content!("users/lee yard.txt")),
        (
            -32,
            "lee",
            "drawings/oars.svg",
            content!("users/lee oars.svg"),
        ),
        (-16, "jo", "answers.md", content!("users/jo answers.md")),
        (
            -6,
            "noor",
            "Tidewater pictures.md",
            content!("users/noor.md"),
        ),
        (-6, "claude", "notes.md", content!("users/claude notes.md")),
    ] {
        s.text(
            s.at(days, 17, 0),
            who,
            &format!("/avatars/{who}/{name}"),
            text,
        );
    }
    s.share(s.at(-15, 9, 0), "jo", "/avatars/jo/answers.md", "sam", Read);
}
