//! What people do with events.

use crate::book::Book;
use crate::edit::{Which, Wish};
use crate::ics::{Guest, Sheet};
use crate::rule::Rule;
use crate::series::{Key, Occurrence, PLAIN, Part, Series, difference, is_empty};
use crate::tell::{self, News};
use crate::timing::{Said, Timing, asked, said};
use crate::whole::Whole;
use crate::zones::Zones;
use nbk_driver::*;

/// What somebody filled in.
pub struct Input<'a>(pub &'a Fields);

impl<'a> Input<'a> {
    pub fn text(&self, field: &str) -> Option<&'a str> {
        let text = self.0.get(field).and_then(Value::as_str).map(str::trim);
        text.filter(|t| !t.is_empty())
    }
    pub fn number(&self, field: &str) -> Option<i64> {
        let value = self.0.get(field)?;
        value.as_i64().or_else(|| value.as_f64().map(|n| n as i64))
    }
    pub fn yes(&self, field: &str) -> Option<bool> {
        self.0.get(field).and_then(Value::as_bool)
    }
    pub fn texts(&self, field: &str) -> Vec<&'a str> {
        let all = self.0.get(field).and_then(Value::as_array);
        all.into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }
    pub fn numbers(&self, field: &str) -> Option<Vec<i64>> {
        let all = self.0.get(field).filter(|v| !v.is_null())?.as_array()?;
        let mut all: Vec<i64> = all
            .iter()
            .filter_map(|n| n.as_f64().map(|n| n as i64))
            .collect();
        all.sort_unstable();
        all.dedup();
        Some(all)
    }
    /// Whether it is there, also if only to clear something.
    pub fn has(&self, field: &str) -> bool {
        self.0.contains_key(field)
    }
    pub fn key(&self) -> Result<Option<Key>> {
        self.text("key").map(str::parse).transpose()
    }

    /// Everything about an event but its time, as far as it was filled in.
    fn plain(&self) -> Result<Fields> {
        let mut out = Fields::new();
        for field in PLAIN.iter().filter(|f| self.has(f)) {
            let mut value = self.0[*field].clone();
            if let Value::String(text) = &value {
                value = tidy(text, *field == "title").into();
            }
            if *field == "title" && is_empty(&value) {
                return Err(Error::bad_input("title", "cannot be empty"));
            }
            out.insert((*field).to_owned(), value);
        }
        Ok(out)
    }

    /// `None` if nobody said anything about it, `Some(None)` to stop repeating.
    fn rule(&self, zones: &Zones) -> Result<Option<Option<Rule>>> {
        if !self.has("repeats") {
            return Ok(None);
        }
        let Some(text) = self.text("repeats") else {
            return Ok(Some(None));
        };
        if text.to_ascii_uppercase().contains("FREQ=") {
            return Ok(Some(Some(text.parse()?)));
        }
        let rule = crate::words::repeats(text, zones);
        let why = || {
            Error::bad_input(
                "repeats",
                format!("{text:?} is not clear. Try: every 2 weeks on Monday"),
            )
        };
        rule.ok_or_else(why).map(|rule| Some(Some(rule)))
    }
}

/// Text without what nobody can see.
pub fn tidy(text: &str, one_line: bool) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let seen = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    let text: String = text.chars().filter(seen).collect();
    match one_line {
        true => text.split_whitespace().collect::<Vec<_>>().join(" "),
        false => text.trim().to_owned(),
    }
}

/// Which ones somebody means. Without a word it is this one, if they said which.
fn which(input: &Input<'_>, series: &Series, key: Option<Key>) -> Result<Which> {
    match input.text("which") {
        Some("one") if key.is_none() && series.repeats() => {
            Err(Error::bad_input("key", "says which one, and is missing"))
        }
        Some("later") if key.is_none() && series.repeats() => Err(Error::bad_input(
            "key",
            "says from which one on, and is missing",
        )),
        Some("one") => Ok(Which::One),
        Some("later") => Ok(Which::Later),
        None if key.is_some() => Ok(Which::One),
        _ => Ok(Which::All),
    }
}

