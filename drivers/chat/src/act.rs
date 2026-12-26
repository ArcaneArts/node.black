//! What people do with a message once it is there, and how a channel is set up.

use crate::bring;
use crate::send::{self, Sender, describe, heard, set_list};
use crate::text;
use nbk_driver::*;

/// What goes when a message is deleted. The rest stays, so a thread keeps its
/// place and the order has no holes.
pub const CONTENT: &[&str] = &[
    "answers",
    "mentions",
    "calls",
    "has",
    "files",
    "blobs",
    "attached",
    "filed",
    "options",
    "many",
    "until",
    "closed",
    "edited",
    "pinned",
    "pinned_by",
];

/// Whoever is asking.
pub fn me(cx: &Cx) -> Result<&str> {
    let user = cx.caller.user.as_deref();
    user.ok_or_else(|| Error::broken("nobody is asking"))
}

/// Values for a line in the activity list that has none.
fn nothing() -> Record {
    Record::new("message", "")
}

fn yes(input: &Fields, name: &str) -> bool {
    input.get(name).and_then(Value::as_bool) != Some(false)
}

fn not_gone(message: &Record) -> Result<()> {
    if message.fields.contains_key("gone") {
        return Err(Error::bad_input("message", "was deleted"));
    }
    Ok(())
}

/// Only its author, or an Admin where that is allowed.
fn may(cx: &Cx, message: &Record, admins: bool) -> Result<()> {
    if message.text("from") == me(cx)? || (admins && cx.caller.level >= Level::Admin) {
        return Ok(());
    }
    if admins {
        let needs = Level::Admin;
        return Err(Error::NoAccess { needs });
    }
    let why = "was written by somebody else";
    Err(Error::bad_input("message", why))
}

/// The fields that differ, as a patch.
fn difference(old: &Record, new: &Record) -> Record {
    let mut patch = Record::new(&old.kind, &old.id);
    for (field, value) in &new.fields {
        if old.fields.get(field) != Some(value) {
            patch.fields.insert(field.clone(), value.clone());
        }
    }
    for field in old.fields.keys().filter(|f| !new.fields.contains_key(*f)) {
        patch.fields.insert(field.clone(), Value::Null);
    }
    patch
}

pub async fn edit(cx: &Cx, message: &Record, to: &str) -> Result<Outcome> {
    not_gone(message)?;
    if bring::is_brought(message) {
        let why = "is from another service and stays as it was";
        return Err(Error::bad_input("message", why));
    }
    may(cx, message, false)?;
    if message.fields.contains_key("call") {
        return Err(Error::unsupported("other words for a call"));
    }
    let to = send::with_names(cx, text::clean("text", to)?).await?;
    if to == message.text("text") {
        return Ok(Outcome::default());
    }
    if to.is_empty() && !message.fields.contains_key("filed") {
        let why = "is empty. Delete the message instead";
        return Err(Error::bad_input("text", why));
    }
    let mut after = message.clone().with("text", to).with("edited", cx.now);
    if cx.caller.ai {
        // These are its words now, whoever wrote the ones before.
        after = after.with("ai", true);
        after.fields.remove("through");
        after.fields.remove("by_itself");
        if cx.caller.by_itself {
            after = after.with("by_itself", true);
        }
        if let Some(through) = &cx.caller.through {
            after = after.with("through", through.as_str());
        }
    }
    let (after, out) = reworded(message, after);
    let out = out.say("edited", &nothing());
    Ok(out.patch(difference(message, &after)))
}

/// Brings everything that follows from its text in line after an edit, and tells
/// whoever is mentioned now and was not before.
fn reworded(before: &Record, mut after: Record) -> (Record, Outcome) {
    let old = before.texts("mentions");
    // Whoever was mentioned next to the text still is.
    let in_text = text::read(before.text("text")).mentions;
    let beside = old.iter().filter(|m| !in_text.iter().any(|t| t == *m));
    let beside: Vec<_> = beside.map(|m| (*m).to_owned()).collect();
    let found = text::read(after.text("text"));
    describe(&mut after, &found, &beside);
    let mut out = Outcome::default();
    for user in after.texts("mentions") {
        if !old.contains(&user) {
            let to = To::User(user.to_owned());
            out = out.tell(to, "mentioned", &heard(&after));
        }
    }
    (after, out)
}

