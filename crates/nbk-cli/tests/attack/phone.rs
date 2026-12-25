//! The same as a calendar app on a phone, over CalDAV, with a name and a key.

use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

/// A name and a key in one word, as in `Basic …`.
fn basic(name: &str, key: &str) -> String {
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
fn dav(who: &Person, method: &str, path: &str, body: &str) -> Got {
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
    sam.ok("turn_user", json!({ "user": kim.id, "on": false }));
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
