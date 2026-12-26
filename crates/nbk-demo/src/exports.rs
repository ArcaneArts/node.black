//! What Tidewater took along from the services it used before: a workspace of
//! Slack, a board of Trello, pages of Notion and a Takeout from Google, as those
//! give them out. Everybody in them is made
//! up, and none of them has an account at Tidewater. One is called Dana as well,
//! and is somebody else.
//!
//! The shape follows what the services say about their exports. No real export was
//! ever looked at.

use crate::make::art::Scene;
use crate::make::office::{Cell, docx, xlsx};
use crate::make::paper::{Block, Paper};
use crate::make::pptx::pptx;
use crate::make::zip::{zip, zip_dated};
use jiff::Timestamp;
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The name Slack gives such a file.
pub const SLACK: &str = "Tidewater Slack export Mar 3 2025 - Mar 28 2025.zip";
/// The name for the board.
pub const TRELLO: &str = "Spring boat show (Trello).json";

/// The name Notion gives such a file.
pub const NOTION: &str = "Export-5b1d0c3e-Tidewater handbook.zip";
/// The names of what Google gives: a large Takeout comes in several files.
pub const GOOGLE: [&str; 2] = [
    "takeout-20250401T080000Z-1-001.zip",
    "takeout-20250401T080000Z-1-002.zip",
];

/// Packs files into a zip, for tests that need another export than ours. The
/// names can have folders in them.
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    zip(files, date(2025, 3, 28))
}

/// The same, with a day for each file: year, month and day.
pub fn pack_dated(files: &[(&str, &[u8], [i16; 3])]) -> Vec<u8> {
    let files = files
        .iter()
        .map(|(name, bytes, [y, m, d])| (*name, *bytes, date(*y, *m as i8, *d as i8)));
    zip_dated(&files.collect::<Vec<_>>())
}

const PEOPLE: [(&str, &str, &str); 5] = [
    ("U0ROSA", "rosa", "Rosa Lindqvist"),
    ("U0TOM", "tom", "Tom Beck"),
    ("U0AMA", "ama", "Ama Mensah"),
    ("U0DANA", "dana.h", "Dana Holt"),
    ("U0PIET", "piet", "Piet de Boer"),
];

fn moment(at: &str) -> Timestamp {
    let at: DateTime = at.parse().expect("a time in the demo");
    TimeZone::UTC.to_timestamp(at).expect("a time that exists")
}

/// Slack's time stamp for a minute, such as `2025-03-04T09:12`. Two in the same
/// minute differ in `n`.
fn ts(at: &str, n: usize) -> String {
    format!("{}.{:06}", moment(at).as_second(), 100 + n * 100)
}

/// One message: when, who and what, and whatever else there is about it.
fn said(at: &str, who: &str, text: &str, more: Value) -> (String, Value) {
    let user = PEOPLE.iter().find(|(id, ..)| *id == who);
    let mut out = json!({ "type": "message", "text": text, "ts": ts(at, 0) });
    if let Some((id, short, name)) = user {
        out["user"] = (*id).into();
        out["user_profile"] = json!({ "real_name": name, "display_name": "", "name": short });
    }
    if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
        out.extend(more);
    }
    (at[..10].to_owned(), out)
}

fn liked(name: &str, by: &[&str]) -> Value {
    json!({ "name": name, "users": by, "count": by.len() })
}