/// Makes an event.
pub async fn add(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let (cx, input) = (book.cx, Input(given));
    let zone = book.zone(input.text("zone")).await?;
    let start = input
        .text("start")
        .ok_or_else(|| Error::bad_input("start", "is required"))?;
    let timing = asked(
        said("start", start, book.zones)?,
        input.text("end"),
        &zone,
        book.zones,
    )?;
    let mut fields = input.plain()?;
    fields.retain(|_, value| !is_empty(value));
    // A birthday does not keep anybody from working.
    fields.entry("busy").or_insert((!timing.is_days()).into());
    if let Some(me) = &cx.caller.user {
        fields.insert("by".into(), me.clone().into());
    }
    let mut part = Part {
        id: cx.new_id(),
        fields,
        timing,
        rule: input.rule(book.zones)?.flatten(),
        also: Vec::new(),
        shift: 0,
        since: None,
    };
    part.snap();
    let mut whole = Whole::load(book, Series::new(part)).await?;
    if let Some(before) = input.numbers("before") {
        whole.set_reminders(&before);
    }
    let mut invited = Vec::new();
    for text in input.texts("guests") {
        let guest = tell::who(cx, text).await?;
        whole.add_guest(&guest);
        invited.push(guest);
    }
    if input.yes("private") == Some(true) {
        if !invited.is_empty() {
            return Err(no_guests());
        }
        whole.hide();
    }
    let id = whole.series.line.clone();
    let mut out = Outcome::default().reply(json!({ "id": id }));
    let one = whole.series.target(None)?;
    stamp(&mut whole, &[], cx.now);
    out = say(out, "added", &whole, &one);
    if !invited.is_empty() {
        let sheets = all_sheets(&whole);
        let values = tell::sentence(&whole, &one);
        out = tell::guests(cx, out, &id, News::Invited, (&invited, &sheets), values).await?;
    }
    out.changes.extend(difference(&[], &whole.records()));
    Ok(out)
}

fn no_guests() -> Error {
    Error::bad_input(
        "private",
        "events have no guests, because everybody could see who comes",
    )
}

/// Changes an event, or some times of it.
pub async fn change(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let mut whole = Whole::of(book, event).await?;
    let old = whole.clone();
    let key = input.key()?;
    let one = whole.series.target(key)?;
    let which = which(&input, &whole.series, key)?;
    if let Some(private) = input.yes("private")
        && private != whole.is_private()
    {
        if which != Which::All && whole.series.repeats() {
            return Err(Error::bad_input("private", "goes for all of them"));
        }
        if private && !whole.guests.is_empty() {
            return Err(no_guests());
        }
        let nobody = whole
            .series
            .parts
            .iter()
            .all(|p| !p.fields.contains_key("by"));
        if !whole.is_mine() && !nobody {
            return Err(Error::bad_input(
                "private",
                "only whoever made this event can change that",
            ));
        }
        if private { whole.hide() } else { whole.show() }
    }
    let wish = Wish {
        fields: input.plain()?,
        timing: new_timing(book, &input, &one.timing).await?,
        rule: input.rule(book.zones)?,
    };
    whole.edit(which, &one, &wish)?;
    finish(book.cx, old, whole, which, &one, true).await
}

/// When it will be, going by what somebody filled in and when it is now.
async fn new_timing(book: &Book<'_>, input: &Input<'_>, now: &Timing) -> Result<Option<Timing>> {
    let (start, end, zone) = (input.text("start"), input.text("end"), input.text("zone"));
    if start.is_none() && end.is_none() && zone.is_none() {
        return Ok(None);
    }
    let own = match (zone, now) {
        (None, Timing::Clock { zone, .. }) => zone.clone(),
        _ => book.zone(zone).await?,
    };
    let from = match start {
        Some(text) => said("start", text, book.zones)?,
        None => match now {
            Timing::Days { first, .. } => Said::Day(*first),
            Timing::Clock { from, .. } => Said::Clock(*from, Some(own.clone())),
        },
    };
    let days = matches!(from, Said::Day(_));
    let timing = asked(from, end, &own, book.zones)?;
    // Without a new end it stays as long as it was.
    let keeps = end.is_none() && days == now.is_days();
    if !keeps {
        return Ok(Some(timing));
    }
    let same = match (&timing, now) {
        (Timing::Clock { zone, .. }, Timing::Clock { from, to_zone, .. }) => {
            let long = now.length();
            let to = to_zone
                .as_ref()
                .unwrap_or(zone)
                .clock(zone.moment(*from) + long);
            Timing::Clock {
                from: *from,
                to,
                zone: zone.clone(),
                to_zone: to_zone.clone(),
            }
        }
        _ => now.clone(),
    };
    Ok(Some(same.at(timing.start()).checked()?))
}

