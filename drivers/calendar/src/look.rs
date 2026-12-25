//! What people and programs see: events in a stretch of time, one event in full,
//! when somebody is busy, and when everybody is free.

use crate::acts::Input;
use crate::book::{Book, fields_of};
use crate::days::{self, DAY};
use crate::series::{Occurrence, Series, Window};
use crate::timing::{Said, said};
use crate::whole::Whole;
use crate::zones::Zone;
use jiff::civil::Time as ClockTime;
use nbk_driver::*;
use std::collections::BTreeMap;

/// Most of one series that is shown at once. A rule that falls every second is
/// allowed, and nobody can look at that.
const MOST: usize = 2000;
/// Most events in one answer.
const MANY: usize = 20_000;

/// The window somebody asked for.
pub async fn window(book: &Book<'_>, input: &Input<'_>) -> Result<Window> {
    let viewer = book.zone(input.text("zone")).await?;
    let at = |field: &str| {
        let text = input
            .text(field)
            .ok_or_else(|| Error::bad_input(field, "is required"))?;
        Ok::<_, Error>(match said(field, text, book.zones)? {
            Said::Day(day) => viewer.moment(day.at(0, 0, 0, 0)),
            Said::Clock(at, zone) => zone.as_ref().unwrap_or(&viewer).moment(at),
            Said::Moment(at) => at,
        })
    };
    let (from, to) = (at("from")?, at("to")?);
    if to < from {
        return Err(Error::bad_input("to", "is before the start"));
    }
    Ok(Window { from, to, viewer })
}

/// Everything in a window, sorted by when it starts.
pub async fn look(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let (cx, input) = (book.cx, Input(given));
    let window = window(book, &input).await?;
    let all = book.within(&window).await?;
    let private = |s: &Series| s.parts.iter().any(|p| p.fields.contains_key("private"));
    let details = if all.iter().any(private) {
        book.details().await?
    } else {
        BTreeMap::new()
    };
    let mine = answers(cx, input.0).await?;
    let word = input.text("text").map(str::to_lowercase);
    let mut out = Vec::new();
    for series in &all {
        for one in series.within(&window, MOST) {
            let fields = fields_of(series, &one, &details);
            if let Some(word) = &word
                && !has(&fields, word)
            {
                continue;
            }
            out.push((
                one.timing.span(&window.viewer),
                brief(series, &one, fields, &window.viewer, &mine),
            ));
        }
    }
    // Longer ones first, so what takes days comes before what starts that day.
    out.sort_by(|((a, a_end), x), ((b, b_end), y)| {
        a.cmp(b)
            .then(b_end.cmp(a_end))
            .then_with(|| x["title"].as_str().cmp(&y["title"].as_str()))
    });
    let limit = input.number("limit").and_then(|n| usize::try_from(n).ok());
    let limit = limit.unwrap_or(MANY).clamp(1, MANY);
    let more = out.len() > limit;
    let events: Vec<Value> = out
        .into_iter()
        .take(limit)
        .map(|(_, event)| event)
        .collect();
    let mut reply = json!({ "events": events, "more": more });
    // How whoever looks likes to see it, so a screen has to ask only once.
    let settings = cx.settings().await?;
    let mine = cx
        .find("mine", "mine")
        .await?
        .unwrap_or_else(|| Record::new("mine", "mine"));
    let color = mine.fields.get("color").or_else(|| settings.get("color"));
    if let Some(color) = color.filter(|c| c.is_string()) {
        reply["color"] = color.clone();
    }
    if mine.yes("hidden") {
        reply["hidden"] = true.into();
    }
    if cx.find("feed", "feed").await?.is_some() {
        reply["follows"] = true.into();
    }
    Ok(Outcome::default().reply(reply))
}

fn has(fields: &Fields, word: &str) -> bool {
    let texts = ["title", "place", "notes"]
        .iter()
        .filter_map(|f| fields.get(*f)?.as_str());
    let tags = fields
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    texts
        .chain(tags.filter_map(Value::as_str))
        .any(|text| text.to_lowercase().contains(word))
}

/// What the caller said, by event, and by event and key.
async fn answers(cx: &Cx, _: &Fields) -> Result<BTreeMap<String, String>> {
    let Some(me) = &cx.caller.user else {
        return Ok(BTreeMap::new());
    };
    let mine = cx
        .all(Query::of("answer", 0).only("user", Is::Equal, me.clone()))
        .await?;
    let id = |a: &Record| match a.text("key") {
        "" => a.text("event").to_owned(),
        key => format!("{}_{key}", a.text("event")),
    };
    Ok(mine
        .iter()
        .map(|a| (id(a), a.text("answer").to_owned()))
        .collect())
}