/// What was said in each channel, by the name of its folder.
fn talk() -> Vec<(&'static str, Vec<(String, Value)>)> {
    let none = Value::Null;
    let file = |name: &str| {
        json!({
            "id": "F0PLAN", "name": name, "title": name, "mimetype": "application/pdf",
            "url_private": format!("https://files.example.org/{name}?t=xoxe-not-a-real-key"),
            "permalink": format!("https://tidewater.example.org/files/{name}"),
        })
    };
    let join = |at, who| {
        let text = format!("<@{who}> has joined the channel");
        said(at, who, &text, json!({ "subtype": "channel_join" }))
    };
    vec![
        (
            "general",
            vec![
                join("2025-03-03T08:00", "U0ROSA"),
                join("2025-03-03T08:01", "U0TOM"),
                said(
                    "2025-03-03T08:30",
                    "U0ROSA",
                    "Good morning :wave: This is where we talk from now on. The boat show is on *28 March*.",
                    json!({
                        "reactions": [liked("wave", &["U0TOM", "U0AMA"]), liked("tidewater", &["U0PIET"])],
                    }),
                ),
                said(
                    "2025-03-03T08:41",
                    "U0TOM",
                    "<!channel> who brings the trailer?",
                    json!({ "thread_ts": ts("2025-03-03T08:41", 0), "reply_count": 3 }),
                ),
                said(
                    "2025-03-03T08:44",
                    "U0AMA",
                    "Me. If <@U0PIET> gives me the keys",
                    json!({ "thread_ts": ts("2025-03-03T08:41", 0) }),
                ),
                said(
                    "2025-03-03T09:20",
                    "U0PIET",
                    "They hang in the shed, second hook",
                    json!({ "thread_ts": ts("2025-03-03T08:41", 0), "reactions": [liked("+1", &["U0AMA"])] }),
                ),
                said(
                    "2025-03-04T07:15",
                    "U0AMA",
                    "Got them. Trailer is ready",
                    json!({ "thread_ts": ts("2025-03-03T08:41", 0), "subtype": "thread_broadcast" }),
                ),
                said(
                    "2025-03-05T10:02",
                    "U0DANA",
                    "The stand is 4 x 3 meters. Plan is here, details in <#C0SHOW|boat-show>",
                    json!({ "files": [file("stand-plan.pdf")] }),
                ),
                said(
                    "2025-03-06T16:30",
                    "",
                    "",
                    json!({
                        "subtype": "bot_message", "bot_id": "B0TIDE", "username": "Tide table",
                        "attachments": [{ "title": "Low tide tomorrow", "title_link": "https://tides.example.org/today", "text": "06:12 and 18:40" }],
                    }),
                ),
                said(
                    "2025-03-10T11:00",
                    "U0TOM",
                    "Prices for the leaflet:\n• Plover, finished: 4,900\n• Plover, as a kit: 2,150\n&gt; and nothing about delivery, please",
                    json!({
                        "edited": { "user": "U0TOM", "ts": ts("2025-03-10T11:20", 0) },
                    }),
                ),
            ],
        ),
        (
            "boat-show",
            vec![
                said(
                    "2025-03-05T10:05",
                    "U0DANA",
                    "What we need:\n1. table\n2. *two* boats\n3. the banner from last year",
                    none.clone(),
                ),
                said(
                    "2025-03-05T10:09",
                    "U0ROSA",
                    "The banner says 2024 ...",
                    json!({ "thread_ts": ts("2025-03-05T10:09", 0), "reactions": [liked("joy", &["U0TOM", "U0AMA", "U0DANA"])] }),
                ),
                said(
                    "2025-03-05T10:15",
                    "U0TOM",
                    "I can paint over it",
                    json!({ "thread_ts": ts("2025-03-05T10:09", 0) }),
                ),
                said(
                    "2025-03-12T13:40",
                    "U0AMA",
                    "Booking says:\n```\nhall 3, stand 41\ndoors open 09:00\n```\nso we have to be there at 7",
                    none.clone(),
                ),
                said(
                    "2025-03-19T09:00",
                    "U0DANA",
                    "Ticket link for friends: <https://show.example.org/tickets?code=BOAT|10 percent off>",
                    json!({ "pinned_to": ["C0SHOW"] }),
                ),
                said(
                    "2025-03-28T17:55",
                    "U0ROSA",
                    "*Eleven* orders. I need to sit down :tada:",
                    json!({ "reactions": [liked("tada", &["U0TOM", "U0AMA", "U0DANA", "U0PIET"]), liked("boat", &["U0TOM"])] }),
                ),
            ],
        ),
        (
            "wood",
            vec![
                said(
                    "2025-03-07T07:50",
                    "U0PIET",
                    "Larch is here, 22 mm. _Not_ the one we ordered, but dry",
                    none.clone(),
                ),
                said(
                    "2025-03-07T08:10",
                    "U0TOM",
                    "ok. `22 mm` is fine for the floor",
                    none.clone(),
                ),
            ],
        ),
        (
            "money",
            vec![
                said(
                    "2025-03-11T18:20",
                    "U0ROSA",
                    "Between us: we can pay the hall, and then there is 1,300 left",
                    none.clone(),
                ),
                said(
                    "2025-03-11T18:45",
                    "U0DANA",
                    "Then no new banner",
                    none.clone(),
                ),
            ],
        ),
        (
            "D0ROSATOM",
            vec![said(
                "2025-03-14T20:01",
                "U0TOM",
                "Are you all right? You looked tired today",
                none,
            )],
        ),
    ]
}