/// Takes an event out, or some times of it.
pub async fn remove(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let mut whole = Whole::of(book, event).await?;
    let old = whole.clone();
    let key = input.key()?;
    let one = whole.series.target(key)?;
    let which = which(&input, &whole.series, key)?;
    whole.remove(which, &one);
    finish(book.cx, old, whole, which, &one, true).await
}

/// Saves the difference, says so, and tells the guests. Without `letters` only
/// the ones here, for a program that writes to addresses itself.
pub async fn finish(
    cx: &Cx,
    old: Whole,
    mut new: Whole,
    which: Which,
    one: &Occurrence,
    letters: bool,
) -> Result<Outcome> {
    let before = old.records();
    let all_moved = moves(&old.series, &new.series);
    let moved = all_moved || own_times(&old.series) != own_times(&new.series);
    let gone = new.series.parts.is_empty() || new.series.target(one.key).is_err();
    // One time that moved keeps the answers for all of them. The guests hear
    // about it, and can say something else for that one.
    if all_moved && !gone && which != Which::One {
        new.ask_again(cx.caller.user.as_deref());
    }
    stamp(&mut new, &before, cx.now);
    let changes = difference(&before, &new.records());
    let mut out = Outcome::default();
    if changes.is_empty() {
        return Ok(out);
    }
    let after = if gone {
        None
    } else {
        new.series.target(one.key).ok()
    };
    let (word, news) = match (&after, moved) {
        (None, _) => ("removed", News::Cancelled),
        (Some(_), true) => ("moved", News::Moved),
        (Some(_), false) => ("changed", News::Changed),
    };
    let (seen, at) = match &after {
        Some(after) => (&new, after),
        None => (&old, one),
    };
    out = say(out, word, seen, at);
    if let Some(after) = &after {
        let id = &new.series.parts[after.part].id;
        out.reply = json!({ "id": id, "key": after.key.map(|k| k.to_string()) });
    }
    // Nobody hears about a private event from us, and no letter with an address
    // on it lies here for others to read.
    let quiet = old.is_private() || new.is_private();
    if !quiet && !old.is_theirs() && !old.guests.is_empty() {
        let values = tell::sentence(seen, at);
        let (kept, taken) = sheets_to_tell(&old, &new, which, one);
        let mut people = old.people(None);
        people.retain(|guest| letters || guest.user.is_some());
        let line = &old.series.line;
        out = tell::guests(cx, out, line, news, (&people, &kept), values.clone()).await?;
        out = tell::guests(cx, out, line, News::Cancelled, (&people, &taken), values).await?;
        // Two notices about the same change are one too many.
        let mut told = std::collections::BTreeSet::new();
        out.notices.retain(|n| match &n.to {
            To::User(user) => told.insert(user.clone()),
            _ => true,
        });
    }
    if new.is_private() && !old.is_private() {
        // What still waits says the title, and who was asked.
        let waiting = Query::of("letter", 0).only("event", Is::Equal, new.series.line.clone());
        let gone = cx.all(waiting).await?.into_iter().map(|l| Change::Remove {
            kind: l.kind,
            id: l.id,
        });
        out.changes.extend(gone);
    }
    out.changes.extend(changes);
    Ok(out)
}

/// The times of a series that are at a time of their own.
fn own_times(series: &Series) -> Vec<(Key, Timing)> {
    let own = series.own.iter();
    own.filter_map(|(key, own)| Some((*key, own.timing.clone()?)))
        .collect()
}

/// Whether a whole series falls at another time now, or a later part of it.
fn moves(old: &Series, new: &Series) -> bool {
    let part = |p: &Part| {
        new.parts
            .iter()
            .any(|n| n.id == p.id && n.timing != p.timing)
    };
    // A new part starts where the old one would have been, unless it moved.
    let split = |p: &Part| {
        old.parts.iter().all(|o| o.id != p.id)
            && p.since
                .is_some_and(|k| old.find(k).is_none_or(|o| o.planned != p.timing))
    };
    old.parts.iter().any(part) || new.parts.iter().any(split)
}

