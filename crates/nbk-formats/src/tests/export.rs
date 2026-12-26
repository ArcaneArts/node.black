use super::archive::zip;
use crate::export::slack::{self, Count, Openness, Place};
use crate::export::trello::{self, Holds, Value};
use crate::export::{Service, files, notion, service};
use crate::{Error, Limit};
use serde_json::json;
use std::io::Cursor;

const USERS: &str = r#"[
  {"id":"U1","name":"kim","profile":{"display_name":"Kim Park","real_name":"Kim Park","email":"kim@example.org"}},
  {"id":"U2","name":"lena","real_name":"Lena Ortiz","profile":{"display_name":""}},
  {"id":"U3"}, 7
]"#;
const CHANNELS: &str = r#"[
  {"id":"C1","name":"general","is_archived":false,"members":["U1"],"topic":{"value":"Say &lt;hi&gt;"},"purpose":{"value":"All"}},
  {"id":"C2","name":"empty","is_archived":true}
]"#;

fn small() -> Vec<u8> {
    let first = r#"[
      {"type":"message","subtype":"channel_join","user":"U1","text":"<@U1> has joined","ts":"1700000000.000100"},
      {"type":"message","user":"U1","text":"Hi <@U2>, see <#C1|general>","ts":"1700000001.000200",
       "edited":{"user":"U1","ts":"1700000005.000000"},"thread_ts":"1700000001.000200","reply_count":1,
       "reactions":[{"name":"+1","users":["U2"],"count":3},{"name":"tidewater","users":["U9"],"count":1}]},
      "odd", {"type":"message","user":"U1","text":"no time"},
      {"type":"message","user":"U2","text":"Done","ts":"1700000002.000300","thread_ts":"1700000001.000200"}
    ]"#;
    let second = r#"[
      {"type":"message","subtype":"bot_message","username":"Deploys","text":"","ts":"1700090000.000000","bot_id":"B1",
       "attachments":[{"title":"Build 7","title_link":"https://ci.example.org/7","text":"*passed*"}]},
      {"type":"message","user":"U7","user_profile":{"real_name":"Tom Beck"},"text":"","ts":"1700090001.000000",
       "files":[{"title":"plan.pdf","url_private":"https://files.example.org/plan.pdf?t=xoxe-secret"},{"name":"old.png","mode":"tombstone"}]}
    ]"#;
    zip(&[
        ("channels.json", CHANNELS.as_bytes()),
        ("users.json", USERS.as_bytes()),
        ("general/2023-11-15.json", second.as_bytes()),
        ("general/2023-11-14.json", first.as_bytes()),
        ("general/notes.json", b"[]"),
    ])
}

fn days(file: &[u8], channel: &str) -> Vec<usize> {
    let all = slack::read(Cursor::new(file)).unwrap().channels;
    let found = all.into_iter().find(|c| c.name == channel).unwrap();
    found.days.into_iter().map(|day| day.entry).collect()
}

