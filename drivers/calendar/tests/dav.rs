//! CalDAV, with requests in the shape that real clients send them.

use nbk_calendar::Calendars;
use nbk_calendar::dav::{Calendar, Dav, Shelf, Someone};
use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::{Arc, Mutex};

/// One calendar, for one person.
struct Room {
    rig: Rig,
    driver: Calendars,
    user: &'static str,
    level: Level,
    color: Mutex<Option<(u16, u8)>>,
}

#[async_trait]
impl Shelf for Room {
    fn me(&self) -> Someone {
        Someone {
            id: self.user.into(),
            name: self.user.to_uppercase(),
            email: format!("{}@example.com", self.user),
        }
    }
    async fn calendars(&self) -> Result<Vec<Calendar>> {
        let cx = self.rig.cx(self.user, self.level);
        let mut revision = 0;
        for kind in [
            "event", "change", "guest", "answer", "mine", "feed", "letter", "reminder", "detail",
        ] {
            for moved in cx.changed(kind, 0, 100_000).await.unwrap_or_default() {
                revision = revision.max(moved.rev);
            }
        }
        Ok(vec![Calendar {
            id: "node1".into(),
            name: "Work & <play>".into(),
            level: self.level,
            revision,
            color: *self.color.lock().unwrap(),
        }])
    }
    async fn ask(&self, id: &str, ask: Ask) -> Result<Answer> {
        if id != "node1" {
            return Err(Error::not_found(id));
        }
        // The core asks for the level first, and calls the driver after that.
        let needs = self.driver.answers(&ask);
        let needs = needs.ok_or_else(|| Error::unsupported("this request"))?;
        assert_eq!(needs, Level::Read);
        let mut cx = self.rig.cx(self.user, self.level);
        cx.node.name = "Work & <play>".into();
        self.driver.answer(&cx, ask).await
    }
    async fn call(&self, id: &str, action: &str, input: Value) -> Result<Value> {
        if id != "node1" {
            return Err(Error::not_found(id));
        }
        self.rig
            .act_as(self.user, self.level, action, None, input)
            .await
    }
    async fn make(&self, _: &str, _: &str) -> Result<String> {
        Ok("node1".into())
    }
    async fn rename(&self, _: &str, _: &str) -> Result<()> {
        if self.level < Level::Admin {
            Err(Error::NoAccess {
                needs: Level::Admin,
            })
        } else {
            Ok(())
        }
    }
    async fn paint(&self, _: &str, hue: u16, saturation: u8) -> Result<()> {
        *self.color.lock().unwrap() = Some((hue, saturation));
        Ok(())
    }
    async fn remove(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

async fn room(user: &'static str, level: Level) -> Room {
    let rig = Rig::create(Arc::new(Calendars::default()), "calendar", Value::Null)
        .await
        .unwrap();
    rig.give(user, Some(level));
    Room {
        rig,
        driver: Calendars::default(),
        user,
        level,
        color: Mutex::default(),
    }
}

struct Got {
    status: u16,
    headers: Vec<(String, String)>,
    text: String,
}

impl Got {
    fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map_or("", |(_, v)| v)
    }
    /// The first text between two tags, whatever is in front of their name.
    fn value(&self, tag: &str) -> String {
        let start = self
            .text
            .find(&format!(":{tag}>"))
            .unwrap_or_else(|| panic!("no {tag} in {}", self.text));
        let rest = &self.text[start + tag.len() + 2..];
        rest[..rest.find("</").unwrap()].to_owned()
    }
}

async fn ask(
    dav: &Dav,
    room: &Room,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Got {
    let ask = Ask {
        method: method.into(),
        path: path.into(),
        query: String::new(),
        headers: headers
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect(),
        body: Body::of(body.to_owned()),
    };
    let mut answer = dav.answer(room, ask).await;
    let mut bytes = Vec::new();
    tokio::io::copy(&mut answer.body.from, &mut bytes)
        .await
        .unwrap();
    Got {
        status: answer.status,
        headers: answer.headers,
        text: String::from_utf8(bytes).unwrap(),
    }
}

fn dav() -> Dav {
    Dav::new("/dav")
}

fn event(uid: &str, start: &str, more: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nCALSCALE:GREGORIAN\r\nPRODID:-//Apple Inc.//macOS 27.2//EN\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n\
         CREATED:20261224T100000Z\r\nDTSTAMP:20261224T100000Z\r\nDTSTART;TZID=Europe/Amsterdam:{start}\r\nDURATION:PT1H\r\n\
         SEQUENCE:0\r\nSUMMARY:Dinner\r\nTRANSP:OPAQUE\r\nUID:{uid}\r\n{more}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

const NAME: &str = "/calendars/node1/6F1C2D3E-0000-4000-8000-00000000AAAA.ics";
const UID: &str = "6F1C2D3E-0000-4000-8000-00000000AAAA";

/// What Apple's Calendar on a Mac asks when somebody adds an account.
#[tokio::test]
async fn a_mac_finds_its_way() {
    let (dav, room) = (dav(), room("sam", Level::Admin).await);
    let who = r#"<?xml version="1.0" encoding="UTF-8"?>
<A:propfind xmlns:A="DAV:"><A:prop><A:current-user-principal/><A:principal-URL/><A:resourcetype/></A:prop></A:propfind>"#;
    let agent = ("user-agent", "macOS/27.2 (26C100) dataaccessd/1.0");
    let got = ask(&dav, &room, "PROPFIND", "/", &[("depth", "0"), agent], who).await;
    assert_eq!(
        (got.status, got.header("content-type")),
        (207, "application/xml; charset=utf-8")
    );
    assert!(got.header("dav").contains("calendar-access"));
    assert_eq!(got.value("current-user-principal"), "<D:href>/dav/me/");

    let home = r#"<?xml version="1.0" encoding="UTF-8"?>
<A:propfind xmlns:A="DAV:"><A:prop><B:calendar-home-set xmlns:B="urn:ietf:params:xml:ns:caldav"/><B:calendar-user-address-set xmlns:B="urn:ietf:params:xml:ns:caldav"/><A:current-user-principal/><A:displayname/><C:dropbox-home-URL xmlns:C="http://calendarserver.org/ns/"/><C:email-address-set xmlns:C="http://calendarserver.org/ns/"/><B:schedule-inbox-URL xmlns:B="urn:ietf:params:xml:ns:caldav"/><B:schedule-outbox-URL xmlns:B="urn:ietf:params:xml:ns:caldav"/><A:supported-report-set/></A:prop></A:propfind>"#;
    let got = ask(
        &dav,
        &room,
        "PROPFIND",
        "/me/",
        &[("depth", "0"), agent],
        home,
    )
    .await;
    assert_eq!(got.value("calendar-home-set"), "<D:href>/dav/calendars/");
    assert!(got.text.contains("mailto:sam@example.com"));
    // What there is none of is said, and not left out.
    let missing = got
        .text
        .split("<D:propstat>")
        .find(|p| p.contains("404"))
        .unwrap();
    assert!(
        missing.contains("schedule-inbox-URL") && missing.contains("dropbox-home-URL"),
        "{}",
        got.text
    );

    let list = r#"<?xml version="1.0" encoding="UTF-8"?>
<A:propfind xmlns:A="DAV:"><A:prop><A:add-member/><C:allowed-sharing-modes xmlns:C="http://calendarserver.org/ns/"/><D:autoprovisioned xmlns:D="http://apple.com/ns/ical/"/><D:calendar-color xmlns:D="http://apple.com/ns/ical/"/><D:calendar-order xmlns:D="http://apple.com/ns/ical/"/><A:current-user-privilege-set/><A:displayname/><C:getctag xmlns:C="http://calendarserver.org/ns/"/><A:owner/><A:resourcetype/><B:supported-calendar-component-set xmlns:B="urn:ietf:params:xml:ns:caldav"/><A:supported-report-set/><A:sync-token/></A:prop></A:propfind>"#;
    let got = ask(
        &dav,
        &room,
        "PROPFIND",
        "/calendars/",
        &[("depth", "1"), agent],
        list,
    )
    .await;
    assert_eq!(got.text.matches("<D:response>").count(), 2);
    assert!(
        got.text
            .contains("<D:displayname>Work &amp; &lt;play&gt;</D:displayname>")
    );
    assert!(
        got.text.contains("<C:calendar/>")
            && got.text.contains("<D:sync-collection/>")
            && got.text.contains("<D:write/>")
    );

    let color = r##"<?xml version="1.0" encoding="UTF-8"?>
<A:propertyupdate xmlns:A="DAV:"><A:set><A:prop><D:calendar-color xmlns:D="http://apple.com/ns/ical/" symbolic-color="purple">#AF52DEFF</D:calendar-color></A:prop></A:set></A:propertyupdate>"##;
    let got = ask(
        &dav,
        &room,
        "PROPPATCH",
        "/calendars/node1/",
        &[agent],
        color,
    )
    .await;
    assert!(got.text.contains("200 OK"), "{}", got.text);
    assert_eq!(*room.color.lock().unwrap(), Some((292, 78)));
    let got = ask(
        &dav,
        &room,
        "PROPFIND",
        "/calendars/node1/",
        &[("depth", "0"), agent],
        list,
    )
    .await;
    assert_eq!(got.value("calendar-color"), "#AF52DEFF");
    assert_eq!(
        ask(&dav, &room, "OPTIONS", "/calendars/node1/", &[agent], "")
            .await
            .status,
        200
    );
}

const SYNC: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<A:sync-collection xmlns:A="DAV:"><A:sync-token>TOKEN</A:sync-token><A:sync-level>1</A:sync-level><A:prop><A:getcontenttype/><A:getetag/></A:prop></A:sync-collection>"#;

async fn sync(dav: &Dav, room: &Room, token: &str) -> (Vec<(String, bool)>, String) {
    let got = ask(
        dav,
        room,
        "REPORT",
        "/calendars/node1/",
        &[("depth", "1")],
        &SYNC.replace("TOKEN", token),
    )
    .await;
    assert_eq!(got.status, 207, "{}", got.text);
    let one = |part: &str| {
        let href = part
            .split("<D:href>")
            .nth(1)
            .unwrap()
            .split('<')
            .next()
            .unwrap();
        (
            href.rsplit('/').next().unwrap().to_owned(),
            !part.contains("404"),
        )
    };
    let all = got.text.split("<D:response>").skip(1).map(one).collect();
    (all, got.value("sync-token"))
}

/// An iPhone adds an event, changes it, and hears what others did.
#[tokio::test]
async fn a_phone_stays_in_step() {
    let (dav, room) = (dav(), room("sam", Level::Admin).await);
    let file = "6F1C2D3E-0000-4000-8000-00000000AAAA.ics";
    let (all, start) = sync(&dav, &room, "").await;
    assert!(all.is_empty());

    let kind = ("content-type", "text/calendar");
    let new = event(UID, "20261231T180000", "RRULE:FREQ=WEEKLY\r\n");
    let got = ask(
        &dav,
        &room,
        "PUT",
        NAME,
        &[kind, ("if-none-match", "*")],
        &new,
    )
    .await;
    assert_eq!((got.status, got.header("etag")), (201, ""));
    let got = ask(
        &dav,
        &room,
        "PUT",
        NAME,
        &[kind, ("if-none-match", "*")],
        &new,
    )
    .await;
    assert_eq!(got.status, 412);
    let (all, first) = sync(&dav, &room, &start).await;
    assert_eq!(all, [(file.to_owned(), true)]);
    assert!(sync(&dav, &room, &first).await.0.is_empty());

    // It asks for what it just sent, as we have it.
    let many = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<B:calendar-multiget xmlns:B="urn:ietf:params:xml:ns:caldav"><A:prop xmlns:A="DAV:"><A:getetag/><B:calendar-data/></A:prop><A:href xmlns:A="DAV:">/dav{NAME}</A:href><A:href xmlns:A="DAV:">https://cal.example.com/dav/calendars/node1/gone.ics</A:href><A:href xmlns:A="DAV:">/etc/passwd</A:href></B:calendar-multiget>"#
    );
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[("depth", "1")],
        &many,
    )
    .await;
    assert!(
        got.text.contains("RRULE:FREQ=WEEKLY") && got.text.matches("404 Not Found").count() == 2,
        "{}",
        got.text
    );
    let there = ask(&dav, &room, "GET", NAME, &[], "").await;
    let version = there.header("etag").to_owned();
    assert_eq!(got.value("getetag"), version.replace('"', "&quot;"));
    let again = ask(&dav, &room, "GET", NAME, &[("if-none-match", &version)], "").await;
    assert_eq!((again.status, again.text.as_str()), (304, ""));

    // Somebody else changes one time of it here, and Sam says yes to it.
    let id = room.rig.records("event")[0].id.clone();
    let patch = json!({ "key": "20270107", "title": "Late dinner" });
    room.rig
        .act(Level::Write, "change", Some(&id), patch)
        .await
        .unwrap();
    let (all, second) = sync(&dav, &room, &first).await;
    assert_eq!(all, [(file.to_owned(), true)]);
    let got = ask(
        &dav,
        &room,
        "PUT",
        NAME,
        &[kind, ("if-match", &version)],
        &new,
    )
    .await;
    assert_eq!(
        got.status, 412,
        "the phone did not know, and would have undone it"
    );

    // Now it does, and stops the series the way Apple does: "this and later".
    let there = ask(&dav, &room, "GET", NAME, &[], "").await;
    assert!(there.text.contains("Late dinner"));
    let shorter = there.text.replace(
        "RRULE:FREQ=WEEKLY",
        "RRULE:FREQ=WEEKLY;UNTIL=20270113T225959Z",
    );
    let got = ask(
        &dav,
        &room,
        "PUT",
        NAME,
        &[kind, ("if-match", there.header("etag"))],
        &shorter,
    )
    .await;
    assert_eq!(got.status, 204);
    let rest = "/calendars/node1/BBBB.ics";
    ask(
        &dav,
        &room,
        "PUT",
        rest,
        &[kind, ("if-none-match", "*")],
        &event("BBBB", "20270114T190000", "RRULE:FREQ=WEEKLY\r\n"),
    )
    .await;
    let input = json!({ "from": "2026-12-31", "to": "2027-01-28", "zone": "Europe/Amsterdam" });
    let seen = room
        .rig
        .act(Level::Read, "look", None, input)
        .await
        .unwrap();
    let seen: Vec<_> = seen["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            format!(
                "{} {}",
                &e["from"].as_str().unwrap()[..16],
                e["title"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            "2026-12-31T18:00 Dinner",
            "2027-01-07T18:00 Late dinner",
            "2027-01-14T19:00 Dinner",
            "2027-01-21T19:00 Dinner"
        ]
    );

    let got = ask(&dav, &room, "DELETE", NAME, &[("if-match", "\"old\"")], "").await;
    assert_eq!(got.status, 412);
    assert_eq!(ask(&dav, &room, "DELETE", NAME, &[], "").await.status, 204);
    let (mut all, _) = sync(&dav, &room, &second).await;
    all.sort();
    assert_eq!(
        all,
        [(file.to_owned(), false), ("BBBB.ics".to_owned(), true)]
    );
    // A token of another life, as after a backup was put back.
    for wrong in [
        "urn:nbk:sync:999999",
        "urn:nbk:sync:-1",
        "http://sabre.io/ns/sync/5",
    ] {
        let got = ask(
            &dav,
            &room,
            "REPORT",
            "/calendars/node1/",
            &[],
            &SYNC.replace("TOKEN", wrong),
        )
        .await;
        assert!(
            got.status == 403 && got.text.contains("valid-sync-token"),
            "{wrong}: {}",
            got.text
        );
    }
}

/// What DAVx5 and Thunderbird ask, which is a little different.
#[tokio::test]
async fn other_clients_ask_by_time() {
    let (dav, room) = (dav(), room("sam", Level::Admin).await);
    for (name, start, more) in [
        ("weekly", "20261201T100000", "RRULE:FREQ=WEEKLY\r\n"),
        ("old", "20200101T100000", ""),
        ("soon", "20261224T200000", ""),
    ] {
        let path = format!("/calendars/node1/{name}.ics");
        assert_eq!(
            ask(&dav, &room, "PUT", &path, &[], &event(name, start, more))
                .await
                .status,
            201
        );
    }
    let query = |filter: &str, data: &str| {
        format!(
            r#"<?xml version='1.0' encoding='UTF-8' ?><CAL:calendar-query xmlns="DAV:" xmlns:CAL="urn:ietf:params:xml:ns:caldav"><prop><getetag /><CAL:calendar-data>{data}</CAL:calendar-data></prop><CAL:filter><CAL:comp-filter name="VCALENDAR">{filter}</CAL:comp-filter></CAL:filter></CAL:calendar-query>"#
        )
    };
    let names = |got: &Got| -> Vec<String> {
        let all = got
            .text
            .split("<D:href>")
            .skip(1)
            .map(|p| p.split('<').next().unwrap());
        let mut all: Vec<_> = all
            .map(|h| {
                h.rsplit('/')
                    .next()
                    .unwrap()
                    .trim_end_matches(".ics")
                    .to_owned()
            })
            .collect();
        all.sort();
        all
    };
    let range = r#"<CAL:comp-filter name="VEVENT"><CAL:time-range start="20261220T000000Z" end="20261227T000000Z"/></CAL:comp-filter>"#;
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[("depth", "1")],
        &query(range, ""),
    )
    .await;
    assert_eq!(names(&got), ["soon", "weekly"]);
    let open = r#"<CAL:comp-filter name="VEVENT"><CAL:time-range start="20260924T000000Z"/></CAL:comp-filter>"#;
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[],
        &query(open, ""),
    )
    .await;
    assert_eq!(names(&got), ["soon", "weekly"]);
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[],
        &query(r#"<CAL:comp-filter name="VTODO"/>"#, ""),
    )
    .await;
    assert!(names(&got).is_empty());
    let uid = r#"<CAL:comp-filter name="VEVENT"><CAL:prop-filter name="UID"><CAL:text-match collation="i;octet">old</CAL:text-match></CAL:prop-filter></CAL:comp-filter>"#;
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[],
        &query(uid, ""),
    )
    .await;
    assert_eq!(names(&got), ["old"]);
    // One that cannot repeat by itself gets each time as an event.
    let each = r#"<CAL:expand start="20261220T000000Z" end="20270103T000000Z"/>"#;
    let two = r#"<CAL:comp-filter name="VEVENT"><CAL:time-range start="20261220T000000Z" end="20270103T000000Z"/></CAL:comp-filter>"#;
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[],
        &query(two, each),
    )
    .await;
    assert!(
        got.text.contains("RECURRENCE-ID:20261222T090000Z")
            && got.text.contains("RECURRENCE-ID:20261229T090000Z"),
        "{}",
        got.text
    );
    assert!(!got.text.contains("RRULE"));
    // Thunderbird lists versions, and looks at the tag of the calendar first.
    let list = r#"<propfind xmlns="DAV:"><prop><getcontenttype/><resourcetype/><getetag/></prop></propfind>"#;
    let got = ask(
        &dav,
        &room,
        "PROPFIND",
        "/calendars/node1/",
        &[("depth", "1")],
        list,
    )
    .await;
    assert_eq!(got.text.matches("<D:getetag>").count(), 3);
    let busy = r#"<C:free-busy-query xmlns:C="urn:ietf:params:xml:ns:caldav"><C:time-range start="20261224T000000Z" end="20261225T000000Z"/></C:free-busy-query>"#;
    let got = ask(
        &dav,
        &room,
        "REPORT",
        "/calendars/node1/",
        &[("depth", "1")],
        busy,
    )
    .await;
    assert!(
        got.text
            .contains("FREEBUSY:20261224T190000Z/20261224T200000Z"),
        "{}",
        got.text
    );
}

