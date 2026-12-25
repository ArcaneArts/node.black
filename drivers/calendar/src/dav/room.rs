//! The half of CalDAV that belongs to one calendar: reading it. The driver
//! answers these through the core, which has checked access by then.

use super::place::Place;
use super::props::{Here, Wanted};
use super::xml::{Writer, d};
use super::{Calendar, Heard, Someone, XML, plain, save, with};
use crate::Zones;
use crate::book::Book;
use nbk_driver::{Answer, Ask, Cx, Error, Result, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

/// What the door says besides the request: where all of this is mounted, the
/// revision of the calendar, and whether it wants only the part about this
/// calendar, to put several together.
pub const BASE: &str = "nbk-dav-base";
pub const REVISION: &str = "nbk-dav-revision";
pub const PIECE: &str = "nbk-dav-piece";

/// The versions of all events, by calendar and person, so a client that asks
/// every few minutes does not read a large calendar each time.
#[derive(Debug, Default)]
pub struct Known(Mutex<BTreeMap<(String, String), Versions>>);

/// The version of each event, at one revision of the calendar.
type Versions = (i64, Arc<BTreeMap<String, String>>);

/// How many of those to keep.
const KEPT: usize = 500;

/// Whether a request is one of these. Anything else about a calendar is an
/// action, so it goes through the same checks as everywhere.
pub fn reads(ask: &Ask) -> bool {
    let method = ["GET", "HEAD", "PROPFIND", "REPORT"].contains(&ask.method.as_str());
    method && ask.header(BASE).is_some() && ask.header(REVISION).is_some()
}

/// One calendar, open for one person.
pub struct Room<'a> {
    pub cx: &'a Cx,
    pub book: Book<'a>,
    pub base: String,
    pub calendar: Calendar,
    pub me: Someone,
    known: &'a Known,
}

impl<'a> Room<'a> {
    pub fn new(cx: &'a Cx, zones: &'a Zones, known: &'a Known, ask: &Ask) -> Result<Self> {
        let revision = ask.header(REVISION).and_then(|r| r.parse().ok());
        Ok(Self {
            cx,
            book: Book::new(cx, zones),
            base: ask.header(BASE).unwrap_or_default().to_owned(),
            calendar: Calendar {
                id: cx.node.id.clone(),
                name: cx.node.name.clone(),
                level: cx.caller.level,
                revision: revision.ok_or_else(|| Error::unsupported("this request"))?,
            },
            me: Someone {
                id: cx.caller.user.clone().unwrap_or_default(),
                name: cx.caller.name.clone(),
                email: cx.caller.email.clone(),
            },
            known,
        })
    }

    pub async fn answer(&self, ask: &Heard) -> Result<Answer> {
        let place = Place::read(&ask.path).ok_or_else(|| Error::not_found("this address"))?;
        let ours = match &place {
            Place::Calendar(id) | Place::Event(id, _) => *id == self.calendar.id,
            _ => false,
        };
        if !ours {
            return Err(Error::not_found("this address"));
        }
        match (ask.method.as_str(), &place) {
            ("PROPFIND", _) => self.propfind(ask, &place).await,
            ("REPORT", _) => self.report(&place, &ask.body).await,
            (_, Place::Event(_, name)) => self.get(name, ask).await,
            // For a browser that somebody points here.
            _ => Ok(super::hello()),
        }
    }

    /// The version of every event in a calendar, as this person sees them.
    pub(super) async fn versions(&self) -> Result<Arc<BTreeMap<String, String>>> {
        let calendar = &self.calendar;
        let key = (calendar.id.clone(), self.me.id.clone());
        let hold = || self.known.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((revision, all)) = hold().get(&key)
            && *revision == calendar.revision
        {
            return Ok(all.clone());
        }
        let mut all = BTreeMap::new();
        for whole in crate::take::everything(&self.book).await? {
            for (i, part) in whole.series.parts.iter().enumerate() {
                all.insert(part.id.clone(), save::version(&whole.sheet(i)));
            }
        }
        let all = Arc::new(all);
        let mut known = hold();
        if known.len() >= KEPT {
            known.clear();
        }
        known.insert(key, (calendar.revision, all.clone()));
        Ok(all)
    }

    async fn propfind(&self, ask: &Heard, place: &Place) -> Result<Answer> {
        let wanted = Wanted::read(&ask.body)?;
        let deeper = ask.header("depth").is_none_or(|depth| depth.trim() != "0");
        let here = self.here().await?;
        let may = here.may_write();
        let id = &self.calendar.id;
        let mut all = Vec::new();
        if let Place::Event(_, name) = place {
            let (event, sheet) = save::sheet(&self.book, name).await?;
            all.push(Here::event(id, &event, &sheet).changeable(may));
        } else {
            all.push(here);
            if deeper && wanted.wants_text() {
                for whole in &crate::take::everything(&self.book).await? {
                    for (i, part) in whole.series.parts.iter().enumerate() {
                        all.push(Here::event(id, &part.id, &whole.sheet(i)).changeable(may));
                    }
                }
            } else if deeper {
                for (event, version) in self.versions().await?.iter() {
                    all.push(Here::version(id, event, version).changeable(may));
                }
            }
        }
        let brief = super::is_brief(ask);
        let mut out = match ask.header(PIECE) {
            Some(_) => Writer::piece(),
            None => Writer::new(&d("multistatus")),
        };
        for here in &all {
            here.write(&mut out, &self.base, &self.me, &wanted, brief);
        }
        let text = match ask.header(PIECE) {
            Some(_) => out.rest(),
            None => out.done(&d("multistatus")),
        };
        Ok(with(207, XML, text))
    }

    /// A calendar with its color, and whether it only follows another one.
    pub(super) async fn here(&self) -> Result<Here> {
        let cx = self.cx;
        let mine = cx
            .find("mine", "mine")
            .await?
            .map(|m| m.text("color").to_owned());
        let settings = cx.settings().await?;
        let set = settings
            .get("color")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let color = mine.filter(|c| !c.is_empty()).or(set).unwrap_or_default();
        let follows = cx.find("feed", "feed").await?.is_some();
        Ok(Here::calendar(self.calendar.clone(), color, follows))
    }

    async fn get(&self, name: &str, ask: &Heard) -> Result<Answer> {
        let (_, sheet) = save::sheet(&self.book, name).await?;
        let version = save::version(&sheet);
        let has = ask
            .header("if-none-match")
            .is_some_and(|known| save::names(known, &version));
        let text = crate::ics::write(&sheet, None);
        let mut answer = if has {
            plain(304)
        } else {
            with(200, "text/calendar; charset=utf-8", text)
        };
        answer.headers.push(("etag".into(), version));
        Ok(answer)
    }
}