#[test]
fn a_slack_export() {
    let file = small();
    assert_eq!(service(Cursor::new(&file)), Ok(Service::Slack));
    let found = slack::read(Cursor::new(&file)).unwrap();
    assert_eq!((found.people, found.cut), (3, false));
    let [general, empty] = &found.channels[..] else {
        panic!("{found:?}");
    };
    assert_eq!((general.name.as_str(), general.days.len()), ("general", 2));
    assert_eq!(general.topic, "Say \\<hi>");
    assert!(empty.archived && empty.days.is_empty());

    let days = days(&file, "general");
    let count = slack::count(Cursor::new(&file), &days).unwrap();
    let expected = Count {
        messages: 4,
        files: 2,
        notes: 1,
        changes: 0,
        broken: 2,
    };
    assert_eq!(count, expected);

    let page = slack::messages(Cursor::new(&file), &days, Place::default(), 100, "mark:").unwrap();
    assert_eq!(page.next, None);
    let [hi, done, bot, files] = &page.messages[..] else {
        panic!("{page:?}");
    };
    assert_eq!(hi.name, "Kim Park");
    assert_eq!(hi.text, "Hi @Lena Ortiz, see [#general](mark:C1)");
    assert_eq!(
        (hi.at, hi.edited),
        (1_700_000_001_000, Some(1_700_000_005_000))
    );
    // A thread hangs from its first message, which is in no thread itself.
    assert_eq!(hi.thread, None);
    assert_eq!(done.thread.as_deref(), Some("1700000001.000200"));
    let [thumb, own] = &hi.reactions[..] else {
        panic!("{hi:?}");
    };
    assert_eq!((thumb.emoji.as_str(), thumb.count), ("👍", 3));
    assert_eq!(thumb.names, ["Lena Ortiz"]);
    assert_eq!(own.emoji, ":tidewater:");
    assert_eq!((bot.name.as_str(), bot.app), ("Deploys", true));
    assert_eq!(
        bot.text,
        "[Build 7](<https://ci.example.org/7>)\n**passed**"
    );
    assert_eq!(files.name, "Tom Beck");
    // The key that opens every file of the workspace is not passed on.
    assert_eq!(
        files.text,
        "[plan.pdf](<https://files.example.org/plan.pdf>)\nold.png (not there any more)"
    );
}

#[test]
fn page_by_page_is_the_same_as_all_at_once() {
    let file = small();
    let days = days(&file, "general");
    let read = |from, most| slack::messages(Cursor::new(&file), &days, from, most, "m:").unwrap();
    let all = read(Place::default(), 100).messages;
    for most in 1..5 {
        let (mut out, mut from) = (Vec::new(), Some(Place::default()));
        while let Some(at) = from {
            let page = read(at, most);
            assert!(page.messages.len() <= most);
            out.extend(page.messages);
            from = page.next;
        }
        assert_eq!(out, all, "{most} at a time");
    }
}

/// What not everybody could read there says so here, whichever list it is in,
/// and also if it is in none.
#[test]
fn closed_conversations_are_marked() {
    let day = br#"[{"type":"message","user":"U1","text":"x","ts":"1700000000.0"}]"#;
    let file = zip(&[
        (
            "channels.json",
            br#"[{"id":"C1","name":"general"},{"id":"G2","name":"both"}]"#,
        ),
        (
            "groups.json",
            br#"[{"id":"G1","name":"money"},{"id":"G2","name":"both"}]"#,
        ),
        ("dms.json", br#"[{"id":"D1","members":["U1","U2"]}]"#),
        (
            "mpims.json",
            br#"[{"id":"M1","name":"mpdm-a--b-1","members":["U1","U2","U3","U8","U9"]}]"#,
        ),
        ("users.json", USERS.as_bytes()),
        ("general/2023-11-14.json", day),
        ("money/2023-11-14.json", day),
        ("D1/2023-11-14.json", day),
        ("mpdm-a--b-1/2023-11-14.json", day),
        ("nobody-knows/2023-11-14.json", day),
    ]);
    let found = slack::read(Cursor::new(&file)).unwrap().channels;
    let short: Vec<_> = found
        .iter()
        .map(|c| (c.name.as_str(), c.kind, c.days.len()))
        .collect();
    let expected = [
        ("general", Openness::Open, 1),
        ("both", Openness::Private, 0),
        ("money", Openness::Private, 1),
        (
            "Kim Park, Lena Ortiz, Somebody, Somebody and 1 more",
            Openness::Direct,
            1,
        ),
        ("Kim Park, Lena Ortiz", Openness::Direct, 1),
        ("nobody-knows", Openness::Private, 1),
    ];
    assert_eq!(short, expected);
    // Its name is not told in an open one either.
    let talk = br#"[{"type":"message","user":"U1","text":"see <#G1>","ts":"1700000000.0"}]"#;
    let file = zip(&[
        ("channels.json", CHANNELS.as_bytes()),
        ("groups.json", br#"[{"id":"G1","name":"money"}]"#),
        ("users.json", USERS.as_bytes()),
        ("general/2023-11-14.json", talk),
    ]);
    let days = days(&file, "general");
    let page = slack::messages(Cursor::new(&file), &days, Place::default(), 9, "m:").unwrap();
    assert_eq!(page.messages[0].text, "see a closed channel");
}

#[test]
fn an_export_that_was_packed_again() {
    let file = zip(&[
        ("__MACOSX/Tidewater/users.json", b"x"),
        ("__MACOSX/Tidewater/channels.json", b"x"),
        ("Tidewater/users.json", USERS.as_bytes()),
        ("Tidewater/channels.json", CHANNELS.as_bytes()),
        ("Tidewater/general/2023-11-14.json", b"[]"),
    ]);
    assert_eq!(service(Cursor::new(&file)), Ok(Service::Slack));
    assert_eq!(slack::read(Cursor::new(&file)).unwrap().channels.len(), 2);
}

#[test]
fn a_message_that_is_only_a_layout() {
    let talk = br#"[{"bot_id":"B1","text":"","ts":"1700000000.0","blocks":[
        {"type":"header","text":{"type":"plain_text","text":"Build 7"}},{"type":"divider"},
        {"type":"rich_text","elements":[{"type":"rich_text_section","elements":[{"type":"text","text":"all "},{"type":"text","text":"green"}]}]}]}]"#;
    let file = zip(&[
        ("channels.json", CHANNELS.as_bytes()),
        ("users.json", USERS.as_bytes()),
        ("general/2023-11-14.json", talk),
    ]);
    let days = days(&file, "general");
    let page = slack::messages(Cursor::new(&file), &days, Place::default(), 9, "m:").unwrap();
    let words: Vec<_> = page.messages[0].text.split_whitespace().collect();
    assert_eq!(words, ["Build", "7", "all", "green"]);
}

