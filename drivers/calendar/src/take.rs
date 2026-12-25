//! Taking in calendar files: one event, an invitation, an answer, or everything
//! from another program.

use crate::acts::{say, stamp};
use crate::book::Book;
use crate::edit::Which;
use crate::ics::{self, Found, Guest, Sheet, own_uid};
use crate::series::{Own, PLAIN, difference};
use crate::timing::{Said, said};
use crate::whole::{Whole, kept_guests};
use nbk_driver::*;
use nbk_formats::component::Components;
use std::collections::{BTreeMap, BTreeSet};

/// Who sent a file, if it came by mail.
#[derive(Debug, Clone, Copy, Default)]
pub struct Post<'a> {
    /// The address it was sent to.
    pub me: Option<&'a str>,
    /// The address it came from.
    pub sender: Option<&'a str>,
}

/// What a sheet looks like after it was a file, so two of them can be compared.
pub fn reread(book: &Book<'_>, sheet: &Sheet) -> Result<Sheet> {
    let text = ics::write(sheet, None);
    let file = nbk_formats::ics::read(text.as_bytes())?;
    let found = ics::read(&file, book.zones)?;
    let why = || {
        Error::broken(format!(
            "wrote a file it cannot read: {}",
            found.left_out.join(", ")
        ))
    };
    found.sheets.first().cloned().ok_or_else(why)
}

/// A file that was edited, for the event it stands for.
pub async fn edited(book: &Book<'_>, file: &Components, event: &Record) -> Result<Outcome> {
    let found = ics::read(file, book.zones)?;
    let [sheet] = found.sheets.as_slice() else {
        let why = found.left_out.first().cloned();
        let why = why.unwrap_or_else(|| {
            format!(
                "has {} events in it, and should have one",
                found.sheets.len()
            )
        });
        return Err(Error::bad_input("file", why));
    };
    let mut whole = Whole::of(book, event).await?;
    let old = whole.clone();
    absorb(book, &mut whole, &event.id, sheet)?;
    let one = old
        .series
        .first()
        .ok_or_else(|| Error::not_found("this event"))?;
    crate::acts::finish(book.cx, old, whole, Which::All, &one, false).await
}

/// Puts what a file changed into the event it is about.
fn absorb(book: &Book<'_>, whole: &mut Whole, part: &str, sheet: &Sheet) -> Result<()> {
    let at = whole.series.parts.iter().position(|p| p.id == part);
    let at = at.ok_or_else(|| Error::not_found("this event"))?;
    let old = reread(book, &whole.sheet(at))?;
    whole.absorb(at, &old, sheet, |sheet| reread(book, sheet))
}

fn saved(cx: &Cx, before: &[Record], whole: &mut Whole, word: &'static str) -> Outcome {
    if difference(before, &whole.records()).is_empty() {
        return Outcome::default();
    }
    stamp(whole, before, cx.now);
    let mut out = Outcome {
        changes: difference(before, &whole.records()),
        ..Outcome::default()
    };
    if let Some(one) = whole.series.first()
        && out.changes.iter().any(others_see)
    {
        out = say(out, word, whole, &one);
    }
    out
}

/// Whether a change is about more than what belongs to one person.
fn others_see(change: &Change) -> bool {
    let kind = match change {
        Change::Put(r) | Change::Patch(r) => &r.kind,
        Change::Remove { kind, .. } => kind,
        Change::Contents(_) => return true,
    };
    kind != "reminder" && kind != "detail"
}

/// A new file, whatever it is.
pub async fn file(book: &Book<'_>, file: &Components, post: Post<'_>) -> Result<Outcome> {
    let found = ics::read(file, book.zones)?;
    match found.method.as_deref() {
        Some("REPLY") => replies(book, found, post).await,
        Some("CANCEL") => cancels(book, found, post).await,
        Some(other @ ("COUNTER" | "DECLINECOUNTER" | "REFRESH" | "ADD")) => Err(
            Error::unsupported(format!("a calendar file that is a {other}")),
        ),
        _ => events(book, found, post).await,
    }
}

/// The event here that each name in a file is about.
async fn known(book: &Book<'_>, sheets: &[Sheet]) -> Result<BTreeMap<String, Record>> {
    let mut out = BTreeMap::new();
    let end = own_uid("", &book.cx.node.id);
    // Many at once are quicker found by reading all names there are.
    if sheets.len() > 50 {
        let named = Query::of("event", 0).only("uid", Is::AtLeast, "").up("uid");
        let wanted: BTreeSet<&str> = sheets.iter().map(|s| s.uid.as_str()).collect();
        let found = book.cx.all(named).await?;
        let found = found.into_iter().filter(|r| wanted.contains(r.text("uid")));
        out.extend(found.map(|r| (r.text("uid").to_owned(), r)));
    } else {
        for sheet in sheets {
            let named = Query::of("event", 1).only("uid", Is::Equal, sheet.uid.clone());
            let found = book.cx.records(&named).await?;
            out.extend(found.into_iter().map(|r| (sheet.uid.clone(), r)));
        }
    }
    let ours: Vec<&str> = sheets
        .iter()
        .filter_map(|s| s.uid.strip_suffix(&end))
        .collect();
    for some in ours.chunks(400) {
        for record in book.cx.find_all("event", some).await? {
            let uid = own_uid(&record.id, &book.cx.node.id);
            out.entry(uid).or_insert(record);
        }
    }
    Ok(out)
}