/// What guests should have now, and what they should no longer have.
fn sheets_to_tell(
    old: &Whole,
    new: &Whole,
    which: Which,
    one: &Occurrence,
) -> (Vec<Sheet>, Vec<Sheet>) {
    let gone = new.series.parts.is_empty() || new.series.target(one.key).is_err();
    if gone && which == Which::One && old.series.repeats() {
        // Programs want to hear which one it is, and not only that it is missing.
        let mut sheet = old.sheet(one.part);
        let part = &mut sheet.series.parts[0];
        part.fields.insert("only".into(), only(&one.planned).into());
        (part.rule, part.timing) = (None, one.timing.clone());
        part.also.clear();
        sheet.series.own.clear();
        sheet.answers.clear();
        return (Vec::new(), vec![sheet]);
    }
    let of = |whole: &Whole| -> Vec<Sheet> { all_sheets(whole) };
    let (before, after) = (of(old), of(new));
    let id = |sheet: &Sheet| sheet.series.parts[0].id.clone();
    let taken = before
        .iter()
        .filter(|b| !after.iter().any(|a| id(a) == id(b)))
        .cloned()
        .collect();
    let kept = after.into_iter().filter(|a| !before.contains(a)).collect();
    (kept, taken)
}

/// The planned time of one of a series, as text.
fn only(planned: &Timing) -> String {
    let at = planned.start();
    match planned {
        Timing::Days { first, .. } => first.to_string(),
        Timing::Clock { zone, .. } => match zone.name.as_deref() {
            None => at.to_string(),
            Some("UTC") => format!("{at}Z"),
            Some(name) => format!("{at}[{name}]"),
        },
    }
}

fn all_sheets(whole: &Whole) -> Vec<Sheet> {
    (0..whole.series.parts.len())
        .map(|i| whole.sheet(i))
        .collect()
}

/// Notes on everything that is different when that was, and which version it is.
pub fn stamp(whole: &mut Whole, before: &[Record], now: Time) {
    let find = |kind: &str, id: &str| before.iter().find(|r| r.kind == kind && r.id == id);
    let line = whole.series.line.clone();
    // Nobody is told that something personal changed, so the event has to say it,
    // or another device of the same person never asks.
    let of = |all: &[Record]| -> Vec<Record> {
        let hidden = all.iter().filter(|r| r.kind == "detail");
        hidden.cloned().collect()
    };
    let mut hidden = of(before) != of(&whole.records());
    let mark = |fields: &mut Fields, old: Option<&Record>| {
        fields.insert("touched".into(), now.into());
        if let Some(old) = old {
            let version = old.number("sequence").unwrap_or(0) + 1;
            fields.insert("sequence".into(), version.into());
        }
    };
    for part in &mut whole.series.parts {
        let (new, old) = (part.record(&line), find("event", &part.id));
        if old != Some(&new) || std::mem::take(&mut hidden) {
            mark(&mut part.fields, old);
        }
    }
    let versions: Vec<_> = whole
        .series
        .parts
        .iter()
        .map(|p| p.fields.get("sequence").cloned())
        .collect();
    let keys: Vec<Key> = whole.series.own.keys().copied().collect();
    for key in keys {
        let version = whole
            .series
            .part_of(key)
            .and_then(|part| versions[part].clone());
        let Some(own) = whole.series.own.get_mut(&key) else {
            continue;
        };
        let new = own.record(&line, key);
        let old = find("change", &new.id);
        if old != Some(&new) {
            mark(&mut own.fields, old);
            if old.is_none()
                && let Some(version) = version
            {
                own.fields.insert("sequence".into(), version);
            }
        }
    }
}

/// A line in the activity list, which never says what is private.
pub fn say(mut out: Outcome, word: &'static str, whole: &Whole, one: &Occurrence) -> Outcome {
    let word = if whole.is_private() { "private" } else { word };
    let values = tell::sentence(whole, one);
    let word = tell::worded(word, &values);
    out.activity.push(Activity::new(word, values));
    out
}

/// Puts people on the list and asks them.
pub async fn invite(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let (cx, input) = (book.cx, Input(given));
    let mut whole = Whole::of(book, event).await?;
    if whole.is_private() {
        return Err(no_guests());
    }
    ours(&whole)?;
    let before = whole.records();
    let mut new: Vec<Guest> = Vec::new();
    for text in input.texts("guests") {
        let mut guest = tell::who(cx, text).await?;
        guest.optional = input.yes("optional") == Some(true);
        if !whole.people(None).iter().any(|g| g.is(&guest)) {
            whole.add_guest(&guest);
            new.push(guest);
        }
    }
    let mut out = Outcome::default();
    let changes = difference(&before, &whole.records());
    if changes.is_empty() {
        return Ok(out);
    }
    let one = whole
        .series
        .first()
        .ok_or_else(|| Error::not_found("this event"))?;
    let values = tell::sentence(&whole, &one);
    tell::note(&mut out, &tell::INVITED, &new, &values);
    out.changes = changes;
    let sheets = all_sheets(&whole);
    tell::guests(
        cx,
        out,
        &whole.series.line,
        News::Invited,
        (&new, &sheets),
        values,
    )
    .await
}