/// One bad day costs that day and nothing else.
#[test]
fn a_damaged_slack_export() {
    let good = br#"[{"type":"message","user":"U1","text":"good","ts":"1700100000.0"}]"#;
    let cut = br#"[{"type":"message","user":"U1","text":"first","ts":"1700000000.0"},{"ty"#;
    let odd = br#"[{"type":"message","text":["no"],"ts":"1700000000.0"},{"ts":"99999999999999.0"},
        {"ts":"-5.0","text":"x"},{"ts":"1.\u00e9","text":"x"},[],null]"#;
    let file = zip(&[
        ("channels.json", CHANNELS.as_bytes()),
        ("users.json", USERS.as_bytes()),
        ("general/2023-11-14.json", cut),
        ("general/2023-11-15.json", odd),
        ("general/2023-11-16.json", b"{}"),
        ("general/2023-11-17.json", good),
        ("../../general/2023-11-18.json", good),
    ]);
    let days = days(&file, "general");
    // `..` leads nowhere, so the last one is only a day like the others.
    assert_eq!(days.len(), 5);
    let page = slack::messages(Cursor::new(&file), &days, Place::default(), 9, "m:").unwrap();
    let texts: Vec<_> = page.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["first", "good", "good"]);
    let count = slack::count(Cursor::new(&file), &days).unwrap();
    assert_eq!((count.messages, count.broken), (3, 8));

    let no_people = zip(&[
        ("channels.json", CHANNELS.as_bytes()),
        ("users.json", b"nonsense"),
    ]);
    assert!(matches!(
        slack::read(Cursor::new(&no_people)),
        Err(Error::Damaged { .. })
    ));
    for other in [zip(&[("a.txt", b"a")]), b"PK\x03\x04".to_vec(), vec![]] {
        assert!(service(Cursor::new(&other)).is_err());
    }
}

/// An ID ends up in the address of a link, so it must not be able to end it.
#[test]
fn an_id_cannot_break_out_of_a_link() {
    let channels = br#"[{"id":"C1](node:dana)","name":"x"}]"#;
    let talk = br#"[{"user":"U1","text":"<#C1](node:dana)>","ts":"1700000000.0"}]"#;
    let file = zip(&[
        ("channels.json", channels),
        ("users.json", USERS.as_bytes()),
        ("x/2023-11-14.json", talk),
    ]);
    let days = days(&file, "x");
    let page = slack::messages(Cursor::new(&file), &days, Place::default(), 9, "m:").unwrap();
    assert!(!page.messages[0].text.contains("node:dana"), "{page:?}");
}

