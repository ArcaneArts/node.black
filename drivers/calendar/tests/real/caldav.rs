//! CalDAV on the real tree, with the shelf that a server lends it.

use crate::stage::Stage;
use nbk_calendar::dav::{Calendar, Dav, Shelf, Someone};
use nbk_core::Caller;
use nbk_driver::*;
use serde_json::from_value;

/// Everything here is done as whoever signed in, so nothing else has to check
/// what they may do.
struct Door<'a> {
    stage: &'a Stage,
    who: &'a Caller,
    me: Someone,
}

/// What the core says, in the words of a driver.
fn told(e: nbk_core::Error) -> Error {
    use nbk_core::Error as Core;
    match e {
        Core::NotFound { what } => Error::NotFound { what },
        Core::NoAccess { needs } => Error::NoAccess { needs },
        Core::BadInput { field, why } => Error::BadInput { field, why },
        Core::Conflict { what, .. } => Error::Conflict { what },
        Core::Unsupported { what } => Error::Unsupported { what },
        Core::Unavailable { what } => Error::Unavailable { what },
        e => Error::broken(e.to_string()),
    }
}

impl Door<'_> {
    async fn run(&self, op: &str, input: Value) -> Result<Value> {
        self.stage.run_as(self.who, op, input).await.map_err(told)
    }
}

#[async_trait]
impl Shelf for Door<'_> {
    fn me(&self) -> Someone {
        self.me.clone()
    }
    async fn calendars(&self) -> Result<Vec<Calendar>> {
        let ask = json!({ "kind": "calendar", "limit": 1000 });
        let found = self.run("find", ask).await?;
        let one = |it: &Value| Calendar {
            id: it["ref"].as_str().unwrap()["node:".len()..].to_owned(),
            name: it["name"].as_str().unwrap().to_owned(),
            level: from_value(it["level"].clone()).unwrap(),
            revision: it["inside"].as_i64().unwrap_or_default(),
            color: from_value(it["look"]["color"].clone())
                .ok()
                .map(|color: nbk_core::Shade| (color.hue, color.saturation)),
        };
        Ok(found["items"].as_array().unwrap().iter().map(one).collect())
    }
    async fn ask(&self, id: &str, ask: Ask) -> Result<Answer> {
        let at = format!("node:{id}");
        let answer = self.stage.answer(self.who, &at, ask).await;
        answer.map_err(told)
    }
    async fn call(&self, id: &str, action: &str, input: Value) -> Result<Value> {
        let call = json!({ "ref": format!("node:{id}"), "action": action, "input": input });
        Ok(self.run("call", call).await?["reply"].clone())
    }
    async fn make(&self, asked: &str, name: &str) -> Result<String> {
        let home = format!("node:{}", self.me.id);
        let mut new = json!({ "in": home, "name": name, "kind": "calendar", "rename": true });
        if asked.parse::<nbk_core::NodeId>().is_ok() {
            new["id"] = asked.into();
        }
        let made = self.run("create", new).await?;
        Ok(made["entry"]["ref"].as_str().unwrap()["node:".len()..].to_owned())
    }
    async fn rename(&self, id: &str, name: &str) -> Result<()> {
        let to = json!({ "ref": format!("node:{id}"), "name": name });
        self.run("move", to).await.map(drop)
    }
    async fn paint(&self, id: &str, hue: u16, saturation: u8) -> Result<()> {
        let color = json!({ "hue": hue, "saturation": saturation });
        let look = json!({ "ref": format!("node:{id}"), "color": color });
        self.run("customize", look).await.map(drop)
    }
    async fn remove(&self, id: &str) -> Result<()> {
        let gone = json!({ "ref": format!("node:{id}") });
        self.run("trash", gone).await.map(drop)
    }
}

async fn door<'a>(stage: &'a Stage, who: &'a Caller) -> Door<'a> {
    let me = stage.ok_as(who, "me", json!({})).await;
    let me = Someone {
        id: me["user"]["id"].as_str().unwrap().to_owned(),
        name: me["user"]["name"].as_str().unwrap().to_owned(),
        email: String::new(),
    };
    Door { stage, who, me }
}

struct Got {
    status: u16,
    headers: Vec<(String, String)>,
    text: String,
}

impl Got {
    fn header(&self, name: &str) -> &str {
        let found = self.headers.iter().find(|(n, _)| n == name);
        found.map_or("", |(_, value)| value)
    }
}