/// A workspace the way Slack gives it to an owner who may take everything: with a
/// private channel and a conversation between two people.
pub fn slack() -> Vec<u8> {
    let user = |(id, short, name): &(&str, &str, &str)| {
        json!({
            "id": id, "name": short, "deleted": *id == "U0PIET", "real_name": name,
            "profile": { "real_name": name, "display_name": name, "email": format!("{short}@example.org") },
        })
    };
    let channel = |id: &str, name: &str, topic: &str, purpose: &str, archived: bool| {
        json!({
            "id": id, "name": name, "is_archived": archived, "is_general": name == "general",
            "members": ["U0ROSA", "U0TOM", "U0AMA", "U0DANA"],
            "topic": { "value": topic }, "purpose": { "value": purpose },
        })
    };
    let mut files: Vec<(String, Value)> = vec![
        (
            "channels.json".into(),
            json!([
                channel("C0GEN", "general", "Everything for everybody", "", false),
                channel(
                    "C0SHOW",
                    "boat-show",
                    "28 March, hall 3",
                    "Until the show is over",
                    true
                ),
                channel("C0WOOD", "wood", "", "What we have and what we need", false),
            ]),
        ),
        (
            "groups.json".into(),
            json!([channel("G0MONEY", "money", "", "Rosa and Dana only", false)]),
        ),
        (
            "dms.json".into(),
            json!([{ "id": "D0ROSATOM", "members": ["U0ROSA", "U0TOM"] }]),
        ),
        ("mpims.json".into(), json!([])),
        (
            "users.json".into(),
            PEOPLE.iter().map(user).collect::<Value>(),
        ),
        ("integration_logs.json".into(), json!([])),
    ];
    for (folder, all) in talk() {
        let mut days: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for (day, message) in all {
            days.entry(day).or_default().push(message);
        }
        for (day, all) in days {
            files.push((format!("{folder}/{day}.json"), all.into()));
        }
    }
    let files: Vec<(String, String)> = files
        .into_iter()
        .map(|(name, json)| (name, format!("{json:#}")))
        .collect();
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_bytes()))
        .collect();
    pack(&files)
}

/// A card on the board, with what most of them have.
struct Card {
    list: &'static str,
    name: &'static str,
    text: &'static str,
    labels: &'static [&'static str],
    who: &'static [&'static str],
    due: Option<&'static str>,
    more: Value,
}

/// Trello's IDs begin with the second something was made.
fn id(at: &str, n: usize) -> String {
    format!("{:08x}{:016x}", moment(at).as_second(), n)
}