/// What else has to happen when a device changed a message by itself.
pub async fn follow(cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
    let mut sender = Sender::new(cx);
    let messages = edits
        .iter()
        .filter_map(|e| Some((&e.before, e.after.as_ref()?)));
    for (before, after) in messages.filter(|(_, after)| after.kind == "message") {
        let gone = after.fields.contains_key("gone");
        match before {
            // A device could say anything about where it is from.
            None if bring::is_brought(after) => {
                let why = "only comes with the action bring_in";
                return Err(Error::bad_input("brought", why));
            }
            None => sender.follow(after).await?,
            Some(old) if gone && !old.fields.contains_key("gone") => {
                let less = one_less(cx, after).await?;
                sender.out.changes.extend(less);
            }
            Some(old) if !gone && old.text("text") != after.text("text") => {
                let (right, out) = reworded(old, after.clone());
                sender.out.notices.extend(out.notices);
                let patch = difference(after, &right);
                sender.out.changes.push(Change::Patch(patch));
            }
            Some(_) => {}
        }
    }
    Ok(sender.out)
}

/// One reply less in the thread that a deleted message was in.
async fn one_less(cx: &Cx, message: &Record) -> Result<Option<Change>> {
    let root = cx.find("message", message.text("thread")).await?;
    Ok(root.map(|root| {
        let replies = root.number("replies").unwrap_or(1) - 1;
        Change::Patch(Record::new("message", &root.id).with("replies", replies.max(0)))
    }))
}

pub async fn delete(cx: &Cx, message: &Record) -> Result<Outcome> {
    if message.fields.contains_key("gone") {
        return Ok(Outcome::default());
    }
    may(cx, message, true)?;
    let mut after = message.clone().with("text", "").with("gone", cx.now);
    after = after.with("gone_by", me(cx)?);
    after
        .fields
        .retain(|field, _| !CONTENT.contains(&field.as_str()));
    let mut out = Outcome::default().say("deleted", &nothing());
    out.changes.extend(one_less(cx, message).await?);
    Ok(out.patch(difference(message, &after)))
}

pub fn pin(cx: &Cx, message: &Record, input: &Fields) -> Result<Outcome> {
    not_gone(message)?;
    let on = yes(input, "on");
    if on == message.fields.contains_key("pinned") {
        return Ok(Outcome::default());
    }
    let patch = Record::new("message", &message.id);
    Ok(if on {
        let patch = patch.with("pinned", cx.now).with("pinned_by", me(cx)?);
        Outcome::default().say("pinned", &nothing()).patch(patch)
    } else {
        let patch = patch
            .with("pinned", Value::Null)
            .with("pinned_by", Value::Null);
        Outcome::default().say("unpinned", &nothing()).patch(patch)
    })
}

/// The one ID a reaction can have, so nobody has the same one twice.
pub fn reaction_id(message: &str, user: &str, emoji: &str) -> String {
    let code: Vec<String> = emoji
        .chars()
        .map(|c| format!("{:x}", u32::from(c)))
        .collect();
    format!("{message}.{user}.{}", code.join("-"))
}

pub fn good_emoji(emoji: &str) -> Result<()> {
    let odd = |c: char| c.is_whitespace() || c.is_control();
    if emoji.is_ascii() || emoji.chars().count() > 12 || emoji.contains(odd) {
        return Err(Error::bad_input("emoji", "must be one emoji"));
    }
    Ok(())
}

pub async fn react(cx: &Cx, message: &Record, input: &Fields) -> Result<Outcome> {
    not_gone(message)?;
    let (user, on) = (me(cx)?, yes(input, "on"));
    let emoji = input
        .get("emoji")
        .and_then(Value::as_str)
        .unwrap_or_default();
    good_emoji(emoji)?;
    let id = reaction_id(&message.id, user, emoji);
    let there = cx.find("reaction", &id).await?;
    Ok(match (there, on) {
        (None, true) => {
            let mut reaction = Record::new("reaction", id)
                .with("message", message.id.as_str())
                .with("n", message.number("n"))
                .with("user", user)
                .with("emoji", emoji)
                .with("at", cx.now);
            if cx.caller.ai {
                reaction = reaction.with("ai", true);
            }
            Outcome::default().say("reacted", &reaction).put(reaction)
        }
        (Some(there), false) => Outcome::default().say("unreacted", &there).remove(&there),
        _ => Outcome::default(),
    })
}

/// The one ID somebody's vote can have.
pub fn vote_id(poll: &str, user: &str) -> String {
    format!("{poll}.{user}")
}

pub fn is_over(poll: &Record, now: Time) -> bool {
    poll.fields.contains_key("closed") || poll.number("until").is_some_and(|t| t <= now)
}

