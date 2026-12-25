//! What starts a run: something happens, or a time comes.

use crate::plan::{Happens, Plan, When, holds, node_of};
use crate::source;
use crate::stored;
use crate::work::{new_run, scope};
use nbk_driver::*;
use std::collections::BTreeMap;

/// How many automations can be behind each other. Two that start each other come
/// to an end after this many rounds, and say so.
const ROUNDS: u32 = 4;
/// How many runs begin in an hour at most. More than that is an import, or
/// something that feeds itself in a way nobody can see from here.
const HOURLY: u64 = 500;
const HOUR: Time = 60 * 60 * 1000;
/// How many runs are kept, and how many go at once.
const KEPT: u64 = 1000;
const GO: usize = 200;

/// Whether something that happened is what this waits for. Its conditions come
/// after this, because they look at values.
fn is_it(it: &Happening, on: &Happens) -> bool {
    let (what, record) = match &it.what {
        Done::Made => ("made", None),
        Done::Wrote => ("wrote", None),
        Done::Moved => ("moved", None),
        Done::Shared => ("shared", None),
        Done::Trashed => ("trashed", None),
        Done::Restored => ("restored", None),
        Done::Added { record } => ("added", Some(record)),
        Done::Changed { record, .. } => ("changed", Some(record)),
        Done::Removed { record } => ("removed", Some(record)),
    };
    let fits = |wanted: &str, is: &str| wanted.is_empty() || wanted == is;
    let record_fits = record.is_none_or(|record| fits(&on.record, &record.kind));
    let field_fits = match &it.what {
        Done::Changed { record, before } if !on.field.is_empty() => {
            let now = record.fields.get(&on.field).unwrap_or(&Value::Null);
            before.contains_key(&on.field) && (on.to.is_null() || *now == on.to)
        }
        _ => true,
    };
    // It hears of every place it uses, and waits at one of them.
    let here = it.places.iter().any(|place| place == node_of(&on.at));
    here && what == on.what && fits(&on.kind, &it.kind) && record_fits && field_fits
}

fn said(out: &mut Outcome, behind: &Behind, id: &str) {
    for to in [To::User(behind.by.clone()), To::Admins] {
        out.notices.push(Notice {
            to,
            id: id.into(),
            values: Fields::new(),
            about: Some(format!("#start/{id}")),
            file: None,
        });
    }
}

/// How many runs began in the last hour.
async fn lately(cx: &Cx) -> Result<u64> {
    let some = Query::of("run", 0).only("at", Is::AtLeast, cx.now - HOUR);
    cx.count(&some).await
}

/// The field that says when a message was sent, by the type of record.
type Sent = Option<(String, String)>;

/// Whether this was said before somebody turned the automation on, and only got
/// here now. An inbox that is connected brings years of letters along, and none
/// of them has just arrived.
async fn is_old(
    cx: &Cx,
    it: &Happening,
    since: Time,
    known: &mut BTreeMap<String, Sent>,
) -> Result<bool> {
    let Done::Added { record } = &it.what else {
        return Ok(false);
    };
    if !known.contains_key(&it.kind) {
        let kind = source::kind_at(cx, &it.node, None).await?;
        let shapes = kind.into_iter().flat_map(|kind| kind.provides);
        let mut messages = shapes.filter(|shape| shape.shape == "messages");
        let sent = messages.find_map(|mut shape| Some((shape.record, shape.fields.remove("at")?)));
        known.insert(it.kind.clone(), sent);
    }
    Ok(match known.get(&it.kind) {
        Some(Some((of, at))) if *of == record.kind => {
            record.number(at).is_some_and(|at| at < since)
        }
        _ => false,
    })
}

