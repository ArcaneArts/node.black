//! A calendar app on a phone, from typing in the name of the server on.

use crate::{Person, agent, person, start};
use serde_json::json;

struct Got {
    status: u16,
    /// Where it leads, or which version it is.
    header: String,
    text: String,
}

/// One request of the app, which knows a name and a key.
fn ask(who: &Person, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Got {
    let mut ask = ureq::http::Request::builder()
        .method(method)
        .uri(format!("{}{path}", who.address))
        .header("authorization", who.basic());
    for (name, value) in headers {
        ask = ask.header(*name, *value);
    }
    let ask = ask.body(body.to_owned()).expect("a request");
    let mut got = agent().run(ask).expect("an answer");
    let headers = got.headers();
    let header = headers.get("location").or_else(|| headers.get("etag"));
    let header = header.map(|value| value.to_str().unwrap().to_owned());
    Got {
        status: got.status().as_u16(),
        header: header.unwrap_or_default(),
        text: got.body_mut().read_to_string().expect("text"),
    }
}

impl Person {
    fn basic(&self) -> String {
        use base64::Engine;
        let both = format!("{}:{}", self.handle, self.key);
        let both = base64::engine::general_purpose::STANDARD.encode(both);
        format!("Basic {both}")
    }
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let rest = text.split_once(from);
    let rest = rest.unwrap_or_else(|| panic!("no {from} in {text}")).1;
    rest.split_once(to).expect("an end").0
}

fn props(names: &str) -> String {
    format!(
        r#"<propfind xmlns="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav"><prop>{names}</prop></propfind>"#
    )
}

const DINNER: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//A phone//EN\r\n\
    BEGIN:VEVENT\r\nUID:dinner\r\nDTSTAMP:20261224T100000Z\r\n\
    DTSTART;TZID=Europe/Amsterdam:20261224T190000\r\nDURATION:PT1H\r\n\
    SUMMARY:Dinner on the pier\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn a_phone_finds_the_calendars_and_keeps_up() {
    let (_server, sam) = start();
    let calendar = sam.make("/", "sailing", "calendar");
    let phone = sam.app("Calendar on a phone", "write");

    // From the name of the server to the list of calendars.
    let start = ask(&phone, "PROPFIND", "/.well-known/caldav", &[], "");
    assert_eq!((start.status, &*start.header), (301, "/dav/"));
    let zero = [("depth", "0")];
    let who = props("<current-user-principal/>");
    let who = ask(&phone, "PROPFIND", &start.header, &zero, &who);
    assert_eq!(who.status, 207, "{}", who.text);
    let who = between(
        &who.text,
        "<D:current-user-principal>",
        "</D:current-user-principal>",
    );
    let me = between(who, "<D:href>", "</D:href>").to_owned();
    let home = ask(
        &phone,
        "PROPFIND",
        &me,
        &zero,
        &props("<C:calendar-home-set/>"),
    );
    let home = between(&home.text, "calendar-home-set>", "calendar-home-set>");
    let home = between(home, "<D:href>", "</D:href>").to_owned();
    let list = props("<displayname/><resourcetype/><sync-token/>");
    let list = ask(&phone, "PROPFIND", &home, &[("depth", "1")], &list);
    let at = format!("{home}{}/", &calendar["node:".len()..]);
    assert!(
        list.text.contains(&at) && list.text.contains("sailing"),
        "{}",
        list.text
    );

    // An event from the phone is in the app, and what changes there is on the
    // phone.
    let file = format!("{at}dinner.ics");
    let kind = [("content-type", "text/calendar"), ("if-none-match", "*")];
    let put = ask(&phone, "PUT", &file, &kind, DINNER);
    assert_eq!(put.status, 201, "{}", put.text);
    let days = json!({ "from": "2026-12-24", "to": "2026-12-25", "zone": "Europe/Amsterdam" });
    let look = json!({ "ref": calendar, "action": "look", "input": days });
    let look = sam.ok("call", look);
    let event = &look["reply"]["events"][0];
    assert_eq!(event["title"], "Dinner on the pier");
    let title = json!({ "title": "Supper" });
    sam.ok(
        "call",
        json!({ "ref": calendar, "action": "change", "on": event["id"], "input": title }),
    );
    let got = ask(&phone, "GET", &file, &[], "");
    assert!(got.text.contains("SUMMARY:Supper"), "{}", got.text);
    let sync = r#"<sync-collection xmlns="DAV:"><sync-token/><sync-level>1</sync-level><prop><getetag/></prop></sync-collection>"#;
    let sync = ask(&phone, "REPORT", &at, &[], sync);
    assert!(
        sync.status == 207 && sync.text.contains("dinner.ics") && sync.text.contains("sync-token"),
        "{}",
        sync.text
    );

    // Somebody else has a phone too, and neither finds nor changes any of it.
    let dana = person(&sam, "Dana").app("Calendar", "write");
    let list = ask(
        &dana,
        "PROPFIND",
        &home,
        &[("depth", "1")],
        &props("<displayname/>"),
    );
    assert!(
        list.status == 207 && !list.text.contains("sailing"),
        "{}",
        list.text
    );
    for method in ["GET", "PUT", "DELETE"] {
        let got = ask(&dana, method, &file, &[], DINNER);
        assert_eq!(got.status, 404, "{method}: {}", got.text);
    }

    // A key that only reads.
    let reads = sam.app("A clock on the wall", "read");
    assert_eq!(ask(&reads, "GET", &file, &[], "").status, 200);
    assert_eq!(ask(&reads, "DELETE", &file, &[], "").status, 403);
    let gone = [("if-match", &*got.header)];
    assert_eq!(ask(&phone, "DELETE", &file, &gone, "").status, 204);
    assert_eq!(ask(&phone, "GET", &file, &[], "").status, 404);
}

/// What the Calendar app gives to a phone: a key for the calendars that were
/// chosen, and for nothing else.
#[test]
fn a_key_for_one_calendar_opens_only_that() {
    let (_server, sam) = start();
    let calendar = sam.make("/", "sailing", "calendar");
    let closed = sam.make("/", "money", "calendar");
    let only = json!({ "name": "A phone", "kind": "key", "level": "write", "only": [calendar] });
    let phone = sam.connect(only);
    let list = props("<displayname/>");
    let list = ask(
        &phone,
        "PROPFIND",
        "/dav/calendars/",
        &[("depth", "1")],
        &list,
    );
    assert!(
        list.status == 207 && list.text.contains("sailing") && !list.text.contains("money"),
        "{}",
        list.text
    );
    let file = |calendar: &str| format!("/dav/calendars/{}/dinner.ics", &calendar["node:".len()..]);
    let put = ask(&phone, "PUT", &file(&calendar), &[], DINNER);
    assert_eq!(put.status, 201, "{}", put.text);
    let put = ask(&phone, "PUT", &file(&closed), &[], DINNER);
    assert_eq!(put.status, 404, "{}", put.text);
}