fn version(sheet: &Sheet) -> i64 {
    sheet.series.parts[0]
        .fields
        .get("sequence")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

/// Events to add, or newer versions of events that are here.
async fn events(book: &Book<'_>, mut found: Found, post: Post<'_>) -> Result<Outcome> {
    let cx = book.cx;
    if found.sheets.is_empty() {
        let why = found
            .left_out
            .first()
            .cloned()
            .unwrap_or_else(|| "has no event in it".into());
        return Err(Error::bad_input("file", why));
    }
    let known = known(book, &found.sheets).await?;
    // For a whole calendar, a few large questions instead of thousands.
    let mut all: BTreeMap<String, Whole> = BTreeMap::new();
    if known.len() > 20 {
        all.extend(
            everything(book)
                .await?
                .into_iter()
                .map(|w| (w.series.line.clone(), w)),
        );
    }
    let asked = found.method.as_deref() == Some("REQUEST");
    let mut out = Outcome::default();
    let (mut ids, mut count, mut last) = (Vec::new(), 0, None);
    for sheet in &found.sheets {
        let Some(event) = known.get(&sheet.uid) else {
            let id = cx.new_id();
            let mut whole = Whole::new(sheet, &id, cx);
            if let Some(me) = post.me {
                whole.set_invited(me);
            }
            stamp(&mut whole, &[], cx.now);
            out.changes.extend(difference(&[], &whole.records()));
            ids.push(id);
            count += 1;
            last = Some((whole, "added"));
            continue;
        };
        let line = Some(event.text("series"))
            .filter(|l| !l.is_empty())
            .unwrap_or(&event.id);
        let mut whole = match all.get(line) {
            Some(whole) => whole.clone(),
            None => Whole::of(book, event).await?,
        };
        let at = whole
            .series
            .parts
            .iter()
            .position(|p| p.id == event.id)
            .unwrap_or(0);
        let old = reread(book, &whole.sheet(at))?;
        // By mail an older version can arrive after a newer one.
        if asked && version(sheet) < version(&old) {
            found.left_out.push(format!(
                "{}: is older than what is here",
                event.text("title")
            ));
            continue;
        }
        let before = whole.records();
        let mut sheet = sheet.clone();
        if let Some(only) = sheet.series.parts[0].fields.remove("only")
            && old.series.repeats()
        {
            sheet = with_one(&old, &sheet, only.as_str().unwrap_or_default(), book)?;
        }
        if asked {
            // It says nothing about my reminders, so those stay.
            sheet.reminders.clone_from(&old.reminders);
            keep_answer(cx, post, &old, &mut sheet);
        }
        whole.absorb(at, &old, &sheet, |sheet| reread(book, sheet))?;
        ids.push(event.id.clone());
        if difference(&before, &whole.records()).is_empty() {
            continue;
        }
        stamp(&mut whole, &before, cx.now);
        let changes = difference(&before, &whole.records());
        let seen = changes.iter().any(others_see);
        out.changes.extend(changes);
        if seen {
            count += 1;
            last = Some((whole, "changed"));
        }
    }
    if let (Some((whole, word)), 1) = (&last, count)
        && let Some(one) = whole.series.first()
    {
        out = say(out, word, whole, &one);
    } else if count > 1 {
        let values = Fields::from_iter([("count".into(), count.into())]);
        out.activity.push(Activity::new("took_in", values));
    }
    Ok(out.reply(json!({ "ids": ids, "count": count, "left_out": found.left_out })))
}

/// An invitation says what the host knows about my answer, which may be old. If
/// nothing moved, what I said stays.
fn keep_answer(cx: &Cx, post: Post<'_>, old: &Sheet, new: &mut Sheet) {
    let me = Guest {
        user: cx.caller.user.clone(),
        email: post
            .me
            .map(str::to_owned)
            .or_else(|| Some(cx.caller.email.clone())),
        ..Guest::default()
    };
    if old.series.parts[0].timing != new.series.parts[0].timing {
        return;
    }
    let mine = old.guests.iter().find(|g| g.is(&me));
    if let (Some(mine), Some(theirs)) = (mine, new.guests.iter_mut().find(|g| g.is(&me)))
        && theirs.answer.is_none()
    {
        theirs.answer.clone_from(&mine.answer);
        theirs.note.clone_from(&mine.note);
    }
}

/// A series with one time replaced by what came alone.
fn with_one(old: &Sheet, one: &Sheet, only: &str, book: &Book<'_>) -> Result<Sheet> {
    let mut out = old.clone();
    let (part, piece) = (&old.series.parts[0], &one.series.parts[0]);
    let zone = part.timing.zone();
    let at = match said("file", only, book.zones)? {
        Said::Day(day) => day.at(0, 0, 0, 0),
        Said::Clock(at, Some(from)) if from != zone => zone.clock(from.moment(at)),
        Said::Clock(at, _) => at,
        Said::Moment(at) => zone.clock(at),
    };
    let key = part.key(at);
    let mut own = Own::default();
    for field in PLAIN.iter().chain(&["extra"]) {
        own.set(
            field,
            piece.fields.get(*field).unwrap_or(&Value::Null),
            part.fields.get(*field),
        );
    }
    let planned = part.timing.at(at);
    own.timing = (planned != piece.timing).then(|| piece.timing.clone());
    out.series.own.insert(key, own);
    Ok(out)
}

/// What guests answered.
async fn replies(book: &Book<'_>, found: Found, post: Post<'_>) -> Result<Outcome> {
    let known = known(book, &found.sheets).await?;
    let (mut out, mut left_out, mut ids) = (Outcome::default(), found.left_out, Vec::new());
    for sheet in &found.sheets {
        let Some(event) = known.get(&sheet.uid) else {
            left_out.push("an answer to something that is not in this calendar".into());
            continue;
        };
        let mut whole = Whole::of(book, event).await?;
        let before = whole.records();
        let only = sheet.series.parts[0]
            .fields
            .get("only")
            .and_then(Value::as_str);
        let key = match only {
            Some(only) => {
                let old = whole.sheet(
                    whole
                        .series
                        .parts
                        .iter()
                        .position(|p| p.id == event.id)
                        .unwrap_or(0),
                );
                with_one(&old, sheet, only, book)?
                    .series
                    .own
                    .keys()
                    .find(|k| !old.series.own.contains_key(k))
                    .copied()
                    .or_else(|| key_of(&whole, only, book))
            }
            None => None,
        };
        let one = whole.series.target(key)?;
        for said in &sheet.guests {
            let listed = whole.people(None).into_iter().find(|g| g.is(said));
            let from_them = post.sender.is_none_or(|sender| {
                said.email
                    .as_deref()
                    .is_some_and(|e| e.eq_ignore_ascii_case(sender))
            });
            // Anybody can send a mail that says somebody else is not coming.
            let Some(guest) = listed.filter(|_| from_them) else {
                left_out.push(format!(
                    "an answer of {}, who was not asked or did not send it",
                    said.called()
                ));
                continue;
            };
            let (answer, note) = (said.answer.as_deref(), said.note.as_deref());
            match (&guest.user, key) {
                (Some(user), _) => whole.set_answer(user, key, answer, note, Some(book.cx.now)),
                (None, Some(key)) => whole.set_answer_from(&guest, key, answer),
                (None, None) => {
                    let said = Guest {
                        answer: said.answer.clone(),
                        note: said.note.clone(),
                        ..guest.clone()
                    };
                    whole.add_guest(&said);
                }
            }
            let mut values = crate::tell::sentence(&whole, &one);
            values.insert("answer".into(), answer.unwrap_or("nothing").into());
            let line = crate::tell::about(&guest, ("user_answer", "their_answer"), &values);
            values = line.values.clone();
            match whole.is_private() {
                true => out = say(out, "changed", &whole, &one),
                false => out.activity.push(line),
            }
            // Somebody with an account here said so themselves already.
            let maker = whole.maker.as_ref().and_then(|m| m.user.clone());
            if let Some(user) = maker.filter(|_| guest.user.is_none()) {
                let about = Some(format!("#event/{}", whole.series.line));
                out.notices.push(Notice {
                    to: To::User(user),
                    id: "their_answer".into(),
                    values,
                    about,
                    file: None,
                });
            }
        }
        out.changes.extend(difference(&before, &whole.records()));
        ids.push(event.id.clone());
    }
    if out.changes.is_empty() {
        (out.activity, out.notices) = (Vec::new(), Vec::new());
    }
    Ok(out.reply(json!({ "ids": ids, "count": ids.len(), "left_out": left_out })))
}

fn key_of(whole: &Whole, only: &str, book: &Book<'_>) -> Option<crate::series::Key> {
    let part = whole.series.parts.first()?;
    let zone = part.timing.zone();
    let at = match said("file", only, book.zones).ok()? {
        Said::Day(day) => day.at(0, 0, 0, 0),
        Said::Clock(at, Some(from)) if from != zone => zone.clock(from.moment(at)),
        Said::Clock(at, _) => at,
        Said::Moment(at) => zone.clock(at),
    };
    Some(part.key(at))
}

/// What somebody who invited called off. It stays in the calendar, crossed out,
/// so nobody wonders where it went.
async fn cancels(book: &Book<'_>, found: Found, post: Post<'_>) -> Result<Outcome> {
    let known = known(book, &found.sheets).await?;
    let (mut out, mut left_out, mut ids) = (Outcome::default(), found.left_out, Vec::new());
    for sheet in &found.sheets {
        let Some(event) = known.get(&sheet.uid) else {
            left_out.push("something was called off that is not in this calendar".into());
            continue;
        };
        let mut whole = Whole::of(book, event).await?;
        let host = whole.organizer().filter(|_| whole.is_theirs());
        let sender = Guest {
            email: post.sender.map(str::to_owned),
            ..Guest::default()
        };
        let allowed = host.is_some_and(|host| post.sender.is_none() || host.is(&sender));
        if !allowed {
            left_out.push(format!(
                "{}: only whoever invited can call it off",
                event.text("title")
            ));
            continue;
        }
        let before = whole.records();
        let only = sheet.series.parts[0]
            .fields
            .get("only")
            .and_then(Value::as_str);
        let key = only.and_then(|only| key_of(&whole, only, book));
        let which = if key.is_some() {
            Which::One
        } else {
            Which::All
        };
        let one = whole.series.target(key)?;
        let wish = crate::edit::Wish {
            fields: Fields::from_iter([("status".into(), "cancelled".into())]),
            ..crate::edit::Wish::default()
        };
        whole.edit(which, &one, &wish)?;
        let more = saved(book.cx, &before, &mut whole, "changed");
        out.changes.extend(more.changes);
        out.activity.extend(more.activity);
        ids.push(event.id.clone());
    }
    Ok(out.reply(json!({ "ids": ids, "count": ids.len(), "left_out": left_out })))
}

/// Every event with all that belongs to it, in a few questions and not a few for
/// each event.
pub async fn everything(book: &Book<'_>) -> Result<Vec<Whole>> {
    let cx = book.cx;
    let by = async |kind: &str, field: &str| -> Result<BTreeMap<String, Vec<Record>>> {
        let mut out: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        for record in cx.all(Query::of(kind, 0)).await? {
            let of = match record.text(field) {
                "" => record.id.clone(),
                of => of.to_owned(),
            };
            out.entry(of).or_default().push(record);
        }
        Ok(out)
    };
    let events = by("event", "series").await?;
    let mut changes = by("change", "series").await?;
    let (mut guests, mut answers) = (by("guest", "event").await?, by("answer", "event").await?);
    let details = book.details().await?;
    let mut reminders = BTreeMap::new();
    if cx.caller.user.is_some() {
        let all = cx.all(Query::of("reminder", 0)).await?;
        reminders.extend(all.into_iter().map(|r| (r.id, r.fields)));
    }
    let mut makers: BTreeMap<String, Guest> = BTreeMap::new();
    let mut out = Vec::with_capacity(events.len());
    for (line, events) in events {
        let changes = changes.remove(&line).unwrap_or_default();
        let Ok(series) = crate::series::Series::read(&line, &events, &changes, book.zones) else {
            continue;
        };
        let start = format!("{line}_");
        let mine = details
            .iter()
            .filter(|(id, _)| **id == line || id.starts_with(&start));
        let mut details: BTreeMap<_, _> = mine
            .map(|(id, fields)| (id.clone(), fields.clone()))
            .collect();
        let mut guests = guests.remove(&line).unwrap_or_default();
        guests.extend(kept_guests(&mut details, &line));
        let by = events
            .first()
            .map(|e| e.text("by").to_owned())
            .filter(|b| !b.is_empty() && !guests.is_empty());
        if let Some(by) = &by
            && !makers.contains_key(by)
        {
            makers.insert(by.clone(), crate::whole::somebody(cx, by).await?);
        }
        out.push(Whole {
            details,
            answers: answers.remove(&line).unwrap_or_default(),
            reminder: reminders.remove(&line),
            maker: by.and_then(|by| makers.get(&by).cloned()),
            node: cx.node.id.clone(),
            me: cx.caller.user.clone(),
            guests,
            series,
        });
    }
    Ok(out)
}

/// The whole calendar as one file.
pub async fn as_file(book: &Book<'_>) -> Result<String> {
    let all = everything(book).await?;
    let sheets: Vec<Sheet> = all
        .iter()
        .flat_map(|w| (0..w.series.parts.len()).map(|i| w.sheet(i)))
        .collect();
    Ok(ics::write_all(&sheets, None, Some(&book.cx.node.name)))
}