#[tokio::test]
async fn reading_is_not_writing_here_either() {
    let (dav, owner) = (dav(), room("sam", Level::Admin).await);
    let secret = event(
        "s",
        "20261231T180000",
        "CLASS:PRIVATE\r\nLOCATION:Hideout\r\n",
    );
    assert_eq!(
        ask(&dav, &owner, "PUT", "/calendars/node1/s.ics", &[], &secret)
            .await
            .status,
        201
    );
    let mine = ask(&dav, &owner, "GET", "/calendars/node1/s.ics", &[], "").await;
    assert!(mine.text.contains("Hideout") && mine.text.contains("SUMMARY:Dinner"));
    // The same calendar for somebody who can only read it.
    let guest = Room {
        driver: Calendars::default(),
        user: "lee",
        level: Level::Read,
        ..owner
    };
    let theirs = ask(&dav, &guest, "GET", "/calendars/node1/s.ics", &[], "").await;
    assert!(
        theirs.text.contains("SUMMARY:Busy")
            && !theirs.text.contains("Hideout")
            && !theirs.text.contains("Dinner"),
        "{}",
        theirs.text
    );
    assert_ne!(mine.header("etag"), theirs.header("etag"));
    let everything = ask(&dav, &guest, "PROPFIND", "/calendars/node1/", &[("depth", "1")], r#"<propfind xmlns="DAV:"><prop><getetag/><c:calendar-data xmlns:c="urn:ietf:params:xml:ns:caldav"/><current-user-privilege-set/></prop></propfind>"#).await;
    assert!(!everything.text.contains("Hideout") && !everything.text.contains("<D:write/>"));
    for (method, path, body) in [
        (
            "PUT",
            "/calendars/node1/new.ics",
            event("new", "20261231T180000", ""),
        ),
        (
            "PUT",
            "/calendars/node1/s.ics",
            event("s", "20261231T190000", ""),
        ),
        ("DELETE", "/calendars/node1/s.ics", String::new()),
    ] {
        let got = ask(&dav, &guest, method, path, &[], &body).await;
        assert!(
            got.status == 403 && got.text.contains("need-privileges"),
            "{method} {path}: {}",
            got.status
        );
    }
}

/// Sam has two devices. What changes on one about a private event is only Sam's,
/// and the other one hears that there is something new.
#[tokio::test]
async fn a_private_change_reaches_the_other_device() {
    let (dav, room) = (dav(), room("sam", Level::Admin).await);
    let secret = |more: &str| event("s", "20261231T180000", &format!("CLASS:PRIVATE\r\n{more}"));
    let path = "/calendars/node1/s.ics";
    let got = ask(&dav, &room, "PUT", path, &[], &secret("")).await;
    assert_eq!(got.status, 201);
    let mut token = sync(&dav, &room, "").await.1;
    for more in [
        "LOCATION:Hideout\r\n",
        "LOCATION:Hideout\r\nATTENDEE:mailto:pat@example.org\r\n",
    ] {
        let got = ask(&dav, &room, "PUT", path, &[], &secret(more)).await;
        assert_eq!(got.status, 204, "{}", got.text);
        let (all, next) = sync(&dav, &room, &token).await;
        assert_eq!(all, [("s.ics".to_owned(), true)], "{more}");
        let got = ask(&dav, &room, "GET", path, &[], "").await;
        assert!(got.text.contains("Hideout"), "{}", got.text);
        let pat = |text: &str| text.contains("pat@example.org");
        assert_eq!(pat(&got.text), pat(more), "{}", got.text);
        token = next;
    }
    assert!(sync(&dav, &room, &token).await.0.is_empty());
}

#[tokio::test]
async fn nonsense_gets_an_error_and_changes_nothing() {
    let (dav, room) = (dav(), room("sam", Level::Admin).await);
    let good = event("a", "20261231T180000", "");
    assert_eq!(
        ask(&dav, &room, "PUT", "/calendars/node1/a.ics", &[], &good)
            .await
            .status,
        201
    );
    let before = room.rig.records("event");
    let two = good.replace(
        "END:VCALENDAR",
        "BEGIN:VEVENT\r\nUID:b\r\nDTSTART:20261224T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR",
    );
    let half = good[..good.len() / 2].to_owned();
    for (method, path, body, status) in [
        ("PUT", "/calendars/node1/b.ics", "hello", 403),
        ("PUT", "/calendars/node1/b.ics", half.as_str(), 403),
        ("PUT", "/calendars/node1/b.ics", two.as_str(), 403),
        // The same event under a second name, and another event under this one.
        ("PUT", "/calendars/node1/b.ics", good.as_str(), 403),
        (
            "PUT",
            "/calendars/node1/a.ics",
            &event("c", "20261231T180000", ""),
            403,
        ),
        ("PUT", "/calendars/node1/", good.as_str(), 405),
        ("PUT", "/calendars/other/a.ics", good.as_str(), 404),
        ("GET", "/calendars/node1/none.ics", "", 404),
        ("GET", "/calendars/node1/../../secret", "", 404),
        ("DELETE", "/calendars/node1/none.ics", "", 404),
        ("PROPFIND", "/calendars/node1/", "<a><b></a>", 400),
        ("REPORT", "/calendars/node1/", "", 400),
        ("REPORT", "/calendars/node1/", "<x xmlns='y'/>", 403),
        ("COPY", "/calendars/node1/a.ics", "", 405),
    ] {
        let got = ask(&dav, &room, method, path, &[], body).await;
        assert_eq!(got.status, status, "{method} {path}: {}", got.text);
        assert_eq!(room.rig.records("event"), before, "{method} {path}");
    }
}