/// A board the way Trello gives it to somebody on it.
pub fn trello() -> Vec<u8> {
    let card = |list, name, text, labels, who, due, more| Card {
        list,
        name,
        text,
        labels,
        who,
        due,
        more,
    };
    let none = || json!({});
    let cards = [
        card(
            "todo",
            "Paint over the year on the banner",
            "White first, or the 4 shines through.",
            &["red"],
            &["tom"],
            Some("2025-03-21T16:00:00.000Z"),
            none(),
        ),
        card(
            "todo",
            "Hotel for two nights",
            "Rosa and Tom. *Not* the one from last year.",
            &[],
            &["rosa"],
            Some("2025-03-10T12:00:00.000Z"),
            json!({ "dueComplete": true }),
        ),
        card(
            "doing",
            "Leaflet",
            "Text is done, see https://trello.com/c/sHow0004/4-prices for the numbers.\n\n- [printer](https://print.example.org)\n- 500 pieces",
            &["green", "blue"],
            &["dana", "ama"],
            Some("2025-03-19T09:00:00.000Z"),
            json!({
                "attachments": [{ "id": "a1", "name": "leaflet-v3.pdf", "url": "https://trello.example.org/1/leaflet-v3.pdf", "isUpload": true }],
                "customFieldItems": [{ "idCustomField": "f0cost", "value": { "number": "140" } }],
            }),
        ),
        card(
            "doing",
            "Prices",
            "Finished 4,900. Kit 2,150.",
            &["blue"],
            &["rosa"],
            None,
            json!({ "customFieldItems": [{ "idCustomField": "f0size", "idValue": "o0small", "value": null }] }),
        ),
        card(
            "done",
            "Trailer",
            "Keys are on the second hook in the shed.",
            &["green"],
            &["ama"],
            Some("2025-03-04T08:00:00.000Z"),
            json!({ "dueComplete": true, "start": "2025-03-03T08:00:00.000Z" }),
        ),
        card(
            "done",
            "Book the stand",
            "Hall 3, stand 41, 4 x 3 meters",
            &[],
            &["dana"],
            None,
            json!({ "customFieldItems": [{ "idCustomField": "f0cost", "value": { "number": "620" } }] }),
        ),
        card(
            "done",
            "Ask the choir",
            "They cannot come.",
            &[],
            &[],
            None,
            json!({ "closed": true }),
        ),
        card(
            "old",
            "Show 2024",
            "Everything about last year",
            &[],
            &["tom"],
            None,
            none(),
        ),
    ];
    let made = |n: usize| id(&format!("2025-02-{:02}T09:00", n + 10), n);
    let cards: Vec<Value> = cards
        .iter()
        .enumerate()
        .map(|(n, card)| {
            let mut out = json!({
                "id": made(n), "idShort": n + 1, "shortLink": format!("sHow{:04}", n + 1),
                "name": card.name, "desc": card.text, "idList": card.list, "pos": (n + 1) * 1000,
                "closed": false, "idLabels": card.labels, "idMembers": card.who,
                "due": card.due, "dueComplete": false, "start": null, "attachments": [],
                "customFieldItems": [],
            });
            if let (Some(out), Value::Object(more)) = (out.as_object_mut(), card.more.clone()) {
                out.extend(more);
            }
            out
        })
        .collect();
    let member = |id: &str, name: &str| json!({ "id": id, "fullName": name, "username": id });
    let list = |id: &str, name: &str, pos: u32, closed: bool| json!({ "id": id, "name": name, "pos": pos, "closed": closed });
    let label = |color: &str, name: &str| json!({ "id": color, "name": name, "color": color });
    let comment = |at: &str, n: usize, who: Value, text: &str| {
        json!({
            "id": id(&at[..16], 900 + n), "type": "commentCard", "date": at, "memberCreator": who,
            "data": { "text": text, "card": { "id": made(n), "name": "" } },
        })
    };
    let board = json!({
        "id": id("2025-02-10T08:00", 7000), "name": "Spring boat show", "desc": "28 March 2025, hall 3",
        "closed": false, "shortLink": "bOard001", "labelNames": { "green": "", "red": "Urgent" },
        "lists": [list("todo", "To do", 1, false), list("doing", "Doing", 2, false), list("done", "Done", 3, false), list("old", "Last year", 4, true)],
        "labels": [label("red", "Urgent"), label("green", ""), label("blue", "Print"), label("orange", "")],
        "members": [member("rosa", "Rosa Lindqvist"), member("tom", "Tom Beck"), member("ama", "Ama Mensah"), member("dana", "Dana Holt")],
        "customFields": [
            { "id": "f0cost", "name": "Cost", "type": "number" },
            { "id": "f0size", "name": "Size", "type": "list", "options": [{ "id": "o0small", "value": { "text": "Small" }, "color": "sky" }, { "id": "o0large", "value": { "text": "Large" }, "color": "red" }] },
        ],
        "cards": cards,
        "checklists": [{
            "id": "k1", "idCard": made(2), "name": "Before it goes to print", "pos": 1,
            "checkItems": [
                { "id": "i2", "name": "Second pair of eyes", "state": "incomplete", "pos": 2 },
                { "id": "i1", "name": "Prices checked", "state": "complete", "pos": 1 },
            ],
        }],
        // The newest comes first.
        "actions": [
            comment("2025-03-18T15:10:00.000Z", 2, member("ama", "Ama Mensah"), "Printer needs it by tomorrow noon."),
            comment("2025-03-17T10:00:00.000Z", 2, member("dana", "Dana Holt"), "Is **2,150** with or without oars?"),
            { "id": "x1", "type": "updateCard", "date": "2025-03-16T10:00:00.000Z", "data": { "card": { "id": made(4) } } },
            comment("2025-03-05T09:30:00.000Z", 5, member("dana", "Dana Holt"), "Paid."),
        ],
    });
    format!("{board:#}").into_bytes()
}

/// A picture of a boat, small.
fn picture(seed: u32) -> Vec<u8> {
    let scene = Scene {
        seed,
        sky: 1,
        sun: (0.7, 0.4),
        fog: 0.1,
        boats: &[(0.5, 0.5, true)],
        jetty: true,
    };
    scene.paint(320).png()
}