/// The runner that hears of other places. What it makes of it is saved together
/// with how far it has come, so nothing is missed and nothing counts twice.
pub(crate) async fn hear(cx: &Cx, memo: Value) -> Result<Outcome> {
    let news = cx.happened(memo["last"].as_i64(), 100).await?;
    let mut out = Outcome {
        memo: json!({ "last": news.last, "full": memo["full"] }),
        ..Outcome::default()
    };
    if news.more {
        out = out.wake("hear", cx.now);
    }
    let (records, of) = stored(cx).await?;
    let (Some(behind), Ok(Some(plan))) = (cx.behind().await?, Plan::read(records)) else {
        return Ok(out);
    };
    let When::Happens(on) = &plan.start.when else {
        return Ok(out);
    };
    if behind.stopped.is_some() {
        return Ok(out);
    }
    let mut room = HOURLY.saturating_sub(lately(cx).await?);
    let mut left_out = news.left_out;
    let mut began = 0;
    let mut sent = BTreeMap::new();
    for (n, it) in news.items.iter().enumerate() {
        if !is_it(it, on) || is_old(cx, it, behind.at, &mut sent).await? {
            continue;
        }
        let start = source::of_happening(cx, it).await?;
        let because = start["ref"].clone();
        let scope = scope(cx, &plan, start, it.at, None).await?;
        // One that cannot be told is let through, and the run says what is wrong.
        if !holds(&plan.start.only, &scope).unwrap_or(true) {
            continue;
        }
        if room == 0 {
            left_out += 1;
            continue;
        }
        room -= 1;
        began += 1;
        // The place in the list makes it the same one if this is done again.
        let run = new_run(&format!("r{:012}n{n}", it.number), cx.now, &of)
            .with("number", it.number)
            .with("because", because)
            .with("rounds", it.rounds)
            .with("through", json!(it.through));
        if it.rounds >= ROUNDS {
            said(&mut out, &behind, "circles");
            let ended = run.with("state", "stopped").with("error", "circles");
            let ended = ended.with("ended", cx.now).with("until", Value::Null);
            out = out.say("ran", &ended).put(ended);
            continue;
        }
        out = out.say("ran", &run).put(run);
    }
    if left_out > 0 {
        // Once in an hour is enough to know.
        if memo["full"]
            .as_i64()
            .is_none_or(|full| full < cx.now - HOUR)
        {
            said(&mut out, &behind, "too_many");
            out.memo["full"] = cx.now.into();
        }
        let id = format!("full{}", cx.now / HOUR);
        let run = new_run(&id, cx.now, &of)
            .with("state", "stopped")
            .with("error", "too_many");
        let run = run.with("ended", cx.now).with("until", Value::Null);
        out = out.say("ran", &run).put(run);
    }
    if began > 0 {
        out = tidy(cx, out.wake("work", cx.now)).await?;
    }
    Ok(out)
}

/// Forgets the oldest runs once there are many. What they did is in the history
/// of the places they did it in.
async fn tidy(cx: &Cx, mut out: Outcome) -> Result<Outcome> {
    let all = Query::of("run", GO);
    if cx.count(&all).await? > KEPT + GO as u64 {
        for old in cx
            .records(&all.only("state", Is::Not, "waiting").up("at"))
            .await?
        {
            out = out.remove(&old);
        }
        out = out.say("tidied", &Record::new("run", "old"));
    }
    Ok(out)
}

/// The runner that goes by the clock. After a while without the server, what was
/// missed is done once and not for each time.
pub(crate) async fn clock(cx: &Cx, memo: Value) -> Result<Outcome> {
    let (records, of) = stored(cx).await?;
    let (Some(behind), Ok(Some(plan))) = (cx.behind().await?, Plan::read(records)) else {
        return Ok(Outcome::default());
    };
    let When::Time(schedule) = &plan.start.when else {
        return Ok(Outcome::default());
    };
    if behind.stopped.is_some() {
        return Ok(Outcome::default());
    }
    let clock = crate::times::Clock::new(&plan.start.zone)?;
    // Not for a time from before somebody turned it on.
    let since = memo["done"].as_i64().unwrap_or(0).max(behind.at);
    let mut out = Outcome {
        memo: memo.clone(),
        ..Outcome::default()
    };
    let mut next = schedule.after(since, &clock);
    if let Some(at) = next.filter(|at| *at <= cx.now) {
        let run = new_run(&format!("t{at}"), cx.now, &of);
        let scope = scope(cx, &plan, json!({ "happened": at }), cx.now, None).await?;
        if holds(&plan.start.only, &scope).unwrap_or(true) {
            out = out.say("ran", &run).put(run).wake("work", cx.now);
        }
        out.memo = json!({ "done": cx.now });
        next = schedule.after(cx.now, &clock);
    }
    Ok(match next {
        Some(next) => out.wake("clock", next),
        None => out,
    })
}

/// Looks now and then whether it still works, and says once if it does not.
pub(crate) async fn look(cx: &Cx, memo: Value) -> Result<Outcome> {
    let mut out = Outcome::default();
    let Some(behind) = cx.behind().await? else {
        return Ok(out);
    };
    let wrong = match behind.stopped {
        Some(Stopped::Changed) => "changed",
        Some(Stopped::Gone) => "gone",
        None if !behind.closed.is_empty() => "closed",
        None => "",
    };
    let known = json!({ "wrong": wrong, "since": behind.at });
    if !wrong.is_empty() && memo != known {
        said(&mut out, &behind, wrong);
    }
    out.memo = known;
    Ok(out)
}
