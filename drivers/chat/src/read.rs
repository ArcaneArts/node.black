//! How far each person has read, and what is new to them.
//!
//! One personal record says how far somebody has read the channel, and one does
//! the same for each thread they opened. A mark only moves forward, so a phone
//! that was offline cannot take back what was read on a laptop. Only "mark as
//! unread" moves it back.
//!
//! There is one more mark for all threads together. Whenever nothing is unread
//! in any thread, it moves to the end. So finding new replies only ever looks at
//! threads that somebody wrote in since then.

use crate::act::me;
use crate::send::{in_thread, last};
use nbk_driver::*;

const CHANNEL: &str = "channel";
const THREADS: &str = "threads";

/// What is new to one person.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct New {
    /// Messages in the channel.
    pub unread: u64,
    /// How many of all new messages call them, in threads as well.
    pub mentions: u64,
    /// Threads with something new.
    pub threads: Vec<String>,
}

fn upto(mark: Option<&Record>) -> i64 {
    mark.and_then(|m| m.number("n")).unwrap_or(0)
}

/// Counts messages from others, and how many of those call somebody. What was
/// brought in from another service is old, and new to nobody. In one go,
/// because for somebody who was never here that is every message there is.
async fn count(cx: &Cx, query: Query, user: &str) -> Result<(u64, u64)> {
    let new = query
        .only("from", Is::Not, user)
        .only("brought", Is::Missing, ())
        .only("gone", Is::Missing, ())
        // Whoever was in it knows, and whoever missed it is told.
        .only("call", Is::Missing, ());
    let (mut all, mut calls) = (0, 0);
    for some in cx.tally(&new, Some("calls"), &[]).await? {
        all += some.count;
        let who = some.value.as_array().into_iter().flatten();
        if who
            .filter_map(Value::as_str)
            .any(|w| w == user || w == "everyone")
        {
            calls += some.count;
        }
    }
    Ok((all, calls))
}

/// Everything in the channel after a number.
fn in_channel(after: i64) -> Query {
    Query::of("message", 0).only("line", Is::AtLeast, after + 1)
}

/// Every reply in a thread after a number.
fn replies(thread: &str, after: i64) -> Query {
    in_thread(Query::of("message", 0), thread, after + 1)
}

/// Threads somebody is in, or follows, that have something new. With how many of
/// the new replies call them.
async fn threads(cx: &Cx, user: &str) -> Result<Vec<(String, u64)>> {
    let all = upto(cx.find("read", THREADS).await?.as_ref());
    let since = Query::of("message", 0)
        .only("last_n", Is::AtLeast, all + 1)
        .only("people", Is::Has, user)
        .down("last_n");
    let since = cx.all(since).await?;
    let mut roots: Vec<String> = since.into_iter().map(|root| root.id).collect();
    // Followed without being in it, or marked as unread.
    for why in ["follows", "back"] {
        for mark in cx
            .all(Query::of("read", 0).only(why, Is::Equal, true))
            .await?
        {
            if !roots.contains(&mark.id) {
                roots.push(mark.id);
            }
        }
    }
    let mut out = Vec::new();
    for root in roots {
        let mark = cx.find("read", &root).await?;
        let left = |m: &Record| m.fields.get("follows") == Some(&Value::Bool(false));
        // Marked as unread wins, also in a thread they left.
        let back = mark.as_ref().is_some_and(|m| m.yes("back"));
        if !back && mark.as_ref().is_some_and(left) {
            continue;
        }
        let own = upto(mark.as_ref());
        let after = if back { own } else { own.max(all) };
        let (new, calls) = count(cx, replies(&root, after), user).await?;
        if new > 0 {
            out.push((root, calls));
        }
    }
    Ok(out)
}

pub async fn new(cx: &Cx) -> Result<New> {
    let Some(user) = cx.caller.user.as_deref() else {
        return Ok(New::default());
    };
    let mark = upto(cx.find("read", CHANNEL).await?.as_ref());
    let (unread, mut mentions) = count(cx, in_channel(mark), user).await?;
    let threads = threads(cx, user).await?;
    mentions += threads.iter().map(|(_, calls)| calls).sum::<u64>();
    Ok(New {
        unread,
        mentions,
        threads: threads.into_iter().map(|(root, _)| root).collect(),
    })
}