/// Whether a vote fits its poll.
pub fn good_vote(poll: &Record, picks: &[i64], now: Time) -> Result<()> {
    let options = poll.texts("options").len() as i64;
    if options == 0 {
        return Err(Error::bad_input("message", "is not a poll"));
    }
    if is_over(poll, now) {
        return Err(Error::bad_input("message", "is a poll that is over"));
    }
    if picks.len() > 1 && !poll.yes("many") {
        return Err(Error::bad_input("picks", "can only be one"));
    }
    let twice = picks
        .iter()
        .enumerate()
        .any(|(i, p)| picks[..i].contains(p));
    if twice || picks.iter().any(|p| !(0..options).contains(p)) {
        return Err(Error::bad_input("picks", "are not options of this poll"));
    }
    Ok(())
}

/// Numbers in a list. Anything else becomes -1, which is never an option.
pub fn picks(fields: &Fields) -> Vec<i64> {
    let all = fields.get("picks").and_then(Value::as_array);
    let all = all.into_iter().flatten();
    all.map(|p| p.as_i64().unwrap_or(-1)).collect()
}

pub async fn vote(cx: &Cx, poll: &Record, input: &Fields) -> Result<Outcome> {
    not_gone(poll)?;
    let (user, picks) = (me(cx)?, picks(input));
    good_vote(poll, &picks, cx.now)?;
    let id = vote_id(&poll.id, user);
    let out = Outcome::default();
    if picks.is_empty() {
        return Ok(match cx.find("vote", &id).await? {
            Some(vote) => out.say("voted", &nothing()).remove(&vote),
            None => out,
        });
    }
    let mut vote = Record::new("vote", id)
        .with("message", poll.id.as_str())
        .with("n", poll.number("n"))
        .with("user", user)
        .with("picks", picks);
    if cx.caller.ai {
        vote = vote.with("ai", true);
    }
    Ok(out.say("voted", &nothing()).put(vote))
}

pub fn close(cx: &Cx, poll: &Record) -> Result<Outcome> {
    not_gone(poll)?;
    if !poll.fields.contains_key("options") {
        return Err(Error::bad_input("message", "is not a poll"));
    }
    if poll.fields.contains_key("closed") {
        return Ok(Outcome::default());
    }
    may(cx, poll, true)?;
    let closed = Record::new("message", &poll.id)
        .with("closed", cx.now)
        .with("until", Value::Null);
    Ok(Outcome::default().say("closed", &nothing()).patch(closed))
}

/// The record that says what this channel is about.
pub async fn about(cx: &Cx) -> Result<Record> {
    let found = cx.find("about", "about").await?;
    Ok(found.unwrap_or_else(|| Record::new("about", "about")))
}

/// Takes what somebody typed for a channel. Empty means none.
fn fill(about: &mut Record, input: &Fields) -> Result<()> {
    for (field, most) in [("topic", 250), ("section", 80), ("description", 5_000)] {
        let Some(value) = input.get(field) else {
            continue;
        };
        let value = value.as_str().unwrap_or_default().trim();
        text::no_controls(field, value)?;
        if value.chars().count() > most {
            let why = format!("is longer than {most} characters");
            return Err(Error::bad_input(field, why));
        }
        if value.is_empty() {
            about.fields.remove(field);
        } else {
            about.fields.insert(field.into(), value.into());
        }
    }
    for field in ["position", "main", "lines"] {
        match input.get(field) {
            None => {}
            Some(Value::Null | Value::Bool(false)) => drop(about.fields.remove(field)),
            Some(value) => drop(about.fields.insert(field.into(), value.clone())),
        }
    }
    if input.contains_key("people") {
        let mut people = send::list(input, "people");
        people.sort();
        people.dedup();
        about.fields.remove("people");
        set_list(about, "people", people);
    }
    Ok(())
}

/// Changes what a channel is about, or how it is set up.
pub async fn set_up(cx: &Cx, input: &Fields, said: &str) -> Result<Outcome> {
    let before = about(cx).await?;
    let mut after = before.clone();
    fill(&mut after, input)?;
    if after == before {
        return Ok(Outcome::default());
    }
    Ok(Outcome::default().say(said, &nothing()).put(after))
}

/// Makes a channel. A conversation belongs to whoever starts it, too.
pub fn create(cx: &Cx, input: Fields, direct: bool) -> Result<Outcome> {
    let mut input = input;
    if !direct {
        input.remove("people");
    } else {
        let mut people = send::list(&input, "people");
        people.push(me(cx)?.to_owned());
        input.insert("people".into(), people.into());
    }
    let mut about = Record::new("about", "about");
    fill(&mut about, &input)?;
    Ok(Outcome::default().say("started", &nothing()).put(about))
}