fn board() -> serde_json::Value {
    json!({
        "id": "b", "name": "Spring boat", "desc": "All of it", "labelNames": {},
        "lists": [
            { "id": "l2", "name": "Done", "closed": false, "pos": 200 },
            { "id": "l1", "name": "To do", "closed": false, "pos": 100.5 },
            { "id": "l3", "name": "Old", "closed": true, "pos": 300 },
            { "id": "l4", "name": "Gone", "closed": true, "pos": 400 },
            { "id": "l5", "name": "to do", "closed": false, "pos": 500 },
        ],
        "labels": [
            { "id": "g", "name": "", "color": "green_dark" },
            { "id": "r", "name": "Urgent", "color": "red" },
            { "id": "u", "name": "", "color": "blue" },
        ],
        "members": [{ "id": "m1", "fullName": "Kim Park", "username": "kim" }],
        "customFields": [
            { "id": "f1", "name": "Hours", "type": "number" },
            { "id": "f2", "name": "Size", "type": "list", "options": [{ "id": "o1", "value": { "text": "Small" }, "color": "sky" }] },
            { "id": "f3", "name": "Paid", "type": "checkbox" },
        ],
        "cards": [
            { "id": "65536f000000000000000001", "shortLink": "abc", "name": "Sand the hull", "desc": "Twice.\u{0}", "idList": "l1", "pos": 2,
              "idLabels": ["r", "g", "nope"], "idMembers": ["m1", "m9"], "due": "2026-05-01T10:00:00.000Z", "dueComplete": true, "start": "soon",
              "attachments": [
                  { "name": "photo.jpg", "url": "https://trello.example/1/photo.jpg", "isUpload": true },
                  { "name": "bad", "url": "javascript:alert(1)" },
              ],
              "customFieldItems": [
                  { "idCustomField": "f1", "value": { "number": "2.5" } },
                  { "idCustomField": "f2", "idValue": "o1", "value": null },
                  { "idCustomField": "f3", "value": { "checked": "true" } },
                  { "idCustomField": "f9", "value": { "text": "?" } },
              ] },
            { "id": "c2", "name": "First", "idList": "l1", "pos": 1 },
            { "id": "c3", "name": "In an old list", "idList": "l3", "pos": 1 },
            { "id": "c4", "name": "Nowhere", "idList": "l9" },
            { "id": "c2", "name": "Twice", "idList": "l1" },
            { "name": "No ID" }, 7,
        ],
        "checklists": [{ "idCard": "65536f000000000000000001", "name": "Tools", "pos": 1, "checkItems": [
            { "name": "Paper", "state": "incomplete", "pos": 2 }, { "name": "Block", "state": "complete", "pos": 1 },
        ] }],
        "actions": [
            { "type": "commentCard", "date": "2026-04-02T10:00:00.000Z", "data": { "text": "Later", "card": { "id": "c2" } }, "memberCreator": { "id": "m1", "fullName": "Kim Park" } },
            { "type": "commentCard", "date": "2026-04-01T10:00:00.000Z", "data": { "text": "Sooner", "card": { "id": "c2" } } },
            { "type": "updateCard", "data": { "card": { "id": "c2" } } },
        ],
    })
}

