//! CalDAV, so Apple Calendar, iPhones, Thunderbird and DAVx5 can use the
//! calendars here ([RFC 4791], and [RFC 6578] for what changed since last time).
//!
//! This knows the protocol and nothing about sign-in or storage. A server gives
//! it a [`Shelf`] for whoever signed in, and passes on every request below one
//! address:
//!
//! ```text
//! /dav/                          where clients begin
//! /dav/me/                       whoever signed in
//! /dav/calendars/                all of their calendars
//! /dav/calendars/k29x/           one calendar
//! /dav/calendars/k29x/ev1.ics    one event, with all the times it was changed
//! ```
//!
//! `/.well-known/caldav` on the server should lead to the first one.
//!
//! [RFC 4791]: https://www.rfc-editor.org/rfc/rfc4791
//! [RFC 6578]: https://www.rfc-editor.org/rfc/rfc6578

pub(crate) mod place;
mod props;
mod report;
pub(crate) mod room;
pub(crate) mod save;
mod xml;

use nbk_driver::{Answer, Ask, Body, Error, Level, Result, Value, async_trait, json};
use place::Place;
use props::{Here, Wanted};
use tokio::io::AsyncReadExt;
use xml::{DAV, Name, Writer, c, d, is};

/// What the server lends to one person for one request.
#[async_trait]
pub trait Shelf: Send + Sync {
    /// Who signed in.
    fn me(&self) -> Someone;
    /// Every calendar they can open.
    async fn calendars(&self) -> Result<Vec<Calendar>>;
    /// Passes a request on to one calendar as this person, which the core calls
    /// answering in a protocol of the driver's own. It only reads.
    async fn ask(&self, calendar: &str, ask: Ask) -> Result<Answer>;
    /// Uses an action of a calendar as this person, the way every door does, and
    /// gives its reply.
    async fn call(&self, calendar: &str, action: &str, input: Value) -> Result<Value>;
    /// Makes a calendar in their own folder, and gives its ID. A client chose
    /// `asked`, so use that if it can be an ID.
    async fn make(&self, asked: &str, name: &str) -> Result<String>;
    /// Gives a calendar another name.
    async fn rename(&self, calendar: &str, name: &str) -> Result<()>;
    /// Gives a calendar a color, for everybody who sees it.
    async fn paint(&self, calendar: &str, hue: u16, saturation: u8) -> Result<()>;
    /// Puts a calendar in the trash.
    async fn remove(&self, calendar: &str) -> Result<()>;
}

/// Whoever signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Someone {
    /// Their ID.
    pub id: String,
    /// What people call them.
    pub name: String,
    /// Their mail address.
    pub email: String,
}

/// One calendar on a [`Shelf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    /// The ID of the node.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What they may do.
    pub level: Level,
    /// The revision of what is inside. It goes up with every change.
    pub revision: i64,
    /// Its color, if somebody gave it one: the hue in degrees, and how much of it there
    /// is, up to 100. It is the one that everybody sees everywhere.
    pub color: Option<(u16, u8)>,
}

/// The door: speaks CalDAV for everybody who signed in, and keeps nothing.
#[derive(Debug, Default)]
pub struct Dav {
    base: String,
}

/// The largest request that makes sense: one event with a picture in it.
const LARGEST: u64 = 32 << 20;

const XML: &str = "application/xml; charset=utf-8";
const ALLOWED: &str =
    "OPTIONS, GET, HEAD, PUT, DELETE, PROPFIND, PROPPATCH, REPORT, MKCALENDAR, MKCOL";

fn plain(status: u16) -> Answer {
    Answer {
        status,
        headers: Vec::new(),
        body: Body::empty(),
    }
}

fn with(status: u16, kind: &str, text: String) -> Answer {
    Answer {
        status,
        headers: vec![("content-type".into(), kind.into())],
        body: Body::of(text),
    }
}

/// An answer that says which rule was not kept, as clients expect it.
fn refused(status: u16, rule: &Name) -> Answer {
    let mut out = Writer::new(&d("error"));
    out.empty(rule);
    with(status, XML, out.done(&d("error")))
}