/// Enough to draw an event in a calendar.
fn brief(
    series: &Series,
    one: &Occurrence,
    mut fields: Fields,
    viewer: &Zone,
    mine: &BTreeMap<String, String>,
) -> Value {
    let mut out = one.timing.show(viewer);
    out.insert("id".into(), series.parts[one.part].id.clone().into());
    for field in [
        "title", "place", "url", "color", "busy", "status", "private", "tags", "by",
    ] {
        out.extend(fields.remove_entry(field));
    }
    out.entry("busy").or_insert(true.into());
    if fields.contains_key("organizer") || fields.contains_key("organizer_user") {
        out.insert("invited".into(), true.into());
    }
    let mut answer = mine.get(&series.line);
    if let Some(key) = one.key {
        out.insert("key".into(), key.to_string().into());
        out.insert("repeats".into(), true.into());
        if one.changed.is_some() {
            out.insert("changed".into(), true.into());
        }
        let id = crate::series::change_id(&series.line, one.changed.unwrap_or(key));
        answer = mine.get(&id).or(answer);
    }
    if let Some(answer) = answer {
        out.insert("answer".into(), answer.clone().into());
    }
    out.into()
}

/// One event with everything about it.
pub async fn open(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let viewer = book.zone(input.text("zone")).await?;
    let whole = Whole::of(book, event).await?;
    let one = whole.series.target(input.key()?)?;
    let key = one.changed.or(one.key);
    let mine = answers(book.cx, input.0).await?;
    let mut out = brief(&whole.series, &one, whole.fields(&one), &viewer, &mine);
    let part = &whole.series.parts[one.part];
    let fields = whole.fields(&one);
    for field in ["notes", "links", "touched"] {
        if let Some(value) = fields.get(field) {
            out[field] = value.clone();
        }
    }
    if let Some(rule) = &part.rule {
        out["rule"] = rule.to_string().into();
        out["rule_words"] =
            crate::words::describe(rule, part.timing.start(), &part.timing.zone()).into();
    }
    let person = |guest: &crate::ics::Guest| {
        let mut out = Fields::new();
        for (field, value) in [
            ("user", &guest.user),
            ("email", &guest.email),
            ("name", &guest.name),
            ("answer", &guest.answer),
            ("note", &guest.note),
        ] {
            out.extend(value.clone().map(|v| (field.to_owned(), v.into())));
        }
        if guest.optional {
            out.insert("optional".into(), true.into());
        }
        Value::Object(out)
    };
    let guests = whole.people(key);
    // Whoever comes without being asked.
    let others = whole.answers.iter().filter(|a| a.text("key").is_empty());
    let others = others.filter(|a| {
        !guests
            .iter()
            .any(|g| g.user.as_deref() == Some(a.text("user")))
    });
    let others = others.map(|a| json!({ "user": a.text("user"), "answer": a.text("answer") }));
    out["guests"] = guests.iter().map(person).chain(others).collect();
    if let Some(organizer) = whole.organizer() {
        out["organizer"] = person(&organizer);
    }
    if let Some(reminder) = &whole.reminder {
        let field = if one.timing.is_days() {
            "days"
        } else {
            "before"
        };
        out["before"] = reminder.get(field).cloned().unwrap_or(json!([]));
    }
    Ok(Outcome::default().reply(out))
}

/// When this calendar has something, without saying what.
pub async fn busy_times(book: &Book<'_>, window: &Window) -> Result<Vec<(i64, i64)>> {
    let mut out = Vec::new();
    let all = book.within(window).await?;
    // What the owner said no to takes none of their time.
    let refused = Query::of("answer", 0).only("answer", Is::Equal, "no");
    let refused: Vec<Record> = book.cx.all(refused).await?;
    for series in &all {
        for one in series.within(window, MOST) {
            let fields = series.fields(&one);
            let text = |field: &str| fields.get(field).and_then(Value::as_str);
            let key = one
                .changed
                .or(one.key)
                .map(|k| k.to_string())
                .unwrap_or_default();
            let no = |a: &Record| {
                a.text("event") == series.line
                    && Some(a.text("user")) == text("by")
                    && (a.text("key").is_empty() || a.text("key") == key)
            };
            if fields.get("busy") == Some(&Value::Bool(false))
                || text("status") == Some("cancelled")
                || refused.iter().any(no)
            {
                continue;
            }
            let (from, to) = one.timing.span(&window.viewer);
            out.push((from.max(window.from), to.min(window.to)));
        }
    }
    Ok(joined(out))
}