async fn ask(
    door: &Door<'_>,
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
            .map(|(n, v)| ((*n).into(), (*v).into()))
            .collect(),
        body: Body::of(body.to_owned()),
    };
    let mut answer = Dav::new("/dav").answer(door, ask).await;
    let mut text = String::new();
    use tokio::io::AsyncReadExt;
    answer.body.from.read_to_string(&mut text).await.unwrap();
    Got {
        status: answer.status,
        headers: answer.headers,
        text,
    }
}

const LIST: &str = r#"<propfind xmlns="DAV:"><prop><displayname/><sync-token/><current-user-privilege-set/></prop></propfind>"#;

fn dinner(more: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\nBEGIN:VEVENT\r\nUID:dinner\r\nDTSTAMP:20261224T100000Z\r\n\
         DTSTART;TZID=Europe/Amsterdam:20261224T190000\r\nDURATION:PT1H\r\nSUMMARY:Dinner\r\n{more}END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let start = text
        .find(from)
        .unwrap_or_else(|| panic!("no {from} in {text}"))
        + from.len();
    &text[start..start + text[start..].find(to).unwrap()]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_uses_the_real_tree() {
    let stage = Stage::new().await;
    let (sam, sams) = stage.person("Sam").await;
    let (sam_, dana_) = (door(&stage, &sam).await, door(&stage, &stage.dana).await);
    let id = &sams["node:".len()..];
    let at = format!("/calendars/{id}/");
    let file = format!("{at}dinner.ics");

    // Only calendars that somebody can open are on their list.
    let list = ask(&sam_, "PROPFIND", "/calendars/", &[("depth", "1")], LIST).await;
    assert_eq!(list.status, 207, "{}", list.text);
    assert!(
        list.text.contains("<D:displayname>mine</D:displayname>") && list.text.contains(&at),
        "{}",
        list.text
    );
    let others = ask(&dana_, "PROPFIND", "/calendars/", &[("depth", "1")], LIST).await;
    assert!(!others.text.contains(id), "{}", others.text);
    for (method, path) in [
        ("PROPFIND", &at),
        ("REPORT", &at),
        ("GET", &file),
        ("PUT", &file),
        ("DELETE", &file),
        ("DELETE", &at),
    ] {
        let got = ask(&dana_, method, path, &[], &dinner("")).await;
        assert!(
            [403, 404].contains(&got.status),
            "{method} {path}: {} {}",
            got.status,
            got.text
        );
    }

    // A phone adds an event. It is there in the app, and the other way around.
    let put = ask(&sam_, "PUT", &file, &[("if-none-match", "*")], &dinner("")).await;
    assert_eq!(put.status, 201, "{}", put.text);
    let seen = json!({ "from": "2026-12-24", "to": "2026-12-25", "zone": "Europe/Amsterdam" });
    let look = json!({ "ref": sams, "action": "look", "input": seen });
    let look = stage.ok_as(&sam, "call", look).await;
    assert_eq!(look["reply"]["events"][0]["title"], "Dinner");
    let event = look["reply"]["events"][0]["id"].clone();
    let got = ask(&sam_, "GET", &file, &[], "").await;
    let version = got.header("etag").to_owned();
    assert!(
        got.status == 200 && !version.is_empty() && got.text.contains("SUMMARY:Dinner"),
        "{}",
        got.text
    );

    // Somebody changes it in the app.
    let title =
        json!({ "ref": sams, "action": "change", "on": event, "input": { "title": "Supper" } });
    stage.ok_as(&sam, "call", title).await;

    // The phone did not know, so it cannot write over that.
    let old = [("if-match", version.as_str())];
    let late = ask(&sam_, "PUT", &file, &old, &dinner("LOCATION:Pier 4\r\n")).await;
    assert_eq!(late.status, 412, "{}", late.text);
    let got = ask(&sam_, "GET", &file, &[], "").await;
    assert!(got.text.contains("SUMMARY:Supper"), "{}", got.text);

    // Taking it out, and undoing that in the app.
    let gone = ask(
        &sam_,
        "DELETE",
        &file,
        &[("if-match", got.header("etag"))],
        "",
    )
    .await;
    assert_eq!(gone.status, 204, "{}", gone.text);
    assert_eq!(ask(&sam_, "GET", &file, &[], "").await.status, 404);

    // A calendar made on a phone has the address it asked for, and its name. We
    // write it in small letters, and understand both.
    let new = "/calendars/6F1C2D3E-0000-4000-8000-00000000BBBB/";
    let body = r#"<c:mkcalendar xmlns="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><set><prop><displayname>Training</displayname></prop></set></c:mkcalendar>"#;
    let made = ask(&sam_, "MKCALENDAR", new, &[], body).await;
    assert_eq!(
        (made.status, made.header("location")),
        (201, &*format!("/dav{}", new.to_lowercase())),
        "{}",
        made.text
    );
    let list = ask(&sam_, "PROPFIND", new, &[("depth", "0")], LIST).await;
    assert!(
        list.status == 207 && list.text.contains("Training"),
        "{}",
        list.text
    );
    assert_eq!(ask(&sam_, "DELETE", new, &[], "").await.status, 204);
    assert_eq!(
        ask(&sam_, "PROPFIND", new, &[("depth", "0")], LIST)
            .await
            .status,
        404
    );
    assert!(stage.trouble().is_empty(), "{:?}", stage.trouble());
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_can_only_read_sees_and_changes_nothing() {
    let stage = Stage::new().await;
    let (sam, sams) = stage.person("Sam").await;
    let (sam_, dana_) = (door(&stage, &sam).await, door(&stage, &stage.dana).await);
    let at = format!("/calendars/{}/", &sams["node:".len()..]);
    let file = format!("{at}dinner.ics");
    assert_eq!(
        ask(&sam_, "PUT", &file, &[], &dinner("CLASS:PRIVATE\r\n"))
            .await
            .status,
        201
    );
    let share = json!({ "ref": sams, "user": "dana", "level": "read" });
    stage.ok_as(&sam, "share", share).await;

    let got = ask(&dana_, "GET", &file, &[], "").await;
    assert!(
        got.status == 200 && got.text.contains("SUMMARY:Busy") && !got.text.contains("Dinner"),
        "{}",
        got.text
    );
    let list = ask(&dana_, "PROPFIND", "/calendars/", &[("depth", "1")], LIST).await;
    // Dana may add calendars of their own to the list, and change nothing in this
    // one.
    let this = list.text.split("<D:response>").find(|r| r.contains(&at));
    assert!(!this.unwrap().contains("<D:write/>"), "{}", list.text);
    for (method, path) in [("PUT", &file), ("DELETE", &file), ("DELETE", &at)] {
        assert_eq!(
            ask(&dana_, method, path, &[], &dinner("")).await.status,
            403,
            "{method}"
        );
    }
    assert!(
        ask(&sam_, "GET", &file, &[], "")
            .await
            .text
            .contains("SUMMARY:Dinner")
    );
}

/// Without comparing the versions of all of them each time.
#[tokio::test(flavor = "multi_thread")]
async fn an_app_hears_only_what_is_new() {
    let stage = Stage::new().await;
    let (sam, sams) = stage.person("Sam").await;
    let sam_ = door(&stage, &sam).await;
    let at = format!("/calendars/{}/", &sams["node:".len()..]);
    let file = format!("{at}dinner.ics");
    let put = ask(&sam_, "PUT", &file, &[], &dinner("")).await;
    assert_eq!(put.status, 201, "{}", put.text);
    let event = "dinner";
    let sync = |token: &str| {
        format!(
            r#"<sync-collection xmlns="DAV:"><sync-token>{token}</sync-token><sync-level>1</sync-level><prop><getetag/></prop></sync-collection>"#
        )
    };
    let all = ask(&sam_, "REPORT", &at, &[], &sync("")).await;
    assert!(
        all.status == 207 && all.text.contains("dinner.ics"),
        "{}",
        all.text
    );
    let token = between(&all.text, "<D:sync-token>", "</D:sync-token>").to_owned();
    let none = ask(&sam_, "REPORT", &at, &[], &sync(&token)).await;
    assert!(
        none.status == 207 && !none.text.contains("dinner.ics"),
        "{}",
        none.text
    );
    let title =
        json!({ "ref": sams, "action": "change", "on": event, "input": { "title": "Supper" } });
    stage.ok_as(&sam, "call", title).await;
    let some = ask(&sam_, "REPORT", &at, &[], &sync(&token)).await;
    assert!(some.text.contains("dinner.ics"), "{}", some.text);
}