impl Dav {
    /// `base` is the address where the server puts this, such as `/dav`.
    pub fn new(base: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_owned(),
        }
    }

    /// Answers a request. The path in it is what comes after the base.
    pub async fn answer(&self, shelf: &dyn Shelf, ask: Ask) -> Answer {
        let head = ask.method == "HEAD";
        let mut answer = match self.respond(shelf, ask).await {
            Ok(answer) => answer,
            Err(e) => problem(&e),
        };
        answer
            .headers
            .push(("dav".into(), "1, 3, access-control, calendar-access".into()));
        if head {
            answer.body = Body::empty();
        }
        answer
    }

    async fn respond(&self, shelf: &dyn Shelf, ask: Ask) -> Result<Answer> {
        let Some(place) = Place::read(&ask.path) else {
            return Ok(plain(404));
        };
        if ask.method == "OPTIONS" {
            let mut answer = plain(200);
            answer.headers.push(("allow".into(), ALLOWED.into()));
            return Ok(answer);
        }
        let Some(ask) = Heard::all(ask).await? else {
            return Ok(refused(413, &c("max-resource-size")));
        };
        let body = &ask.body;
        match (ask.method.as_str(), &place) {
            ("PROPFIND" | "REPORT" | "GET" | "HEAD", Place::Calendar(id) | Place::Event(id, _)) => {
                let calendar = self.find(shelf, id).await?;
                self.pass(shelf, &calendar, &ask, false).await
            }
            ("PROPFIND", _) => self.propfind(shelf, &ask, &place).await,
            ("REPORT", _) => {
                let file = xml::read(body)?;
                let name = d("principal-search-property-set");
                if is(file.root_element(), DAV, &name.1) {
                    return Ok(with(200, XML, Writer::new(&name).done(&name)));
                }
                Err(Error::unsupported("this question here"))
            }
            ("PROPPATCH", _) => self.proppatch(shelf, &place, body).await,
            ("GET" | "HEAD", _) => Ok(hello()),
            ("PUT", Place::Event(calendar, name)) => {
                let input = json!({
                    "name": name, "text": body,
                    "if_match": ask.header("if-match"), "if_none_match": ask.header("if-none-match"),
                });
                let reply = shelf.call(calendar, "save_file", input).await?;
                // Without a version, since what we keep can differ from what was
                // sent. The client asks again, and has it right.
                Ok(plain(if reply["new"] == json!(true) {
                    201
                } else {
                    204
                }))
            }
            ("DELETE", Place::Event(calendar, name)) => {
                let input = json!({ "name": name, "if_match": ask.header("if-match") });
                shelf.call(calendar, "remove_file", input).await?;
                Ok(plain(204))
            }
            ("DELETE", Place::Calendar(calendar)) => {
                shelf.remove(calendar).await?;
                Ok(plain(204))
            }
            ("MKCALENDAR" | "MKCOL", Place::Calendar(asked)) => self.make(shelf, asked, body).await,
            _ => {
                let mut answer = plain(405);
                answer.headers.push(("allow".into(), ALLOWED.into()));
                Ok(answer)
            }
        }
    }

    async fn find(&self, shelf: &dyn Shelf, id: &str) -> Result<Calendar> {
        let all = shelf.calendars().await?;
        all.into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| Error::not_found("this calendar"))
    }

    /// Has a calendar answer, and tells it what only the door knows.
    async fn pass(
        &self,
        shelf: &dyn Shelf,
        calendar: &Calendar,
        ask: &Heard,
        piece: bool,
    ) -> Result<Answer> {
        let ours = |name: &str| name.to_ascii_lowercase().starts_with("nbk-dav-");
        let mut headers = ask.headers.clone();
        headers.retain(|(name, _)| !ours(name));
        headers.push((room::BASE.into(), self.base.clone()));
        headers.push((room::REVISION.into(), calendar.revision.to_string()));
        if let Some((hue, saturation)) = calendar.color {
            headers.push((room::COLOR.into(), format!("{hue},{saturation}")));
        }
        if piece {
            headers.retain(|(name, _)| !name.eq_ignore_ascii_case("depth"));
            headers.push(("depth".into(), "0".into()));
            headers.push((room::PIECE.into(), "1".into()));
        }
        let path = match piece {
            true => Place::Calendar(calendar.id.clone()).href(""),
            false => ask.path.clone(),
        };
        let ask = Ask {
            method: ask.method.clone(),
            path,
            query: String::new(),
            headers,
            body: Body::of(ask.body.clone()),
        };
        shelf.ask(&calendar.id, ask).await
    }

    /// Everything that is not one calendar.
    async fn propfind(&self, shelf: &dyn Shelf, ask: &Heard, place: &Place) -> Result<Answer> {
        let wanted = Wanted::read(&ask.body)?;
        let deeper = ask.header("depth").is_none_or(|depth| depth.trim() != "0");
        let mut out = Writer::new(&d("multistatus"));
        Here::at(place.clone()).write(&mut out, &self.base, &shelf.me(), &wanted, is_brief(ask));
        if deeper && *place == Place::Home {
            for calendar in shelf.calendars().await? {
                let answer = self.pass(shelf, &calendar, ask, true).await;
                let mut answer = match answer {
                    Ok(answer) => answer,
                    // Somebody took it away in the meantime.
                    Err(Error::NotFound { .. } | Error::NoAccess { .. }) => continue,
                    Err(e) => return Err(e),
                };
                let mut piece = String::new();
                let read = answer.body.from.read_to_string(&mut piece).await;
                read.map_err(|_| Error::broken("a calendar stopped halfway"))?;
                out.insert(&piece);
            }
        }
        Ok(with(207, XML, out.done(&d("multistatus"))))
    }

    async fn make(&self, shelf: &dyn Shelf, asked: &str, body: &str) -> Result<Answer> {
        if shelf.calendars().await?.iter().any(|c| c.id == asked) {
            return Ok(refused(405, &d("resource-must-be-null")));
        }
        let given = props::given(body)?;
        let named = given
            .iter()
            .find(|(name, _)| *name == d("displayname"))
            .map(|(_, text)| text.trim());
        let name = named.filter(|n| !n.is_empty()).unwrap_or("Calendar");
        let id = shelf.make(asked, name).await?;
        for (name, text) in &given {
            self.set(shelf, &id, name, text).await?;
        }
        let mut answer = plain(201);
        // In case it has another ID than the client asked for.
        answer
            .headers
            .push(("location".into(), Place::Calendar(id).href(&self.base)));
        Ok(answer)
    }

    async fn proppatch(&self, shelf: &dyn Shelf, place: &Place, body: &str) -> Result<Answer> {
        let given = props::given(body)?;
        let mut done = Vec::new();
        for (name, text) in &given {
            let status = match place {
                Place::Calendar(id) => {
                    self.find(shelf, id).await?;
                    if *name == d("displayname") && !text.trim().is_empty() {
                        match shelf.rename(id, text.trim()).await {
                            Ok(()) => 200,
                            Err(Error::NoAccess { .. }) => 403,
                            Err(e) => return Err(e),
                        }
                    } else if self.set(shelf, id, name, text).await? {
                        200
                    } else {
                        403
                    }
                }
                _ => 403,
            };
            done.push((name.clone(), status));
        }
        let mut out = Writer::new(&d("multistatus"));
        out.open(&d("response"));
        out.text(&d("href"), &place.href(&self.base));
        for (name, status) in done {
            out.inside(&d("propstat"), |out| {
                out.inside(&d("prop"), |out| out.empty(&name));
                out.text(&d("status"), props::status(status));
            });
        }
        out.close(&d("response"));
        Ok(with(207, XML, out.done(&d("multistatus"))))
    }

    /// Sets what an app can choose about a calendar, apart from its name. Says whether it
    /// did.
    async fn set(
        &self,
        shelf: &dyn Shelf,
        calendar: &str,
        name: &Name,
        text: &str,
    ) -> Result<bool> {
        if *name == xml::name(xml::APPLE, "calendar-color") {
            let Some(color) = props::nearest(text) else {
                return Ok(false);
            };
            let (hue, saturation) = color;
            return match shelf.paint(calendar, hue, saturation).await {
                Ok(()) => Ok(true),
                // The app keeps the color it wanted, on that device.
                Err(Error::NoAccess { .. }) => Ok(false),
                Err(e) => Err(e),
            };
        }
        Ok(false)
    }
}