/// The files of a few pages of Notion, as "Markdown & CSV".
pub fn notion_files() -> Vec<(String, Vec<u8>)> {
    const HOME: &str = "1f0a2b3c4d5e6f708192a3b4c5d6e7f8";
    const BOATS: &str = "2a0b1c2d3e4f5061728394a5b6c7d8e9";
    const GLUE: &str = "3b1c2d3e4f5061728394a5b6c7d8e9f0";
    const PLOVER: &str = "4c2d3e4f5061728394a5b6c7d8e9f0a1";
    const TERN: &str = "5d3e4f5061728394a5b6c7d8e9f0a1b2";
    const WORK: &str = "6e4f5061728394a5b6c7d8e9f0a1b2c3";
    const SAND: [&str; 2] = [
        "7f5061728394a5b6c7d8e9f0a1b2c3d4",
        "8061728394a5b6c7d8e9f0a1b2c3d4e5",
    ];
    let home = format!(
        "# Handbook\n\nEverything about how we build boats.\n\n\
         <aside>\n<img src=\"https://www.notion.so/icons/light-bulb_gray.svg\" alt=\"icon\" width=\"40px\" />\n\n\
         Ask Piet before you order wood.\n\n</aside>\n\n\
         - [ ]  Sweep the shed\n- [x]  Buy masks\n\n\
         [Glue and paint](Handbook/Glue%20and%20paint%20{GLUE}.md)\n\n\
         [Boats](Handbook/Boats%20{BOATS}.csv)\n\n\
         [Work](Handbook/Work%20{WORK}.csv)\n\n\
         ![The jetty](Handbook/jetty.png)\n\n\
         The first one was the [Plover](https://www.notion.so/Plover-{PLOVER}?pvs=4).\n"
    );
    let glue = format!(
        "# Glue and paint\n\n| What | Hours |\n| --- | --- |\n| Epoxy | 24 |\n| Paint | 6 |\n\n\
         Back to the [handbook](../Handbook%20{HOME}.md). For the [Tern](Boats/Tern%20{TERN}.md) use less.\n\n\
         An old page: [prices](https://www.notion.so/Prices-{})\n",
        "0".repeat(32)
    );
    // How a relation stands in a cell.
    let to = |name: &str, id: &str| {
        let short = name.replace(' ', "-");
        format!("{name} (https://www.notion.so/{short}-{id}?pvs=21)")
    };
    let work_on_plover = format!("{}, {}", to("Sand it", SAND[0]), to("Sand it", SAND[1]));
    let plan = "Handbook/Work/Sand%20it/hull.png";
    let boats = format!(
        "\u{feff}Name,Status,Length,First row,Tags,Ready,Builder,Work\n\
         Plover,Doing,3.4,\"March 12, 2025\",\"kit, small\",No,Tom Beck,\"{work_on_plover}\"\n\
         Tern,Done,4.1,\"June 2, 2024\",small,Yes,Rosa Lindqvist,\n\
         Gull,To do,5.0,,,No,Tom Beck,\n"
    );
    let seen = "\u{feff}Name,Status\nPlover,Doing\n";
    let plover = "# Plover\n\nStatus: Doing\nLength: 3.4\nFirst row: March 12, 2025\nTags: kit, small\nReady: No\nBuilder: Tom Beck\n\n\
         Note: 39 kilos, and that is the whole point.\n\n![Hull](Plover/hull.png)\n";
    let tern = format!(
        "# Tern\n\nStatus: Done\nLength: 4.1\n\nSister of the [Plover](Plover%20{PLOVER}.md)\n"
    );
    let boat = to("Plover", PLOVER);
    let work = format!(
        "\u{feff}Task,Title,When,Boat,Picture,See also\n\
         Sand it,first round,\"March 3, 2025 9:30 AM (GMT+1) → 11:00 AM\",{boat},{plan},\n\
         Sand it,second round,\"March 5, 2025\",{boat},,\"{}\"\n\
         Order oars,,\"March 7, 2025\",,,\"{}, {}\"\n",
        to("Sand it", SAND[0]),
        to("Tern", TERN),
        to("Prices", &"0".repeat(32)),
    );
    let sand = |round: &str, when: &str, text: &str| {
        format!("# Sand it\n\nTitle: {round}\nWhen: {when}\nBoat: {boat}\n\n{text}\n").into_bytes()
    };
    let at = |path: String, bytes: Vec<u8>| (format!("Private & Shared/{path}"), bytes);
    vec![
        at(format!("Handbook {HOME}.md"), home.into_bytes()),
        at("Handbook/jetty.png".into(), picture(3)),
        at(
            format!("Handbook/Glue and paint {GLUE}.md"),
            glue.into_bytes(),
        ),
        at(format!("Handbook/Boats {BOATS}.csv"), seen.into()),
        at(format!("Handbook/Boats {BOATS}_all.csv"), boats.into()),
        at(format!("Handbook/Boats/Plover {PLOVER}.md"), plover.into()),
        at("Handbook/Boats/Plover/hull.png".into(), picture(9)),
        at(format!("Handbook/Boats/Tern {TERN}.md"), tern.into_bytes()),
        at(format!("Handbook/Work {WORK}_all.csv"), work.into()),
        // The second one first, as the IDs of Notion are in no order.
        at(
            format!("Handbook/Work/Sand it {}.md", SAND[1]),
            sand("second round", "March 5, 2025", "With 240, and wet."),
        ),
        at(
            format!("Handbook/Work/Sand it {}.md", SAND[0]),
            sand(
                "first round",
                "March 3, 2025 9:30 AM (GMT+1) → 11:00 AM",
                "With 120, along the grain.",
            ),
        ),
        at("Handbook/Work/Sand it/hull.png".into(), picture(5)),
    ]
}

/// Pages of Notion the way it gives them today: a zip in a zip.
pub fn notion() -> Vec<u8> {
    let files = notion_files();
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let inside = pack(&files);
    pack(&[("ExportBlock-5b1d0c3e-Part-1.zip", &inside)])
}