/// Stretches that touch become one.
fn joined(mut all: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    all.retain(|(from, to)| from < to);
    all.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::new();
    for (from, to) in all {
        match out.last_mut() {
            Some((_, end)) if from <= *end => *end = (*end).max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

pub async fn busy(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let window = window(book, &Input(given)).await?;
    let all = busy_times(book, &window).await?;
    let all: Vec<_> = all
        .into_iter()
        .map(|(from, to)| json!([from, to]))
        .collect();
    Ok(Outcome::default().reply(json!({ "busy": all })))
}

/// How somebody wants a meeting to be.
struct Search<'a> {
    long: i64,
    zone: &'a Zone,
    opens: i64,
    closes: i64,
    weekends: bool,
}

/// Times when everybody can, or the most people if nobody can.
pub async fn find_time(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let mut window = window(book, &input).await?;
    window.from = window.from.max(book.cx.now);
    if window.to - window.from > 100 * DAY * 1000 {
        return Err(Error::bad_input("to", "is more than a hundred days away"));
    }
    let minutes = input.number("minutes").filter(|m| (1..=1440).contains(m));
    let minutes = minutes.ok_or_else(|| Error::bad_input("minutes", "must be 1 to 1440"))?;
    let hour = |field: &str, otherwise: i64| match input.text(field) {
        None => Ok::<i64, Error>(otherwise),
        Some("24:00") => Ok(DAY),
        Some(text) => {
            let at = text
                .parse::<ClockTime>()
                .map_err(|_| Error::bad_input(field, "is not a time such as 09:00"))?;
            Ok(i64::from(at.hour()) * 3600 + i64::from(at.minute()) * 60)
        }
    };
    let search = Search {
        long: minutes * 60_000,
        zone: &window.viewer,
        opens: hour("day_starts", 9 * 3600)?,
        closes: hour("day_ends", 17 * 3600)?,
        weekends: input.yes("weekends") == Some(true),
    };
    // Everybody by name, and this calendar under an empty one.
    let mut people: Vec<(String, Vec<(i64, i64)>)> =
        vec![(String::new(), busy_times(book, &window).await?)];
    if let Some(others) = input.0.get("busy").filter(|v| !v.is_null()) {
        let wrong = || Error::bad_input("busy", "should have a list of [start, end] for each name");
        for (name, times) in others.as_object().ok_or_else(wrong)? {
            let one = |pair: &Value| Some((pair.get(0)?.as_i64()?, pair.get(1)?.as_i64()?));
            let all = times.as_array().ok_or_else(wrong)?;
            let all = all
                .iter()
                .map(|p| one(p).ok_or_else(wrong))
                .collect::<Result<Vec<_>>>()?;
            people.push((name.clone(), joined(all)));
        }
    }
    let optional = input.texts("optional");
    let limit = input.number("limit").unwrap_or(10).clamp(1, 100) as usize;
    let found = free(&window, &search, &people, &optional, limit);
    let zone = &window.viewer;
    let times = found.into_iter().map(|(from, missing)| {
        let to = from + search.long;
        json!({
            "start": from, "end": to, "missing": missing,
            "from": zone.clock(from).to_string(), "to": zone.clock(to).to_string(),
        })
    });
    Ok(Outcome::default().reply(json!({ "times": times.collect::<Vec<_>>() })))
}

/// The best times, at most one of each few that overlap.
fn free(
    window: &Window,
    search: &Search<'_>,
    people: &[(String, Vec<(i64, i64)>)],
    optional: &[&str],
    limit: usize,
) -> Vec<(i64, Vec<String>)> {
    const STEP: i64 = 15 * 60;
    let mut all = Vec::new();
    let first = days::number(search.zone.clock(window.from).date());
    let last = days::number(search.zone.clock(window.to).date());
    for day in first..=last {
        if !search.weekends && days::weekday(day) >= 5 {
            continue;
        }
        let mut time = search.opens;
        while time < search.closes {
            let at = days::clock(day * DAY + time).map(|at| search.zone.moment(at));
            let end = days::clock(day * DAY + search.closes).map(|at| search.zone.moment(at));
            time += STEP;
            let (Some(from), Some(end)) = (at, end) else {
                continue;
            };
            let to = from + search.long;
            if from < window.from || to > window.to || to > end {
                continue;
            }
            let clash = |times: &[(i64, i64)]| {
                let next = times.partition_point(|(_, until)| *until <= from);
                times.get(next).is_some_and(|(start, _)| *start < to)
            };
            let missing: Vec<&str> = people
                .iter()
                .filter(|(_, t)| clash(t))
                .map(|(n, _)| n.as_str())
                .collect();
            let needed = missing.iter().filter(|n| !optional.contains(n)).count();
            all.push((needed, missing.len(), from, missing));
        }
    }
    all.sort();
    let mut out: Vec<(i64, Vec<String>)> = Vec::new();
    for (_, _, from, missing) in all {
        if out.len() == limit {
            break;
        }
        if out
            .iter()
            .all(|(other, _)| (other - from).abs() >= search.long)
        {
            out.push((from, missing.into_iter().map(str::to_owned).collect()));
        }
    }
    out
}
