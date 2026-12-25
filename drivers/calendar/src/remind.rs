//! Reminders: everybody has their own, and gets each of them once.
//!
//! One runner looks after all of them. It runs after every change and whenever
//! the next reminder is due. What it handled is saved together with the notices,
//! so nothing comes twice. After the program was off, it goes on where it
//! stopped, and leaves out what is over.

use crate::acts::Input;
use crate::book::Book;
use crate::days::DAY;
use crate::series::{Occurrence, Series, Window, change_id};
use crate::zones::Zone;
use nbk_driver::*;
use serde_json::json;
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

/// One reminder of one person.
struct Reminder<'a> {
    /// When it comes.
    at: i64,
    start: i64,
    end: i64,
    /// Minutes before it starts.
    minutes: i64,
    person: &'a Wants,
    series: &'a Series,
    one: &'a Occurrence,
    private: bool,
}

impl Reminder<'_> {
    /// Stays the same when the event moves or is renamed, so a device changes
    /// what it planned and does not plan it twice.
    fn id(&self) -> String {
        let (line, change) = about(self.series, self.one);
        format!("{}@{}", change.unwrap_or(line), self.minutes)
    }
}

/// Goes over every reminder of these people for what starts in a window. Both
/// the runner and [`ahead`] use this, so they always agree.
async fn each(
    book: &Book<'_>,
    people: &[Wants],
    window: &Window,
    mut does: impl FnMut(Reminder<'_>),
) -> Result<()> {
    let all = book.within(window).await?;
    let refused = Query::of("answer", 0).only("answer", Is::Equal, "no");
    let refused = book.cx.all(refused).await?;
    let no: BTreeSet<_> = refused
        .iter()
        .map(|a| ["event", "key", "user"].map(|f| a.text(f).to_owned()))
        .collect();
    for series in &all {
        for one in series.within(window, 1000) {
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
            for person in people {
                let refused = |key: &str| {
                    no.contains(&[series.line.clone(), key.to_owned(), person.user.clone()])
                };
                let theirs = fields.get("by").and_then(Value::as_str) == Some(person.user.as_str());
                if refused("") || refused(&key) || (private && !theirs) {
                    continue;
                }
                let (start, end) = one.timing.span(&person.zone);
                for minutes in person.minutes(&series.line, one.timing.is_days()) {
                    does(Reminder {
                        at: start - minutes * 60_000,
                        start,
                        end,
                        minutes,
                        person,
                        series,
                        one: &one,
                        private,
                    });
                }
            }
        }
    }
    Ok(())
}

pub async fn run(book: &Book<'_>, memo: Value) -> Result<Outcome> {
    let cx = book.cx;
    let from = memo.as_i64().unwrap_or(cx.now).min(cx.now);
    let mut out = Outcome {
        memo: cx.now.into(),
        ..Outcome::default()
    };
    let everybody = cx.everyones(&Query::of("reminder", 100_000)).await?;
    let people = wants(book, everybody).await?;
    let Some(longest) = people.iter().map(Wants::longest).max() else {
        return Ok(out);
    };
    let room = longest * 60_000 + DAY * 1000;
    let window = Window {
        from: from - room,
        to: cx.now + AHEAD + room,
        viewer: Zone::utc(),
    };
    let mut next: Option<i64> = None;
    // Two that were missed are one notice, the later one.
    let mut due: BTreeMap<(i64, String, About), (i64, &'static str, Fields)> = BTreeMap::new();
    each(book, &people, &window, |it| {
        if it.at > cx.now {
            next = Some(next.map_or(it.at, |n| n.min(it.at)));
        } else if it.at > from && (it.end > cx.now || cx.now - it.at < LATE) {
            let (id, about, values) = notice(it.series, it.one, it.private);
            let key = (it.start, it.person.user.clone(), about);
            let known = due.get(&key).is_some_and(|(at, ..)| *at >= it.at);
            if !known {
                due.insert(key, (it.at, id, values));
            }
        }
    })
    .await?;
    let secret = titles(cx, due.keys()).await?;
    for ((_, user, about), (_, id, mut values)) in due {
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

/// What whoever asks will be reminded of, for a device that has to say it by
/// itself, without a connection. The notice of [`run`] is `about` the same and
/// comes right after `at`, which is how a device knows that it said it already.
pub async fn ahead(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let asked = crate::look::window(book, &input).await?;
    let me = book.cx.caller.user.clone().unwrap_or_default();
    let mine = book.cx.all(Query::of("reminder", 0)).await?;
    let mine = mine
        .into_iter()
        .map(|record| (me.clone(), record))
        .collect();
    let people = wants(book, mine).await?;
    let room = people.iter().map(Wants::longest).max().unwrap_or(0) * 60_000 + DAY * 1000;
    let window = Window {
        from: asked.from - room,
        to: asked.to + room,
        viewer: asked.viewer.clone(),
    };
    let details = book.details().await?;
    let mut all = Vec::new();
    each(book, &people, &window, |it| {
        if it.at < asked.from || it.at >= asked.to {
            return;
        }
        let fields = crate::book::fields_of(it.series, it.one, &details);
        let text = |field: &str| {
            fields
                .get(field)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        let starts = match it.one.timing.is_days() {
            true => (it.person.zone)
                .clock(it.start)
                .strftime("Is on %a %-d %b %Y")
                .to_string(),
            // Read off the clock of the device that shows it.
            false => (asked.viewer)
                .clock(it.start)
                .strftime("Starts at %-H:%M")
                .to_string(),
        };
        let body: Vec<_> = [starts.as_str(), text("place")]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        all.push((
            it.at,
            json!({
                "id": it.id(), "at": it.at, "start": it.start,
                "title": text("title"), "body": body.join(", "),
                "about": format!("#event/{}", it.series.line),
            }),
        ));
    })
    .await?;
    all.sort_by(|(a, x), (b, y)| {
        a.cmp(b)
            .then_with(|| x["id"].as_str().cmp(&y["id"].as_str()))
    });
    let limit = input.number("limit").and_then(|n| usize::try_from(n).ok());
    let limit = limit.unwrap_or(60).clamp(1, 1000);
    let more = all.len() > limit;
    let all: Vec<Value> = all.into_iter().take(limit).map(|(_, it)| it).collect();
    Ok(Outcome::default().reply(json!({ "reminders": all, "more": more })))
}

/// Which event, and which one of it.
type About = (String, Option<String>);

fn notice(series: &Series, one: &Occurrence, private: bool) -> (&'static str, About, Fields) {
    let fields = series.fields(one);
    let mut values = Fields::new();
    crate::tell::when(&one.timing, &mut values);
    values.insert(
        "title".into(),
        fields.get("title").cloned().unwrap_or("Untitled".into()),
    );
    if let Some(place) = fields.get("place").filter(|_| !private) {
        values.insert("place".into(), place.clone());
    }
    let id = if one.timing.is_days() { "day" } else { "soon" };
    (id, about(series, one), values)
}

fn about(series: &Series, one: &Occurrence) -> About {
    let change = one.changed.or(one.key);
    let change = change.map(|key| change_id(&series.line, key));
    (series.line.clone(), change)
}

/// Titles of private events, for the people whose they are.
async fn titles(
    cx: &Cx,
    due: impl Iterator<Item = &(i64, String, About)> + Clone,
) -> Result<BTreeMap<(String, About), Value>> {
    let mut out = BTreeMap::new();
    let ids: BTreeSet<String> = due
        .clone()
        .flat_map(|(_, _, about)| [Some(about.0.clone()), about.1.clone()])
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
    for (_, user, about) in due {
        let of = |id: &String| found.get(&(user.clone(), id.clone()));
        if let Some(title) = about.1.as_ref().and_then(of).or_else(|| of(&about.0)) {
            out.insert((user.clone(), about.clone()), title.clone());
        }
    }
    Ok(out)
}

/// What each person wants, from their own records. A whole day begins where they
/// are, which is the zone of their account at this moment and not the one they had
/// when they asked to be reminded.
async fn wants(book: &Book<'_>, all: Vec<(String, Record)>) -> Result<Vec<Wants>> {
    let calendar = book.zone(None).await?;
    let mut out: BTreeMap<String, Wants> = BTreeMap::new();
    for (user, record) in all {
        if !out.contains_key(&user) {
            let person = book.cx.person(&user).await?;
            let zone = person.and_then(|person| book.zones.find(&person.zone));
            let wants = Wants {
                user: user.clone(),
                zone: zone.unwrap_or_else(|| calendar.clone()),
                all: Fields::new(),
                one: BTreeMap::new(),
            };
            out.insert(user.clone(), wants);
        }
        let Some(wants) = out.get_mut(&user) else {
            continue;
        };
        if record.id == "all" {
            wants.all = record.fields;
        } else {
            wants.one.insert(record.id, record.fields);
        }
    }
    Ok(out.into_values().collect())
}
