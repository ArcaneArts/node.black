//! The questions a client asks about many events at once.

use super::place::{Place, decode, to_name};
use super::props::{Here, Wanted, token};
use super::room::Room;
use super::xml::{CALDAV, DAV, Writer, child, d, is, read};
use super::{XML, with};
use crate::book::Book;
use crate::ics::{self, Sheet};
use crate::look::busy_times;
use crate::series::Window;
use crate::whole::Whole;
use crate::zones::Zone;
use jiff::Timestamp;
use jiff::civil::DateTime;
use nbk_driver::{Answer, Error, Result, Value};
use nbk_formats::component::{Component, Property};
use roxmltree::Node;
use std::collections::BTreeSet;

/// `20261224T000000Z`, the only way CalDAV writes a time.
fn moment(text: &str) -> Result<i64> {
    let at = text
        .strip_suffix('Z')
        .and_then(|t| DateTime::strptime("%Y%m%dT%H%M%S", t).ok());
    let at =
        at.ok_or_else(|| Error::bad_input("filter", format!("{text:?} is not a time in UTC")))?;
    Ok(Zone::utc().moment(at))
}

/// A whole day begins and ends where `viewer` is.
fn window(range: Node<'_, '_>, viewer: &Zone) -> Result<Window> {
    let at = |name: &str, otherwise: i64| range.attribute(name).map_or(Ok(otherwise), moment);
    // Far enough for every event, and not so far that sums run over.
    let far = 200_000_000_000_000;
    let (from, to) = (at("start", -far)?, at("end", far)?);
    Ok(Window {
        from,
        to,
        viewer: viewer.clone(),
    })
}

/// What an event has to be.
#[derive(Default)]
struct Filter {
    window: Option<Window>,
    /// The name every calendar knows it by.
    uid: Option<String>,
    /// Asks for tasks or notes, which are not here.
    nothing: bool,
}

impl Filter {
    fn read(filter: Option<Node<'_, '_>>, viewer: &Zone) -> Result<Self> {
        let mut out = Self::default();
        let Some(whole) = filter.and_then(|f| child(f, CALDAV, "comp-filter")) else {
            return Ok(out);
        };
        for part in whole.children().filter(|n| is(*n, CALDAV, "comp-filter")) {
            if part.attribute("name") != Some("VEVENT") {
                out.nothing = true;
                continue;
            }
            for test in part.children().filter(Node::is_element) {
                if is(test, CALDAV, "time-range") {
                    out.window = Some(window(test, viewer)?);
                } else if is(test, CALDAV, "prop-filter") && test.attribute("name") == Some("UID") {
                    out.uid = child(test, CALDAV, "text-match")
                        .and_then(|t| t.text())
                        .map(str::to_owned);
                } else {
                    return Err(Error::bad_input(
                        "filter",
                        "asks for something this calendar cannot filter by",
                    ));
                }
            }
        }
        Ok(out)
    }

    fn has(&self, whole: &Whole, part: usize) -> bool {
        let uid = self
            .uid
            .as_ref()
            .is_none_or(|uid| whole.sheet(part).uid == *uid);
        let here = |w: &Window| {
            whole
                .series
                .within(w, 1000)
                .iter()
                .any(|one| one.part == part)
        };
        uid && self.window.as_ref().is_none_or(here)
    }
}