/// Whether somebody asked to hear nothing of this, for good or for now.
pub fn is_quiet(hear: &Record, now: i64) -> bool {
    let for_now = hear.number("quiet_until").is_some_and(|until| until > now);
    for_now || hear.text("notices") == "nothing"
}

/// The message a thread hangs from, given any message in it.
async fn root(cx: &Cx, id: &str) -> Result<String> {
    let found = cx.record("message", id).await?;
    Ok(match found.text("thread") {
        "" => found.id,
        root => root.to_owned(),
    })
}

fn mark(cx: &Cx, id: &str, old: Option<Record>, n: i64) -> Record {
    let mut mark = old.unwrap_or_else(|| Record::new("read", id));
    mark.fields.remove("back");
    mark.with("n", n).with("at", cx.now)
}

/// Marks as read, up to a message or to the end.
pub async fn read(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let user = me(cx)?;
    let last = last(cx).await?;
    let to = input.get("to").and_then(Value::as_i64).unwrap_or(last);
    let to = to.clamp(0, last);
    let mut out = Outcome::default().reply(json!({ "n": to }));
    if input.get("threads").and_then(Value::as_bool) == Some(true) {
        for back in cx
            .all(Query::of("read", 0).only("back", Is::Equal, true))
            .await?
        {
            let id = back.id.clone();
            out = out.put(mark(cx, &id, Some(back), to));
        }
        let old = cx.find("read", THREADS).await?;
        if upto(old.as_ref()) < to {
            out = out.put(mark(cx, THREADS, old, to));
        }
        return Ok(out);
    }
    let id = match input.get("thread").and_then(Value::as_str) {
        Some(thread) if !thread.is_empty() => root(cx, thread).await?,
        _ => CHANNEL.to_owned(),
    };
    let old = cx.find("read", &id).await?;
    let known = old.as_ref().is_some_and(|m| m.fields.contains_key("n"));
    if known && upto(old.as_ref()) >= to {
        return Ok(out.reply(json!({ "n": upto(old.as_ref()) })));
    }
    out = out.put(mark(cx, &id, old, to));
    if id != CHANNEL {
        // If this was the last thread with something new, the mark for all of
        // them can move to the end.
        let mut others = threads(cx, user).await?.into_iter();
        let rest = count(cx, replies(&id, to), user).await?;
        if others.all(|(root, _)| root == id) && rest.0 == 0 {
            let old = cx.find("read", THREADS).await?;
            out = out.put(mark(cx, THREADS, old, last));
        }
    }
    Ok(out)
}

/// Marks a message and everything after it as unread.
pub async fn unread(cx: &Cx, message: &Record) -> Result<Outcome> {
    let n = message.number("n").unwrap_or(1) - 1;
    let id = match message.fields.contains_key("line") {
        true => CHANNEL,
        false => message.text("thread"),
    };
    let old = cx.find("read", id).await?;
    let mut mark = mark(cx, id, old, n);
    if id != CHANNEL {
        mark = mark.with("back", true);
    }
    Ok(Outcome::default().put(mark))
}

/// Follows a thread, or leaves it.
pub async fn follow(cx: &Cx, message: &Record, on: bool) -> Result<Outcome> {
    let id = root(cx, &message.id).await?;
    let old = cx.find("read", &id).await?;
    let mut mark = old.unwrap_or_else(|| Record::new("read", &id));
    let joins = on && !hears_thread(cx, &id).await?;
    if joins || !on {
        mark.fields.remove("back");
    }
    if joins {
        // What was said before is not new.
        mark = mark.with("n", last(cx).await?).with("at", cx.now);
    }
    Ok(Outcome::default().put(mark.with("follows", on)))
}

/// Whether somebody wants to hear of replies in a thread: they are in it and did
/// not leave, or they follow it.
pub async fn hears_thread(cx: &Cx, thread: &str) -> Result<bool> {
    let user = me(cx)?;
    let mark = cx.find("read", thread).await?;
    let chose = mark.and_then(|m| m.fields.get("follows").and_then(Value::as_bool));
    if let Some(chose) = chose {
        return Ok(chose);
    }
    let root = cx.find("message", thread).await?;
    Ok(root.is_some_and(|root| root.texts("people").contains(&user)))
}
