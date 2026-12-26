//! The same as a calendar app on a phone, over CalDAV, with a name and a key.

use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

/// A name and a key in one word, as in `Basic …`.
pub(super) fn basic(name: &str, key: &str) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let both = format!("{name}:{key}");
    let mut out = String::from("Basic ");
    for three in both.as_bytes().chunks(3) {
        let all = three.iter().chain(&[0, 0]).take(3);
        let bits = all.fold(0, |bits, byte| bits << 8 | usize::from(*byte));
        for at in 0..4 {
            match at <= three.len() {
                true => out.push(LETTERS[bits >> (18 - 6 * at) & 63] as char),
                false => out.push('='),
            }
        }
    }
    out
}

/// One request of an app that has a key of somebody.
pub(super) fn dav(who: &Person, method: &str, path: &str, body: &str) -> Got {
    let ask = ureq::http::Request::builder()
        .method(method)
        .uri(format!("{}{path}", who.address))
        .header("authorization", basic(&who.id, &who.key))
        .header("depth", "1")
        .body(body.to_owned())
        .unwrap();
    let mut got = AGENT.run(ask).expect("an answer");
    let status = got.status().as_u16();
    let text = got.body_mut().read_to_string().expect("all of it");
    Got { status, text }
}

fn shelf(calendar: &str) -> String {
    format!("/dav/calendars/{}/", calendar.trim_start_matches("node:"))
}