impl Room<'_> {
    pub(super) async fn report(&self, place: &Place, body: &str) -> Result<Answer> {
        let file = read(body)?;
        let root = file.root_element();
        let Place::Calendar(id) = place else {
            return Err(Error::unsupported("this question here"));
        };
        let may = self.here().await?.may_write();
        let viewer = self.book.zone(None).await?;
        let (book, calendar, cx) = (&self.book, &self.calendar, self.cx);
        let (me, wanted) = (&self.me, Wanted::of(root));
        let mut out = Writer::new(&d("multistatus"));
        if is(root, CALDAV, "calendar-multiget") {
            let all = root
                .children()
                .filter(|n| is(*n, DAV, "href"))
                .filter_map(|n| n.text());
            for href in all {
                let found = self.linked(id, href);
                let sheet = match &found {
                    Some(name) => super::save::sheet(book, name).await,
                    None => Err(Error::not_found("this event")),
                };
                match sheet {
                    Ok((event, sheet)) => Here::event(id, &event, &sheet)
                        .changeable(may)
                        .write(&mut out, &self.base, me, &wanted, false),
                    Err(Error::NotFound { .. }) => gone(&mut out, href.trim()),
                    Err(e) => return Err(e),
                }
            }
        } else if is(root, CALDAV, "calendar-query") {
            let filter = Filter::read(child(root, CALDAV, "filter"), &viewer)?;
            let data = child(root, DAV, "prop").and_then(|p| child(p, CALDAV, "calendar-data"));
            let expand = data
                .and_then(|d| child(d, CALDAV, "expand"))
                .map(|range| window(range, &viewer))
                .transpose()?;
            let all = if filter.nothing {
                Vec::new()
            } else {
                crate::take::everything(book).await?
            };
            for whole in &all {
                for part in (0..whole.series.parts.len()).filter(|i| filter.has(whole, *i)) {
                    let sheet = whole.sheet(part);
                    let mut here =
                        Here::event(id, &whole.series.parts[part].id, &sheet).changeable(may);
                    if let Some(window) = &expand {
                        here = here.with_text(expanded(whole, part, &sheet, window));
                    }
                    here.write(&mut out, &self.base, me, &wanted, false);
                }
            }
        } else if is(root, DAV, "sync-collection") {
            let since = child(root, DAV, "sync-token")
                .and_then(|t| t.text())
                .map(str::trim)
                .filter(|t| !t.is_empty());
            let since = since.map(|text| {
                let revision = text
                    .strip_prefix("urn:nbk:sync:")
                    .and_then(|n| n.parse::<i64>().ok());
                // From another life of this calendar, such as before a backup.
                let known = revision.filter(|r| (0..=calendar.revision).contains(r));
                known.ok_or_else(|| Error::bad_input("token", "is not one of ours"))
            });
            let versions = self.versions().await?;
            let events: BTreeSet<String> = match since.transpose()? {
                None => versions.keys().cloned().collect(),
                Some(since) => moved(book, since, versions.keys()).await?,
            };
            for event in events {
                match versions.get(&event) {
                    Some(version) if !wanted.wants_text() => {
                        Here::version(id, &event, version)
                            .changeable(may)
                            .write(&mut out, &self.base, me, &wanted, false);
                    }
                    Some(_) => {
                        let (_, sheet) = super::save::sheet(book, &to_name(&event)).await?;
                        Here::event(id, &event, &sheet)
                            .changeable(may)
                            .write(&mut out, &self.base, me, &wanted, false);
                    }
                    None => gone(
                        &mut out,
                        &Place::Event(id.clone(), to_name(&event)).href(&self.base),
                    ),
                }
            }
            out.text(&d("sync-token"), &token(calendar.revision));
        } else if is(root, CALDAV, "free-busy-query") {
            let range = child(root, CALDAV, "time-range")
                .ok_or_else(|| Error::bad_input("filter", "has no time"))?;
            let window = window(range, &viewer)?;
            return Ok(with(
                200,
                "text/calendar; charset=utf-8",
                busy(&busy_times(book, &window).await?, &window, cx.now),
            ));
        } else {
            return Err(Error::unsupported("this question"));
        }
        Ok(with(207, XML, out.done(&d("multistatus"))))
    }

    /// The event that a whole address or only a path leads to, if it is in this
    /// calendar.
    fn linked(&self, calendar: &str, href: &str) -> Option<String> {
        let href = href.trim();
        let path = match href.split_once("://") {
            Some((_, rest)) => &rest[rest.find('/')?..],
            None => href,
        };
        // Compared after decoding, since clients write addresses their own way.
        let base = decode(&self.base)?;
        let rest = path
            .strip_prefix(&self.base)
            .or_else(|| path.strip_prefix(&base))?;
        match Place::read(rest)? {
            Place::Event(id, name) if id == calendar => Some(name),
            _ => None,
        }
    }
}