/// A request of which everything has arrived.
#[derive(Debug, Clone)]
pub(crate) struct Heard {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Heard {
    /// Nothing if that is too much.
    async fn all(ask: Ask) -> Result<Option<Self>> {
        let mut bytes = Vec::new();
        let mut from = ask.body.from.take(LARGEST + 1);
        let read = from.read_to_end(&mut bytes).await;
        read.map_err(|_| Error::bad_input("body", "stopped halfway"))?;
        if bytes.len() as u64 > LARGEST {
            return Ok(None);
        }
        let body = String::from_utf8(bytes);
        Ok(Some(Self {
            method: ask.method,
            path: ask.path,
            headers: ask.headers,
            body: body.map_err(|_| Error::bad_input("body", "is not text"))?,
        }))
    }

    /// The first header with this name, given in lowercase.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut all = self.headers.iter();
        let found = all.find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.as_str())
    }
}

/// Whether a client wants to hear only what there is.
fn is_brief(ask: &Heard) -> bool {
    let minimal = |prefer: &str| prefer.contains("return=minimal");
    ask.header("prefer").is_some_and(minimal)
        || ask.header("brief").is_some_and(|b| b.trim() == "t")
}

/// For a browser that somebody points here.
fn hello() -> Answer {
    with(
        200,
        "text/plain; charset=utf-8",
        "Add this address to a calendar app.\n".into(),
    )
}

/// The driver's half: a request about one calendar, which the core passed on.
pub(crate) async fn answer(room: &room::Room<'_>, ask: Ask) -> Result<Answer> {
    let Some(ask) = Heard::all(ask).await? else {
        return Ok(refused(413, &c("max-resource-size")));
    };
    Ok(match room.answer(&ask).await {
        Ok(answer) => answer,
        Err(e) => problem(&e),
    })
}

fn problem(e: &Error) -> Answer {
    match e {
        Error::NotFound { .. } => plain(404),
        // Somebody else changed it first.
        Error::Conflict { .. } => plain(412),
        Error::NoAccess { .. } | Error::Prove => refused(403, &d("need-privileges")),
        Error::BadInput { field, .. } if field == "uid" => refused(403, &c("no-uid-conflict")),
        Error::BadInput { field, .. } if field == "body" => plain(400),
        Error::BadInput { field, .. } if field == "token" => refused(403, &d("valid-sync-token")),
        Error::BadInput { field, .. } if field == "filter" => refused(403, &c("supported-filter")),
        Error::BadInput { .. } => refused(403, &c("valid-calendar-data")),
        Error::Unsupported { .. } => refused(403, &d("supported-report")),
        Error::Unavailable { .. } => plain(503),
        Error::Broken { .. } => plain(500),
    }
}