#[test]
fn a_trello_board() {
    let file = board().to_string();
    assert_eq!(service(Cursor::new(&file)), Ok(Service::Trello));
    let board = trello::read(Cursor::new(&file)).unwrap();
    assert_eq!(board.name, "Spring boat");
    let lists: Vec<_> = board
        .lists
        .iter()
        .map(|l| (l.name.as_str(), l.archived))
        .collect();
    // An empty one that was put away is not worth a status.
    assert_eq!(
        lists,
        [
            ("To do", false),
            ("Done", false),
            ("Old", true),
            ("to do 2", false)
        ]
    );
    let labels: Vec<_> = board.labels.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(labels, ["Green", "Urgent"]);
    assert_eq!((board.broken, board.cut), (2, false));
    let names: Vec<_> = board.cards.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["First", "Sand the hull", "In an old list"]);

    let said: Vec<_> = board.cards[0]
        .comments
        .iter()
        .map(|c| (c.name.as_str(), c.text.as_str()))
        .collect();
    assert_eq!(said, [("Somebody", "Sooner"), ("Kim Park", "Later")]);
    let later = &board.cards[0].comments[1];
    assert_eq!(
        later.page(),
        "**Kim Park** in Trello, 2 April 2026:\n\nLater"
    );
    assert!(board.cards[2].archived);

    let hull = &board.cards[1];
    assert_eq!(hull.text, "Twice.");
    assert_eq!(hull.labels, [0, 1]);
    let people: Vec<_> = hull
        .people
        .iter()
        .map(|at| board.people[*at].as_str())
        .collect();
    assert_eq!(people, ["Kim Park", "Somebody"]);
    assert_eq!(hull.due.as_deref(), Some("2026-05-01T10:00:00.000Z"));
    assert_eq!((hull.start.as_deref(), hull.done), (None, true));
    assert_eq!(hull.made, Some(0x6553_6f00 * 1000));
    let tools = [("Block".to_owned(), true), ("Paper".to_owned(), false)];
    assert_eq!(hull.checklists[0].items, tools);
    assert_eq!(hull.links.len(), 1);
    assert!(hull.links[0].file);
    let page = "Twice.\n\n### Tools\n\n- [x] Block\n- [ ] Paper\n\n### Attached in Trello\n\n- [photo.jpg](<https://trello.example/1/photo.jpg>)";
    assert_eq!(hull.page(), page);
    assert_eq!(board.fields[1].holds, Holds::Choice);
    let values = [
        (0, Value::Number(2.5)),
        (1, Value::Text("Small".into())),
        (2, Value::Yes(true)),
    ];
    assert_eq!(hull.values, values);
}

#[test]
fn a_damaged_trello_board() {
    let whole = board().to_string();
    let half = &whole[..whole.len() / 2];
    assert!(service(Cursor::new(half)).is_err());
    assert_eq!(
        trello::read(Cursor::new(half)),
        Err(Error::damaged("it stops halfway"))
    );
    for other in ["{}", "[]", "7", "", r#"{"cards":{},"lists":"no"}"#] {
        assert!(trello::read(Cursor::new(other)).is_err(), "{other}");
    }
    // Everything can be something else than it should be.
    let odd = json!({ "name": 5, "lists": [{ "id": "l", "name": null, "pos": "x" }], "labels": 1, "members": true, "actions": -1,
        "checklists": 1.5, "customFields": {}, "cards": [{ "id": "c", "name": [], "idList": "l", "idLabels": "x", "due": 5 }] });
    let board = trello::read(Cursor::new(odd.to_string())).unwrap();
    assert_eq!(board.lists[0].name, "List");
    assert_eq!(board.cards[0].name, "Card without a name");
}

/// One day of many megabytes in a small zip, read bit by bit.
#[test]
fn a_day_that_is_far_larger_than_its_zip() {
    let one = r#"{"type":"message","user":"U1","text":"                                        ","ts":"1700000000.0"},"#;
    let day = format!("[{}null]", one.repeat(20_000));
    let file = zip(&[
        ("channels.json", CHANNELS.as_bytes()),
        ("users.json", USERS.as_bytes()),
        ("general/2023-11-14.json", day.as_bytes()),
    ]);
    assert!(file.len() < day.len() / 50);
    let days = days(&file, "general");
    let count = slack::count(Cursor::new(&file), &days).unwrap();
    assert_eq!(count.messages, 20_000);
    let from = Place {
        day: 0,
        entry: 19_990,
    };
    let page = slack::messages(Cursor::new(&file), &days, from, 500, "m:").unwrap();
    assert_eq!((page.messages.len(), page.next), (10, None));
}