fn ours(whole: &Whole) -> Result<()> {
    match whole.is_theirs() {
        true => Err(Error::bad_input("guests", "are up to whoever invited you")),
        false => Ok(()),
    }
}

/// Takes people off the list and tells them.
pub async fn uninvite(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let (cx, input) = (book.cx, Input(given));
    let mut whole = Whole::of(book, event).await?;
    ours(&whole)?;
    let before = whole.records();
    let sheets = all_sheets(&whole);
    let mut gone = Vec::new();
    for text in input.texts("guests") {
        let called = |g: &Guest| {
            let all = [&g.user, &g.email, &g.name];
            all.into_iter()
                .flatten()
                .any(|t| t.eq_ignore_ascii_case(text.trim()))
        };
        let found = whole.people(None).into_iter().find(called);
        let guest = found
            .ok_or_else(|| Error::bad_input("guests", format!("{text:?} is not on the list")))?;
        whole.remove_guest(&guest);
        gone.push(guest);
    }
    if whole.is_private() {
        stamp(&mut whole, &before, cx.now);
    }
    let mut out = Outcome {
        changes: difference(&before, &whole.records()),
        ..Outcome::default()
    };
    if out.changes.is_empty() {
        return Ok(out);
    }
    let one = whole
        .series
        .first()
        .ok_or_else(|| Error::not_found("this event"))?;
    if whole.is_private() {
        return Ok(say(out, "changed", &whole, &one));
    }
    let values = tell::sentence(&whole, &one);
    tell::note(&mut out, &tell::UNINVITED, &gone, &values);
    tell::guests(
        cx,
        out,
        &whole.series.line,
        News::Cancelled,
        (&gone, &sheets),
        values,
    )
    .await
}

/// Says whether you come.
pub async fn answer(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let (cx, input) = (book.cx, Input(given));
    let me = cx
        .caller
        .user
        .clone()
        .ok_or_else(|| Error::unsupported("an answer of nobody"))?;
    let mut whole = Whole::of(book, event).await?;
    let host = whole.organizer().filter(|_| whole.is_theirs());
    if whole.is_private() && host.is_some_and(|host| host.user.is_none()) {
        return Err(Error::bad_input(
            "answer",
            "would lie here as a letter that others can read, and this event is private. \
             Answer the mail it came with",
        ));
    }
    let before = whole.records();
    let key = input.key()?;
    let one = whole.series.target(key)?;
    let key = key.and(one.changed.or(one.key));
    let answer = input.text("answer").filter(|a| *a != "none");
    whole.set_answer(&me, key, answer, input.text("note"), Some(cx.now));
    let mut out = Outcome {
        changes: difference(&before, &whole.records()),
        ..Outcome::default()
    };
    if out.changes.is_empty() {
        return Ok(out);
    }
    let mut values = tell::sentence(&whole, &one);
    values.insert("answer".into(), answer.unwrap_or("nothing").into());
    let line = if answer.is_some() {
        "answered"
    } else {
        "took_back"
    };
    out.activity.push(Activity::new(line, values.clone()));
    values.insert("who".into(), me.clone().into());
    let about = Some(format!("#event/{}", whole.series.line));
    if !whole.is_theirs() {
        if let Some(by) = whole
            .maker
            .as_ref()
            .and_then(|m| m.user.clone())
            .filter(|_| answer.is_some())
        {
            let to = To::User(by);
            out.notices.push(Notice {
                to,
                id: "answered".into(),
                values,
                about,
                file: None,
            });
        }
        return Ok(out);
    }
    // Whoever invited has a calendar of their own, and gets the answer there.
    let reply = reply(&whole, &one, key, cx);
    let organizer = whole.organizer().unwrap_or_default();
    if let Some(user) = organizer.user {
        let file = cx
            .put_blob(
                "invitations",
                crate::ics::write(&reply, Some("REPLY")).into_bytes(),
            )
            .await?;
        let to = To::User(user);
        out.notices.push(Notice {
            to,
            id: "answered".into(),
            values,
            about: None,
            file: Some(file),
        });
    } else if let Some(email) = organizer.email {
        let title = values
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let subject = match answer {
            Some("yes") => format!("Accepted: {title}"),
            Some("no") => format!("Declined: {title}"),
            _ => format!("Maybe: {title}"),
        };
        let (part, line) = (&whole.series.parts[one.part].id, &whole.series.line);
        let file = crate::ics::write(&reply, Some("REPLY"));
        out = tell::letter(cx, out, (part, line), ("reply", &subject), &[&email], file).await?;
    }
    Ok(out)
}

