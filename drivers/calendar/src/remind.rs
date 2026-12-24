//! Reminders: everybody has their own, and gets each of them once.
//!
//! One runner looks after all of them. It runs after every change and whenever
//! the next reminder is due. What it handled is saved together with the notices,
//! so nothing comes twice. After the program was off, it goes on where it
//! stopped, and leaves out what is over.

use crate::book::Book;
use crate::days::DAY;
use crate::series::{Occurrence, Series, Window, change_id};
use crate::zones::Zone;
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

/// How far to look ahead for the next one. After that it looks again.
const AHEAD: i64 = DAY * 1000;
/// Still worth telling after something is over, for what has no length.
const LATE: i64 = 60 * 60_000;
/// Nobody needs to know more than a year before.
const MOST: i64 = 366 * 24 * 60;

/// When one person wants to be reminded.
struct Wants {
    user: String,
    zone: Zone,
    /// Of everything in this calendar.
    all: Fields,
    /// Of one event, by its ID.
    one: BTreeMap<String, Fields>,
}

impl Wants {
    fn minutes(&self, line: &str, days: bool) -> Vec<i64> {
        let from = self.one.get(line).unwrap_or(&self.all);
        let all = from
            .get(if days { "days" } else { "before" })
            .and_then(Value::as_array);
        let all = all.into_iter().flatten().filter_map(Value::as_i64);
        all.filter(|m| m.abs() <= MOST).collect()
    }
    fn longest(&self) -> i64 {
        let all = self.one.values().chain([&self.all]);
        let all =
            all.flat_map(|f| ["before", "days"].map(|name| f.get(name).and_then(Value::as_array)));
        let all = all.flatten().flatten().filter_map(Value::as_i64);
        all.map(i64::abs).filter(|m| *m <= MOST).max().unwrap_or(0)
    }
}

pub async fn run(book: &Book<'_>, memo: Value) -> Result<Outcome> {
    let cx = book.cx;
    let from = memo.as_i64().unwrap_or(cx.now).min(cx.now);
    let mut out = Outcome {
        memo: cx.now.into(),
        ..Outcome::default()
    };
    let people = everybody(book).await?;
    let Some(longest) = people.iter().map(Wants::longest).max() else {
        return Ok(out);
    };
    let room = longest * 60_000 + DAY * 1000;
    let window = Window {
        from: from - room,
        to: cx.now + AHEAD + room,
        viewer: Zone::utc(),
    };
    let all = book.within(&window).await?;
    let lines: Vec<Value> = all.iter().map(|s| s.line.clone().into()).collect();
    let mut no = BTreeSet::new();
    for some in lines.chunks(400) {
        let refused = Query::of("answer", 0).only("answer", Is::Equal, "no").only(
            "event",
            Is::OneOf,
            some.to_vec(),
        );
        for a in cx.all(refused).await? {
            no.insert((
                a.text("event").to_owned(),
                a.text("key").to_owned(),
                a.text("user").to_owned(),
            ));
        }
    }
    let mut next: Option<i64> = None;
    let mut due = Vec::new();
    for series in &all {
        for one in series.within(&window, 1000) {
            let fields = series.fields(&one);
            if fields.get("status").and_then(Value::as_str) == Some("cancelled") {
                continue;
            }
            let key = one
                .changed
                .or(one.key)
                .map(|k| k.to_string())
                .unwrap_or_default();
            let private = fields.contains_key("private");
            for person in &people {
                let refused = |key: &str| {
                    no.contains(&(series.line.clone(), key.to_owned(), person.user.clone()))
                };
                let theirs = fields.get("by").and_then(Value::as_str) == Some(person.user.as_str());
                if refused("") || refused(&key) || (private && !theirs) {
                    continue;
                }
                let (start, end) = one.timing.span(&person.zone);
                let mut now = false;
                for minutes in person.minutes(&series.line, one.timing.is_days()) {
                    let at = start - minutes * 60_000;
                    if at > cx.now {
                        next = Some(next.map_or(at, |n| n.min(at)));
                    } else if at > from && (end > cx.now || cx.now - at < LATE) {
                        // Two that were missed are one notice.
                        now = true;
                    }
                }
                if now {
                    due.push((start, person.user.clone(), notice(series, &one, private)));
                }
            }
        }
    }
    let secret = titles(cx, &due).await?;
    due.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (_, user, (id, about, mut values)) in due {
        if let Some(title) = secret.get(&(user.clone(), about.clone())) {
            values.insert("title".into(), title.clone());
        }
        out.notices.push(Notice {
            to: To::User(user),
            id: id.into(),
            values,
            about: Some(format!("#event/{}", about.0)),
            file: None,
        });
    }
    let again = next.unwrap_or(i64::MAX).min(cx.now + AHEAD);
    Ok(out.wake("remind", again))
}

/// Which event, and which one of it.
type About = (String, Option<String>);

fn notice(series: &Series, one: &Occurrence, private: bool) -> (&'static str, About, Fields) {
    let fields = series.fields(one);
    let mut values = one.timing.show(&Zone::utc());
    values.retain(|field, _| field == "start");
    values.insert(
        "title".into(),
        fields.get("title").cloned().unwrap_or("Untitled".into()),
    );
    if let Some(place) = fields.get("place").filter(|_| !private) {
        values.insert("place".into(), place.clone());
    }
    let id = if one.timing.is_days() { "day" } else { "soon" };
    let change = one
        .changed
        .or(one.key)
        .map(|key| change_id(&series.line, key));
    (id, (series.line.clone(), change), values)
}

/// Titles of private events, for the people whose they are.
async fn titles(
    cx: &Cx,
    due: &[(i64, String, (&'static str, About, Fields))],
) -> Result<BTreeMap<(String, About), Value>> {
    let mut out = BTreeMap::new();
    if due.is_empty() {
        return Ok(out);
    }
    let ids: BTreeSet<String> = due
        .iter()
        .flat_map(|(_, _, (_, about, _))| [Some(about.0.clone()), about.1.clone()])
        .flatten()
        .collect();
    let ids: Vec<Value> = ids.into_iter().map(Value::from).collect();
    let mut found = BTreeMap::new();
    for some in ids.chunks(400) {
        let query = Query::of("detail", some.len() * 50).only(ID, Is::OneOf, some.to_vec());
        for (user, record) in cx.everyones(&query).await? {
            if let Some(title) = record.fields.get("title") {
                found.insert((user, record.id), title.clone());
            }
        }
    }
    for (_, user, (_, about, _)) in due {
        let of = |id: &String| found.get(&(user.clone(), id.clone()));
        if let Some(title) = about.1.as_ref().and_then(of).or_else(|| of(&about.0)) {
            out.insert((user.clone(), about.clone()), title.clone());
        }
    }
    Ok(out)
}

async fn everybody(book: &Book<'_>) -> Result<Vec<Wants>> {
    let all = book.cx.everyones(&Query::of("reminder", 100_000)).await?;
    let calendar = book.zone(None).await?;
    let mut out: BTreeMap<String, Wants> = BTreeMap::new();
    for (user, record) in all {
        let wants = out.entry(user.clone()).or_insert_with(|| Wants {
            user,
            zone: calendar.clone(),
            all: Fields::new(),
            one: BTreeMap::new(),
        });
        if record.id == "all" {
            if let Some(zone) = book.zones.find(record.text("zone")) {
                wants.zone = zone;
            }
            wants.all = record.fields;
        } else {
            wants.one.insert(record.id, record.fields);
        }
    }
    Ok(out.into_values().collect())
}