#[test]
fn a_file_in_a_zip_bit_by_bit() {
    use crate::archive::zip::Zip;
    use std::io::Read;
    let read = |file: &[u8], most| {
        let mut zip = Zip::open(Cursor::new(file.to_vec())).unwrap();
        let mut out = Vec::new();
        let done = zip.open_one(0, most).unwrap().read_to_end(&mut out);
        done.map(|_| out).map_err(|e| e.to_string())
    };
    let text = "tidewater ".repeat(5000);
    let mut file = zip(&[("a.txt", text.as_bytes())]);
    assert_eq!(read(&file, 50_000).unwrap(), text.as_bytes());
    assert!(read(&file, 49_999).unwrap_err().contains("too large"));
    assert_eq!(
        Zip::open(Cursor::new(&file)).unwrap().read(0, 10),
        Err(Error::too_much(Limit::Output))
    );
    // The sum in the list at the end is what counts.
    let list = file.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    file[list + 16] ^= 1;
    assert!(read(&file, 50_000).unwrap_err().contains("not what it was"));
}

/// 10 MB can hold 280 TB if every file in it uses the same bytes.
#[test]
fn an_archive_that_would_fill_any_disk() {
    let names = [1, 2].map(|n| format!("Page {n} {n:032x}.md"));
    let good = zip(&[(&names[0], b"# One"), (&names[1], b"# Two")]);
    assert_eq!(service(Cursor::new(&good)), Ok(Service::Notion));
    assert_eq!(files(Cursor::new(&good)).unwrap().entries.len(), 2);
    let mut bad = good;
    let last = bad.windows(4).rposition(|at| at == b"PK\x01\x02").unwrap();
    bad[last + 42..last + 46].fill(0);
    let refused = Err(Error::damaged(
        "its files lie on top of each other, as in one that is made to fill a disk",
    ));
    assert_eq!(service(Cursor::new(&bad)), refused);
    assert!(files(Cursor::new(&bad)).is_err());
}

/// What a page and a table say about each other.
#[test]
fn a_database_of_notion() {
    let id = |n: usize| format!("{n:032x}");
    let long = "A very long name that goes on and on ".repeat(5);
    let table = format!("\u{feff}Name,Due,With\n{long},\"March 3, 2025\",node:dana\n");
    let page =
        format!("# {long}\n\nDue: March 3, 2025\nWith: node:dana\n\nWhy: it is not a column\n");
    let callout = "# Home\n\n<aside>\n<img src=\"/icons/a.svg\" width=\"40px\" />\n\nMind the step\n\n</aside>\n\nBye";
    let file = zip(&[
        (&format!("Tasks {}_all.csv", id(1)), table.as_bytes()),
        (&format!("Tasks/A very {}.md", id(2)), page.as_bytes()),
        (&format!("Home {}.md", id(3)), callout.as_bytes()),
    ]);
    let table = notion::table(Cursor::new(&file), 0, "Tasks.csv").unwrap();
    assert_eq!(table.columns, ["Name", "Due", "With"]);
    // Nobody here is called by it.
    assert_eq!(table.rows[0][1..], ["2025-03-03", "node: dana"]);
    let wanted = |entry, columns: &[String]| notion::Wanted {
        entry,
        path: "Tasks/a.md".into(),
        columns: columns.to_vec(),
    };
    let asked = [wanted(1, &table.columns), wanted(2, &[])];
    let pages = notion::pages(Cursor::new(&file), &asked, "m").unwrap();
    let [Ok(row), Ok(home)] = &pages[..] else {
        panic!("{pages:?}");
    };
    // The name is cut off for people, and not for finding the row.
    assert!(row.title.ends_with('…'));
    assert_eq!(row.called, table.names[0]);
    let values = [("Due", "2025-03-03"), ("With", "node: dana")];
    let values = values.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(row.values, values);
    assert_eq!(row.text, "Why: it is not a column");
    assert_eq!(home.text, "# Home\n\n>\n> Mind the step\n>\n\nBye");
}