/// The answer as a file: the event with nobody on it but whoever answers.
fn reply(whole: &Whole, one: &Occurrence, key: Option<Key>, cx: &Cx) -> Sheet {
    let mut sheet = whole.sheet(one.part);
    let me = Guest {
        user: cx.caller.user.clone(),
        email: Some(cx.caller.email.clone()).filter(|e| !e.is_empty()),
        ..Guest::default()
    };
    // Under the address that was invited, or nobody there knows who this is.
    let part = &sheet.series.parts[0].fields;
    let invited = part.get("me").and_then(Value::as_str);
    let invited = invited.map(|e| Guest {
        email: Some(e.to_owned()),
        ..Guest::default()
    });
    let listed = whole
        .people(key)
        .into_iter()
        .find(|g| g.is(&me) || invited.as_ref().is_some_and(|i| g.is(i)));
    let mut mine = listed.unwrap_or_else(|| Guest {
        name: Some(cx.caller.name.clone()),
        ..me
    });
    if let Some(address) = invited.and_then(|i| i.email) {
        mine.email = Some(address);
    }
    let said = whole.answers.iter().find(|a| {
        Some(a.text("user")) == cx.caller.user.as_deref()
            && a.text("key") == key.map(|k| k.to_string()).unwrap_or_default()
    });
    mine.answer = said.map(|a| a.text("answer").to_owned());
    mine.note = said
        .map(|a| a.text("note").to_owned())
        .filter(|n| !n.is_empty());
    sheet.guests = vec![mine];
    sheet.answers.clear();
    sheet.series.own.clear();
    let part = &mut sheet.series.parts[0];
    if key.is_some() {
        part.fields.insert("only".into(), only(&one.planned).into());
        (part.rule, part.timing) = (None, one.timing.clone());
        part.also.clear();
    }
    sheet
}

/// When to be reminded of one event, or as for everything else.
pub async fn remind(book: &Book<'_>, event: &Record, given: &Fields) -> Result<Outcome> {
    let mut whole = Whole::of(book, event).await?;
    let before = whole.records();
    let asked = Input(given).numbers("before");
    match asked {
        // Never for this one, which is not the same as nothing said.
        Some(none) if none.is_empty() => {
            whole.reminder = Some(Fields::from_iter([
                ("before".into(), json!([])),
                ("days".into(), json!([])),
            ]));
        }
        Some(some) => whole.set_reminders(&some),
        None => whole.reminder = None,
    }
    if let Some(reminder) = &mut whole.reminder {
        reminder.insert(
            "zone".into(),
            book.zone(None)
                .await?
                .name
                .unwrap_or_else(|| "UTC".into())
                .into(),
        );
    }
    let mut out = Outcome {
        changes: difference(&before, &whole.records()),
        ..Outcome::default()
    };
    out = out.wake("remind", book.cx.now);
    Ok(out)
}

/// When to be reminded of everything in this calendar.
pub async fn remind_all(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let mut record = Record::new("reminder", "all");
    for field in ["before", "days"] {
        record.fields.insert(
            field.into(),
            input.numbers(field).unwrap_or_default().into(),
        );
    }
    let zone = book.zone(None).await?.name.unwrap_or_else(|| "UTC".into());
    Ok(Outcome::default()
        .put(record.with("zone", zone))
        .wake("remind", book.cx.now))
}

/// How somebody likes to see this calendar.
pub async fn look_like(cx: &Cx, given: &Fields) -> Result<Outcome> {
    let mut mine = cx
        .find("mine", "mine")
        .await?
        .unwrap_or_else(|| Record::new("mine", "mine"));
    mine.fields.extend(given.clone());
    mine.fields.retain(|_, value| !value.is_null());
    Ok(Outcome::default().put(mine))
}