/// What Google's Takeout gives, in two archives: documents, calendars, notes,
/// photos with an album, a conversation, tasks, contacts and mail. What belongs
/// together can be in different ones.
pub fn google() -> [Vec<u8>; 2] {
    let calendar = |name: &str, events: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nPRODID:-//Google Inc//Google Calendar 70.9054//EN\r\nVERSION:2.0\r\n\
             CALSCALE:GREGORIAN\r\nMETHOD:PUBLISH\r\nX-WR-CALNAME:{name}\r\nX-WR-TIMEZONE:Europe/Amsterdam\r\n\
             {events}END:VCALENDAR\r\n"
        )
    };
    let event = |uid: &str, start: &str, end: &str, more: &str| {
        format!(
            "BEGIN:VEVENT\r\nUID:{uid}@google.com\r\nDTSTAMP:20250401T080000Z\r\nDTSTART{start}\r\nDTEND{end}\r\n{more}END:VEVENT\r\n"
        )
    };
    let work = calendar(
        "Tidewater",
        &[
            event("show", ";VALUE=DATE:20250328", ";VALUE=DATE:20250329", "SUMMARY:Boat show\r\nLOCATION:Hall 3\r\n"),
            event("oil", ":20250305T080000Z", ":20250305T090000Z", "SUMMARY:Oil the winch\r\nRRULE:FREQ=MONTHLY;COUNT=6\r\nATTENDEE;CN=Tom Beck:mailto:tom@example.org\r\n"),
        ]
        .concat(),
    );
    let family = calendar(
        "Family",
        &event(
            "kite",
            ":20250409T130000Z",
            ":20250409T150000Z",
            "SUMMARY:Kites on the beach\r\n",
        ),
    );
    let note = |title: &str, more: Value| {
        let mut out = json!({
            "color": "DEFAULT", "isTrashed": false, "isPinned": false, "isArchived": false,
            "title": title, "createdTimestampUsec": 1_740_000_000_000_000_i64,
            "userEditedTimestampUsec": 1_741_000_000_000_000_i64,
        });
        if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
            out.extend(more);
        }
        out.to_string()
    };
    let shopping = note(
        "Hardware store",
        json!({
            "listContent": [{ "text": "Brass screws, 200", "isChecked": true }, { "text": "Sandpaper 120", "isChecked": false }],
            "labels": [{ "name": "Boat show" }],
        }),
    );
    let idea = note(
        "",
        json!({
            "textContent": "A smaller one for children?\nWith a red stripe.",
            "attachments": [{ "filePath": "sketch.jpeg", "mimetype": "image/jpeg" }],
            "annotations": [{ "source": "WEBLINK", "url": "https://boats.example.org/children", "title": "Small boats" }],
        }),
    );
    let old = note(
        "Old phone numbers",
        json!({ "textContent": "Not valid any more", "isArchived": true }),
    );
    let gone = note(
        "Thrown away",
        json!({ "textContent": "Never mind", "isTrashed": true }),
    );
    let contacts = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Piet de Boer\r\nTEL;TYPE=CELL:+31 6 5550 0101\r\nEND:VCARD\r\n";
    let letter = |n: u32,
                  thread: u32,
                  labels: &str,
                  people: [&str; 2],
                  subject: &str,
                  text: &str| {
        let [from, to] = people;
        format!(
            "From {n}@xxx Mon Mar 0{n} 08:00:00 +0000 2025\r\nX-GM-THRID: {thread}\r\nX-Gmail-Labels: {labels}\r\n\
             From: {from}\r\nTo: {to}\r\nMessage-ID: <{n}@example.org>\r\nSubject: {subject}\r\n\
             Date: {n} Mar 2025 08:00:00 +0000\r\n\r\n{text}\r\n\r\n"
        )
    };
    let (tom_at, rosa_at) = ("Tom Beck <tom@example.org>", "Rosa <rosa@example.org>");
    let mail = [
        letter(
            3,
            17,
            "Inbox,Important,Unread",
            [tom_at, rosa_at],
            "Trailer",
            "It is ready.",
        ),
        letter(
            4,
            17,
            "Sent,Opened",
            [rosa_at, tom_at],
            "Re: Trailer",
            "Then I come at eight.",
        ),
        letter(
            5,
            18,
            "Archived,Opened,Boats",
            [tom_at, rosa_at],
            "Oak for the keel",
            "The yard has some.",
        ),
    ]
    .concat();
    let sketch = picture(12);
    let plan = Paper {
        title: "Plan for the stand".into(),
        author: "Rosa Lindqvist".into(),
        blocks: vec![
            Block::Heading("Plan for the stand".into()),
            Block::Text("The Plover stands in the middle, with room to walk around it.".into()),
        ],
    };
    let plan = docx(&plan, date(2024, 11, 20));
    let costs = [
        vec![Cell::Text("What".into()), Cell::Text("Euros".into())],
        vec![Cell::Text("Stand".into()), Cell::Number(1200.0)],
        vec![Cell::Text("Leaflets".into()), Cell::Number(180.0)],
        vec![
            Cell::Text("Together".into()),
            Cell::Formula("SUM(B2:B3)".into(), 1380.0),
        ],
    ];
    let costs = xlsx(&[("Costs", costs.into())], date(2025, 1, 14));
    let talk = [
        ("Small boats for small harbors", vec!["Boat show, 28 March"]),
        ("The Plover", vec!["3.4 meters", "39 kilos"]),
    ];
    let talk = pptx(&talk, date(2025, 2, 2));
    // Seconds, as text.
    let photo = |name: &str, taken: &str, said: &str| {
        json!({
            "title": name, "description": said, "imageViews": "3",
            "creationTime": { "timestamp": "1743000000", "formatted": "26 Mar 2025, 14:40:00 UTC" },
            "photoTakenTime": { "timestamp": taken, "formatted": "-" },
            "geoData": { "latitude": 0.0, "longitude": 0.0, "altitude": 0.0 },
            "people": [{ "name": "Tom Beck" }], "url": "https://photos.example.org/photo/1",
        })
    };
    let jetty = photo(
        "jetty.jpg",
        "1720080000",
        "The first evening, before the *rain*",
    )
    .to_string();
    let again = photo("jetty.jpg", "1720166400", "").to_string();
    let hall = photo(
        "the hall on the morning of the boat show in March.jpg",
        "1743145200",
        "",
    )
    .to_string();
    let mut blurred = photo("blurred.jpg", "1743145300", "");
    blurred["trashed"] = true.into();
    let blurred = blurred.to_string();
    let album = json!({
        "title": "A week at the harbor: July", "description": "", "access": "protected",
        "date": { "timestamp": "1720080000", "formatted": "-" },
    });
    let album = album.to_string();
    let (first, second) = (picture(21), picture(22));
    let (third, fourth) = (picture(23), picture(24));
    let person = |name: &str, at: &str| json!({ "name": name, "email": at, "user_type": "Human" });
    let (rosa, tom) = (
        person("Rosa Lindqvist", "rosa@example.org"),
        person("Tom Beck", "tom@example.org"),
    );
    let words = |who: &Value, at: &str, topic: &str, id: &str, text: &str| {
        json!({
            "creator": who, "created_date": format!("Monday, March 3, 2025 at {at} UTC"),
            "text": text, "topic_id": topic, "message_id": id,
        })
    };
    let mut trailer = words(
        &rosa,
        "8:05:30\u{202f}AM",
        "a",
        "x/a/b",
        "Then I *drive* it to the hall",
    );
    trailer["attached_files"] =
        json!([{ "original_name": "the way.png", "export_name": "File-the way.png" }]);
    trailer["reactions"] =
        json!([{ "emoji": { "unicode": "👍" }, "reactor_emails": ["tom@example.org"] }]);
    let said = json!({ "messages": [
        words(&tom, "8:00:00\u{202f}AM", "a", "x/a/a", "The trailer is ready"),
        trailer,
        words(&tom, "9:00:00\u{202f}AM", "b", "x/b/b", "Who has the key to the shed?"),
    ] });
    let group = json!({ "members": [rosa, tom] }).to_string();
    let owner = json!({ "user": rosa, "membership_info": [] }).to_string();
    let task = |id: &str, title: &str, more: Value| {
        let mut out = json!({
            "id": id, "title": title, "kind": "tasks#task", "status": "needsAction",
            "updated": "2025-03-20T10:00:00.000000Z",
        });
        if let (Some(out), Value::Object(more)) = (out.as_object_mut(), more) {
            out.extend(more);
        }
        out
    };
    let tasks = json!({ "kind": "tasks#taskLists", "items": [{
        "kind": "tasks#tasks", "id": "l1", "title": "Before the show", "updated": "2025-03-20T10:00:00Z",
        "items": [
            task("t2", "Print the leaflets", json!({ "due": "2025-03-21T00:00:00Z", "position": "2", "notes": "On thick paper" })),
            task("t1", "Book the van", json!({ "status": "completed", "completed": "2025-03-10T09:12:00Z", "position": "1" })),
            task("t3", "Ask for the price", json!({ "parent": "t2", "position": "1" })),
        ],
    }] });
    let (said, tasks) = (said.to_string(), tasks.to_string());
    let packed = [2025, 4, 1];
    let one = pack_dated(&[
        ("Takeout/archive_browser.html", b"<html></html>", packed),
        (
            "Takeout/Drive/Leaflet/text.txt",
            b"Come and see the Plover.\n",
            [2025, 2, 11],
        ),
        (
            "Takeout/Drive/Leaflet/front.png",
            &picture(5),
            [2025, 2, 12],
        ),
        (
            "Takeout/Drive/Plan for the stand.docx",
            &plan,
            [2024, 11, 20],
        ),
        ("Takeout/Drive/Costs.xlsx", &costs, [2025, 1, 14]),
        ("Takeout/Drive/Talk.pptx", &talk, [2025, 2, 2]),
        (
            "Takeout/Drive/prices.csv",
            b"What,Price\nPlover,4900\nKit,2150\n",
            packed,
        ),
        ("Takeout/Calendar/Tidewater.ics", work.as_bytes(), packed),
        ("Takeout/Calendar/Family.ics", family.as_bytes(), packed),
        (
            "Takeout/Keep/Hardware store.json",
            shopping.as_bytes(),
            packed,
        ),
        ("Takeout/Keep/Hardware store.html", b"<html></html>", packed),
        (
            "Takeout/Keep/2025-03-03T11_06_40.json",
            idea.as_bytes(),
            packed,
        ),
        (
            "Takeout/Keep/2025-03-03T11_06_40.html",
            b"<html></html>",
            packed,
        ),
        ("Takeout/Keep/sketch.jpg", &sketch, packed),
        (
            "Takeout/Keep/Old phone numbers.json",
            old.as_bytes(),
            packed,
        ),
        (
            "Takeout/Keep/Old phone numbers.html",
            b"<html></html>",
            packed,
        ),
        ("Takeout/Keep/Thrown away.json", gone.as_bytes(), packed),
        ("Takeout/Keep/Labels.txt", b"Boat show\n", packed),
        (
            "Takeout/Google Photos/Photos from 2024/jetty.jpg",
            &first,
            packed,
        ),
        (
            "Takeout/Google Photos/Photos from 2024/jetty(1).jpg",
            &second,
            packed,
        ),
        (
            "Takeout/Google Photos/Photos from 2025/the hall on the morning of the boat show in Mar.jpg",
            &third,
            packed,
        ),
    ]);
    let two = pack_dated(&[
        (
            "Takeout/Google Photos/Photos from 2024/jetty.jpg.supplemental-metadata.json",
            jetty.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Photos/Photos from 2024/jetty.jpg.supplemental-metadata(1).json",
            again.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Photos/Photos from 2025/the hall on the morning of the boat sho.json",
            hall.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Photos/Photos from 2025/blurred.jpg",
            &fourth,
            packed,
        ),
        (
            "Takeout/Google Photos/Photos from 2025/blurred.jpg.supplemental-metadata.json",
            blurred.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Photos/A week at the harbor_ July/metadata.json",
            album.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Photos/A week at the harbor_ July/jetty.jpg",
            &first,
            packed,
        ),
        (
            "Takeout/Google Photos/A week at the harbor_ July/jetty.jpg.supplemental-metadata.json",
            jetty.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Chat/Groups/DM x1y2/messages.json",
            said.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Chat/Groups/DM x1y2/group_info.json",
            group.as_bytes(),
            packed,
        ),
        (
            "Takeout/Google Chat/Groups/DM x1y2/File-the way.png",
            &picture(6),
            packed,
        ),
        (
            "Takeout/Google Chat/Users/User 1/user_info.json",
            owner.as_bytes(),
            packed,
        ),
        ("Takeout/Tasks/Tasks.json", tasks.as_bytes(), packed),
        (
            "Takeout/Contacts/All Contacts/All Contacts.vcf",
            contacts.as_bytes(),
            packed,
        ),
        (
            "Takeout/Mail/All mail Including Spam and Trash.mbox",
            mail.as_bytes(),
            packed,
        ),
    ]);
    [one, two]
}

#[cfg(test)]
mod tests {
    use nbk_formats::export::{Service, service, slack, trello};
    use std::io::Cursor;

    #[test]
    fn each_is_taken_for_what_it_is() {
        let (space, board) = (super::slack(), super::trello());
        assert_eq!(service(Cursor::new(&space)), Ok(Service::Slack));
        assert_eq!(service(Cursor::new(&board)), Ok(Service::Trello));
        assert_eq!(service(Cursor::new(super::notion())), Ok(Service::Notion));
        for part in super::google() {
            assert_eq!(service(Cursor::new(part)), Ok(Service::Google));
        }
        let space = slack::read(Cursor::new(&space)).unwrap();
        assert_eq!((space.channels.len(), space.people), (5, 5));
        let board = trello::read(Cursor::new(&board)).unwrap();
        assert_eq!((board.cards.len(), board.broken), (8, 0));
    }
}