/// An event in a file. It repeats every day, and has `more` in it.
fn event(uid: &str, more: &str) -> String {
    let more = more.replace('\n', "\r\n");
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//A phone//EN\r\n\
         BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261224T100000Z\r\n\
         DTSTART:20261228T120000Z\r\nDTEND:20261228T130000Z\r\n\
         RRULE:FREQ=DAILY;COUNT=5\r\n{more}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

/// The questions a calendar app asks.
const ASKS: [(&str, &str); 4] = [
    (
        "PROPFIND",
        r#"<propfind xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><prop><getetag/><displayname/><owner/><C:calendar-data/></prop></propfind>"#,
    ),
    (
        "PROPFIND",
        r#"<propfind xmlns="DAV:"><allprop/></propfind>"#,
    ),
    (
        "REPORT",
        r#"<C:calendar-query xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><prop><getetag/><C:calendar-data/></prop><C:filter><C:comp-filter name="VCALENDAR"><C:comp-filter name="VEVENT"/></C:comp-filter></C:filter></C:calendar-query>"#,
    ),
    (
        "REPORT",
        r#"<sync-collection xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><sync-token/><sync-level>1</sync-level><prop><C:calendar-data/></prop></sync-collection>"#,
    ),
];

/// Everything that `who` can find out about a calendar and one event in it.
fn everything(who: &Person, at: &str, id: &str) -> Vec<(String, String)> {
    let window = json!({ "from": "2026-12-20", "to": "2027-01-10" });
    let part = |kind: &str| format!("{at}#{kind}/{id}");
    let numbers: Vec<i64> = (0..100).collect();
    let call = |action: &str| json!({ "ref": at, "action": action, "input": window });
    let mut asks = vec![
        ("call", call("look")),
        ("call", call("busy")),
        (
            "call",
            json!({ "ref": at, "action": "open", "on": id, "input": {} }),
        ),
        ("activity", json!({ "under": at })),
        ("history", json!({ "ref": at })),
        ("history", json!({ "ref": part("event") })),
        ("record_changes", json!({ "ref": at, "after": 0 })),
        ("changes", json!({ "after": 0 })),
        ("notices", json!({})),
        ("undo", json!({ "changes": numbers, "preview": true })),
        ("get_record", json!({ "ref": part("event") })),
        ("read", json!({ "ref": part("event") })),
        ("read", json!({ "ref": at })),
    ];
    let kinds = [
        "event", "change", "guest", "answer", "detail", "reminder", "letter",
    ];
    for kind in kinds {
        asks.push(("query", json!({ "ref": at, "query": { "kind": kind } })));
    }
    let asks = asks.into_iter().map(|(op, input)| {
        let got = who.run(op, input.clone());
        (format!("{op} {input}"), got.text)
    });
    let mut out: Vec<_> = asks.collect();
    let phone = who.connect("key", "read");
    for (method, body) in ASKS {
        let got = dav(&phone, method, &shelf(at), body);
        assert_eq!(got.status, 207, "{got:?}");
        out.push((format!("{method} {body}"), got.text));
    }
    let file = format!("{}{id}.ics", shelf(at));
    out.push((format!("GET {file}"), dav(&phone, "GET", &file, "").text));
    out
}

/// "Others see Busy and when. A private event has no guests, because everybody
/// could see who comes." The phone of Dana has private events with everything in
/// them that a file can have.
#[test]
fn a_private_event_from_a_phone_says_busy_and_nothing_else() {
    let (_server, sam) = start();
    let (dana, lee) = (person(&sam, "Dana"), person(&sam, "Lee"));
    let at = sam.make("/", "team", "calendar", json!({}));
    sam.share(&at, &dana, "write");
    sam.share(&at, &lee, "read");
    let phone = dana.connect("key", "write");
    let lines = "SUMMARY:zebra1\nLOCATION:zebra2\nDESCRIPTION:zebra3\nURL:https://zebra4.example/\n\
        CATEGORIES:zebra5\nCOMMENT:zebra6\nCONTACT:zebra7\nRESOURCES:zebra8\nGEO:52.1;4.2\n\
        ATTACH:https://zebra9.example/a.pdf\nX-ALT-DESC:zebra10\nCONFERENCE:https://zebra11.example/\n\
        X-APPLE-STRUCTURED-LOCATION;VALUE=URI;X-TITLE=zebra12:geo:52.1,4.2\nCOLOR:red\n\
        ORGANIZER;CN=zebra13:mailto:zebra14@law.example\n\
        ATTENDEE;CN=zebra15;PARTSTAT=ACCEPTED:mailto:zebra16@law.example\n\
        BEGIN:VALARM\nACTION:DISPLAY\nDESCRIPTION:zebra17\nTRIGGER:-PT15M\nEND:VALARM\n";
    let mut wrong = Vec::new();
    for (name, class) in [("one", "PRIVATE"), ("two", "CONFIDENTIAL")] {
        // One of its days has words of its own.
        let only = "END:VEVENT\nBEGIN:VEVENT\nUID:NAME\nDTSTAMP:20261224T100000Z\n\
            RECURRENCE-ID:20261229T120000Z\nDTSTART:20261229T150000Z\nDTEND:20261229T160000Z\n\
            SUMMARY:zebra18\nLOCATION:zebra19\nATTENDEE;CN=zebra20:mailto:zebra21@law.example\n";
        let only = only.replace("NAME", name);
        let file = event(
            name,
            &format!("CLASS:{class}\n{lines}{only}CLASS:{class}\n"),
        );
        let path = format!("{}{name}.ics", shelf(&at));
        let put = dav(&phone, "PUT", &path, &file);
        assert_eq!(put.status, 201, "{put:?}");
        let own = dav(&phone, "GET", &path, "");
        assert!(
            own.text.contains("zebra1") && own.text.contains("zebra18"),
            "{own:?}"
        );
        for (who, by) in [(&sam, "Sam"), (&lee, "Lee")] {
            for (ask, got) in everything(who, &at, name) {
                let words = got.split("zebra").skip(1);
                let digits = |rest: &str| rest.chars().take_while(char::is_ascii_digit).collect();
                let mut found: Vec<String> = words.map(digits).collect();
                found.sort();
                found.dedup();
                if !found.is_empty() {
                    let ask = ask.chars().take(110).collect::<String>();
                    wrong.push(format!("{class}, {by}: zebra {found:?} by {ask}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Dana's phone makes an event private that had guests. A guest is a record of
/// its own, and that one is gone. Nobody else gets it back, by asking for how it
/// was. Kim, who has Write, undoes every step there was, also those from before.
#[test]
fn guests_of_an_event_that_became_private_are_private_too() {
    let (_server, sam) = start();
    let (dana, lee) = (person(&sam, "Dana"), person(&sam, "Lee"));
    let at = sam.make("/", "team", "calendar", json!({}));
    let kim = person(&sam, "Kim");
    sam.share(&at, &dana, "write");
    sam.share(&at, &kim, "write");
    sam.share(&at, &lee, "read");
    let phone = dana.connect("key", "write");
    let path = format!("{}one.ics", shelf(&at));
    let people = "ORGANIZER;CN=zebra:mailto:zebra@law.example\n\
        ATTENDEE;CN=zebra;PARTSTAT=ACCEPTED:mailto:zebra@law.example\n";
    let first = "LOCATION:zebra\nATTENDEE:mailto:max@zebra.example\n";
    for (more, status) in [(first, 201), ("", 204), ("CLASS:PRIVATE\n", 204)] {
        let file = event("one", &format!("SUMMARY:Dinner\n{people}{more}"));
        let put = dav(&phone, "PUT", &path, &file);
        assert_eq!(put.status, status, "{put:?}");
        // Who said yes is somebody who comes, and a letter to whoever invited
        // waits. Both have to go as well.
        if status == 201 {
            let yes = json!({ "answer": "yes" });
            kim.ok(
                "call",
                json!({ "ref": at, "action": "answer", "on": "one", "input": yes }),
            );
        }
    }
    // A long line goes on in the next one.
    let own = dav(&phone, "GET", &path, "").text.replace("\r\n ", "");
    assert_eq!(own.matches("zebra@law.example").count(), 2, "{own}");
    let mut wrong = Vec::new();
    for (who, name) in [(&sam, "Sam"), (&lee, "Lee")] {
        let guest = format!("{at}#guest/one_zebra@law.example");
        let mut found = everything(who, &at, "one");
        for (op, input) in [
            ("history", json!({ "ref": guest })),
            ("get_record", json!({ "ref": guest })),
            ("read", json!({ "ref": guest })),
        ] {
            found.push((op.to_owned(), who.run(op, input).text));
        }
        for rev in 0..=40 {
            for of in [&guest, &format!("{at}#event/one")] {
                let ask = json!({ "ref": of, "rev": rev });
                found.push((format!("read {ask}"), who.run("read", ask).text));
            }
        }
        for (ask, got) in found {
            // The ID that was asked for may come back in the answer.
            if got.replace("one_zebra@law.example", "").contains("zebra") {
                let (ask, got): (String, String) = (
                    ask.chars().take(110).collect(),
                    got.chars().take(400).collect(),
                );
                wrong.push(format!("{name} by {ask}: {got}"));
            }
        }
    }
    for change in (0..=60).rev() {
        let undone = kim.run("undo", json!({ "changes": [change] })).text;
        for kind in ["event", "guest", "answer", "letter"] {
            let ask = json!({ "ref": at, "query": { "kind": kind } });
            let got = kim.run("query", ask).text;
            if ["zebra", "Dinner", &kim.id]
                .iter()
                .any(|word| got.contains(word))
            {
                wrong.push(format!("Kim by undoing {change}: {got}, {undone}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Everybody answers for themselves. Lee may change events, and saves a file in
/// which Kim has said yes to all of it, or to one day of it.
#[test]
fn a_phone_does_not_answer_for_somebody_else() {
    let (_server, sam) = start();
    let (lee, kim) = (person(&sam, "Lee"), person(&sam, "Kim"));
    let at = sam.make("/", "team", "calendar", json!({}));
    sam.share(&at, &lee, "write");
    sam.share(&at, &kim, "read");
    let phone = lee.connect("key", "write");
    let guest = |said: &str| {
        let id = &kim.id;
        format!("ATTENDEE;CN=Kim;X-NBK-USER={id};PARTSTAT={said}:urn:nbk:user:{id}\n")
    };
    let one_day = |name: &str| {
        format!(
            "SUMMARY:Night shift\n{}END:VEVENT\nBEGIN:VEVENT\nUID:{name}\n\
             DTSTAMP:20261224T100000Z\nRECURRENCE-ID:20261229T120000Z\n\
             DTSTART:20261229T120000Z\nDTEND:20261229T130000Z\nSUMMARY:Night shift\n{}",
            guest("NEEDS-ACTION"),
            guest("ACCEPTED")
        )
    };
    let all = format!("SUMMARY:Night shift\n{}", guest("ACCEPTED"));
    let mut wrong = Vec::new();
    let mut save = |how: &str, name: &str, file: &str| {
        let put = dav(&phone, "PUT", &format!("{}{name}.ics", shelf(&at)), file);
        assert!(put.status < 300, "{how}: {put:?}");
        let ask = json!({ "ref": at, "query": { "kind": "answer" } });
        let answers = sam.ok("query", ask)["items"].clone();
        let mut answers = answers.as_array().unwrap().iter();
        let forged = answers.find(|one| {
            let fields = &one["fields"];
            fields["event"] == name && fields["user"] == kim.id.as_str()
        });
        if let Some(forged) = forged {
            wrong.push(format!("{how}: {forged}"));
        }
    };
    save("a new one, all of it", "one", &event("one", &all));
    save("a new one, one day", "two", &event("two", &one_day("two")));
    let plain = format!("SUMMARY:Night shift\n{}", guest("NEEDS-ACTION"));
    save("before", "three", &event("three", &plain));
    save("changed, all of it", "three", &event("three", &all));
    save(
        "changed, one day",
        "three",
        &event("three", &one_day("three")),
    );
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Kim said no. Lee does not make a yes of it.
#[test]
fn a_phone_does_not_take_back_what_somebody_answered() {
    let (_server, sam) = start();
    let (lee, kim) = (person(&sam, "Lee"), person(&sam, "Kim"));
    let at = sam.make("/", "team", "calendar", json!({}));
    sam.share(&at, &lee, "write");
    sam.share(&at, &kim, "read");
    let phone = lee.connect("key", "write");
    let path = format!("{}one.ics", shelf(&at));
    let id = &kim.id;
    let guest = |said: &str| {
        let guest = format!("ATTENDEE;CN=Kim;X-NBK-USER={id};PARTSTAT={said}:urn:nbk:user:{id}\n");
        event("one", &format!("SUMMARY:Night shift\n{guest}"))
    };
    assert_eq!(
        dav(&phone, "PUT", &path, &guest("NEEDS-ACTION")).status,
        201
    );
    let no = json!({ "answer": "no", "note": "I am ill" });
    kim.ok(
        "call",
        json!({ "ref": at, "action": "answer", "on": "one", "input": no }),
    );
    let answers = || {
        let ask = json!({ "ref": at, "query": { "kind": "answer" } });
        let all = sam.ok("query", ask)["items"].clone();
        let all = all.as_array().unwrap().iter();
        let all = all.map(|one| one["fields"]["answer"].clone());
        all.collect::<Vec<_>>()
    };
    assert_eq!(answers(), ["no"]);
    let mut wrong = Vec::new();
    for said in ["ACCEPTED", "NEEDS-ACTION"] {
        let put = dav(&phone, "PUT", &path, &guest(said));
        if answers() != ["no"] {
            wrong.push(format!("{said}: {:?}, {put:?}", answers()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A phone sends an event slowly. By the time all of it is here, its time is
/// over.
#[test]
fn a_slow_phone_does_not_outlast_access() {
    let (_server, sam) = start();
    let at = sam.make("/", "team", "calendar", json!({}));
    let names = ["Dana", "Lee", "Kim", "Max"];
    let people = names.map(|name| person(&sam, name));
    let phones = people.each_ref().map(|who| {
        sam.share(&at, who, "write");
        let new = json!({ "name": "A phone", "kind": "key", "level": "write" });
        let made = who.ok("connect", new);
        let key = made["key"].as_str().unwrap().to_owned();
        (basic(&who.id, &key), made["connection"]["id"].clone())
    });
    let host = sam.address.trim_start_matches("http://");
    let slow: Vec<_> = phones
        .iter()
        .zip(names)
        .map(|((sign, _), name)| {
            let file = event(name, "SUMMARY:too late\n");
            let mut line = TcpStream::connect(host).unwrap();
            let head = format!(
                "PUT {}{name}.ics HTTP/1.1\r\nhost: {host}\r\nauthorization: {sign}\r\n\
                 content-length: {}\r\nconnection: close\r\n\r\n",
                shelf(&at),
                file.len()
            );
            let (first, rest) = file.split_at(40);
            line.write_all(format!("{head}{first}").as_bytes()).unwrap();
            (name, line, rest.to_owned())
        })
        .collect();
    std::thread::sleep(Duration::from_millis(500));
    let [dana, lee, kim, max] = &people;
    dana.ok("set_connection", json!({ "id": phones[0].1, "on": false }));
    sam.ok("unshare", json!({ "ref": at, "user": lee.id }));
    sam.ok("turn_avatar", json!({ "user": kim.id, "on": false }));
    sam.share(&at, max, "read");
    for (name, mut line, rest) in slow {
        line.write_all(rest.as_bytes()).unwrap();
        let mut got = String::new();
        line.read_to_string(&mut got).unwrap();
        assert!(!got.starts_with("HTTP/1.1 2"), "{name}: {got}");
    }
    let ask = json!({ "ref": at, "query": { "kind": "event" } });
    let left = sam.ok("query", ask)["items"].clone();
    assert_eq!(left, json!([]));
}

/// A key that only reads changes nothing, and one for a single calendar finds and
/// changes only that one. Both are Sam's, who may do everything.
#[test]
fn a_small_key_stays_small_on_a_phone() {
    let (_server, sam) = start();
    let open = sam.make("/", "open", "calendar", json!({}));
    let shut = sam.make("/", "zebra", "calendar", json!({}));
    let all = sam.connect("key", "write");
    for at in [&open, &shut] {
        let path = format!("{}one.ics", shelf(at));
        let put = dav(&all, "PUT", &path, &event("one", "SUMMARY:zebra\n"));
        assert_eq!(put.status, 201, "{put:?}");
    }
    let small = json!({ "name": "A phone", "kind": "key", "level": "write", "only": [open] });
    let small = Person {
        key: sam.ok("connect", small)["key"].as_str().unwrap().to_owned(),
        ..sam.clone()
    };
    let reads = sam.connect("key", "read");
    let state = |at: &str| {
        let changes = sam.ok("record_changes", json!({ "ref": at, "after": 0 }));
        let entry = sam.ok("get", json!({ "ref": at }));
        let look = json!({ "ref": at, "query": { "kind": "mine" } });
        (changes, entry, sam.run("query", look).text)
    };
    let nodes = || {
        let all = sam.ok("find", json!({}))["items"].clone();
        all.as_array().unwrap().len()
    };
    let before = (state(&open), state(&shut), nodes());
    let color = r#"<propertyupdate xmlns="DAV:"><set><prop><displayname>mine</displayname><c xmlns="http://apple.com/ns/ical/">#FF0000FF</c></prop></set></propertyupdate>"#;
    let color = color
        .replace("<c xmlns", "<calendar-color xmlns")
        .replace("</c>", "</calendar-color>");
    let make = r#"<C:mkcalendar xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><set><prop><displayname>new</displayname></prop></set></C:mkcalendar>"#;
    let both = format!("{}one.ics", shelf(&shut));
    let links = format!(
        r#"<C:calendar-multiget xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><prop><C:calendar-data/></prop><href>{both}</href><href>{}{both}</href></C:calendar-multiget>"#,
        sam.address
    );
    let mut wrong = Vec::new();
    for (name, phone, at) in [("reads", &reads, &open), ("small", &small, &shut)] {
        let (all, one) = (shelf(at), format!("{}one.ics", shelf(at)));
        let new = event("one", "SUMMARY:mine\n");
        for (method, path, body) in [
            ("PUT", &one, &*new),
            (
                "PUT",
                &format!("{all}two.ics"),
                &event("two", "SUMMARY:mine\n"),
            ),
            ("DELETE", &one, ""),
            ("DELETE", &all, ""),
            ("PROPPATCH", &all, &color),
            ("MKCALENDAR", &"/dav/calendars/nabc/".to_owned(), make),
            ("MKCALENDAR", &all, make),
            ("MOVE", &one, ""),
            ("POST", &all, &new),
        ] {
            let got = dav(phone, method, path, body);
            let refused = !(200..300).contains(&got.status)
                || (got.status == 207 && !got.text.contains(" 200 "));
            if !refused {
                wrong.push(format!("{name}, {method} {path}: {got:?}"));
            }
        }
    }
    if (state(&open), state(&shut), nodes()) != before {
        wrong.push("something changed".into());
    }
    for (method, body) in ASKS.into_iter().chain([("REPORT", &*links)]) {
        for path in ["/dav/", "/dav/me/", "/dav/calendars/", &shelf(&shut), &both] {
            let got = dav(&small, method, path, body);
            if got.text.contains("zebra") {
                wrong.push(format!("{method} {path}: {got:?}"));
            }
        }
    }
    let got = dav(&small, "REPORT", &shelf(&open), &links);
    if got.status != 207 || got.text.contains("SUMMARY") {
        wrong.push(format!("by a link: {got:?}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// "Who opened what, when, from which app or AI." Claude reads everything in a
/// calendar and a channel, in each way there is. Sam can see that every time.
#[test]
fn nobody_reads_all_of_it_unseen() {
    let ways: [(&str, &str, Value); 6] = [
        ("calendar", "query", json!({ "query": { "kind": "event" } })),
        ("calendar", "record_changes", json!({ "after": 0 })),
        (
            "calendar",
            "call",
            json!({ "action": "look", "input": { "from": "2026-12-20", "to": "2027-01-10" } }),
        ),
        (
            "channel",
            "query",
            json!({ "query": { "kind": "message" } }),
        ),
        ("channel", "record_changes", json!({ "after": 0 })),
        ("text", "read", json!({})),
    ];
    let (_server, sam) = start();
    let mut wrong = Vec::new();
    for (n, (kind, op, more)) in ways.into_iter().enumerate() {
        let at = match kind {
            "text" => {
                let new = json!({ "in": "/", "name": format!("{n}.md"), "text": "zebra" });
                sam.ok("create", new)["entry"]["ref"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            }
            kind => sam.make("/", &n.to_string(), kind, json!({})),
        };
        match kind {
            "calendar" => {
                let input = json!({ "title": "zebra", "start": "2026-12-28T12:00" });
                sam.ok(
                    "call",
                    json!({ "ref": at, "action": "add", "input": input }),
                );
            }
            "channel" => {
                let input = json!({ "text": "zebra" });
                sam.ok(
                    "call",
                    json!({ "ref": at, "action": "send", "input": input }),
                );
            }
            _ => {}
        }
        let ai = person(&sam, &format!("Person{n}"));
        sam.share(&at, &ai, "read");
        let ai = ai.connect("mcp", "admin");
        let mut input = json!({ "ref": at });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let got = ai.run(op, input);
        assert!(
            got.status == 200 && got.text.contains("zebra"),
            "{kind} {op}: {got:?}"
        );
        let seen = sam.ok("opened", json!({ "ref": at })).to_string();
        if !seen.contains(&ai.id) {
            wrong.push(format!("{kind} by {op}: {seen}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "nothing in the log:\n{}",
        wrong.join("\n")
    );
}