fn gone(out: &mut Writer, href: &str) {
    out.inside(&d("response"), |out| {
        out.text(&d("href"), href);
        out.text(&d("status"), super::props::status(404));
    });
}

/// Whether an ID is about something in the series with another one.
fn begins(id: &str, line: &str) -> bool {
    id.strip_prefix(line)
        .is_some_and(|rest| rest.starts_with('_'))
}

/// Every event that is different since a revision, also because of a guest or
/// one of its times.
async fn moved(
    book: &Book<'_>,
    since: i64,
    all: impl Iterator<Item = &String>,
) -> Result<BTreeSet<String>> {
    let all: Vec<&String> = all.collect();
    let mut out = BTreeSet::new();
    for kind in ["event", "change", "guest", "answer", "reminder", "detail"] {
        let mut after = since;
        loop {
            let some = match book.cx.changed(kind, after, 1000).await {
                Ok(some) => some,
                // What is personal may not be listed. The version still tells.
                Err(_) if kind == "reminder" || kind == "detail" => break,
                Err(e) => return Err(e),
            };
            for one in &some {
                if kind == "event" {
                    out.insert(one.id.clone());
                }
                // The others have the ID of the first part in front. What belongs
                // to a series can show in each of its parts.
                let line = all.iter().find(|id| one.id == ***id || begins(&one.id, id));
                if let Some(line) = line {
                    out.extend(
                        all.iter()
                            .filter(|id| *id == line || begins(id, line))
                            .map(|id| (*id).clone()),
                    );
                }
            }
            match some.last() {
                Some(last) if some.len() == 1000 && last.rev > after => after = last.rev,
                _ => break,
            }
        }
    }
    Ok(out)
}

/// Each time by itself, for programs that do not know how to repeat.
fn expanded(whole: &Whole, part: usize, sheet: &Sheet, window: &Window) -> String {
    let utc = Zone::utc();
    let mut out = Vec::new();
    for one in whole
        .series
        .within(window, 2000)
        .into_iter()
        .filter(|one| one.part == part)
    {
        let mut single = sheet.clone();
        let me = &mut single.series.parts[0];
        me.fields = whole.fields(&one);
        if let Some(key) = one.key
            && sheet.series.repeats()
        {
            let planned = &one.planned;
            let only = match planned.is_days() {
                true => planned.start().date().to_string(),
                false => format!("{}Z", utc.clock(planned.span(&utc).0)),
            };
            me.fields.insert("only".into(), Value::from(only));
            single.guests = whole.people(Some(key));
        }
        (me.rule, me.timing) = (None, in_utc(&one.timing, &utc));
        me.also.clear();
        (me.since, me.shift) = (None, 0);
        single.series.own.clear();
        single.answers.clear();
        out.push(single);
    }
    ics::write_all(&out, None, None)
}

fn in_utc(timing: &crate::timing::Timing, utc: &Zone) -> crate::timing::Timing {
    if timing.is_days() || timing.zone().is_floating() {
        return timing.clone();
    }
    let (from, to) = timing.span(utc);
    crate::timing::Timing::Clock {
        from: utc.clock(from),
        to: utc.clock(to),
        zone: utc.clone(),
        to_zone: None,
    }
}

fn busy(all: &[(i64, i64)], window: &Window, now: i64) -> String {
    let stamp = |at: i64| {
        Timestamp::from_millisecond(at)
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .strftime("%Y%m%dT%H%M%SZ")
            .to_string()
    };
    let mut inside = Component::new("VFREEBUSY");
    inside.properties = vec![
        Property::new("UID", format!("busy-{}@nbk", stamp(now))),
        Property::new("DTSTAMP", stamp(now)),
        Property::new("DTSTART", stamp(window.from)),
        Property::new("DTEND", stamp(window.to)),
    ];
    let times = all
        .iter()
        .map(|(from, to)| Property::new("FREEBUSY", format!("{}/{}", stamp(*from), stamp(*to))));
    inside.properties.extend(times);
    let mut out = Component::new("VCALENDAR");
    out.properties = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", "-//node.black//Calendar//EN"),
    ];
    out.components.push(inside);
    nbk_formats::ics::write(&[out])
}
