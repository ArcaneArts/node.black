//! Messages from another service, such as Slack.
//!
//! Whoever wrote them there has no avatar here, and a file from outside can say
//! anything. So a message that was brought in is `from` whoever brought it, and
//! only its `brought` field says whose words it has:
//!
//! ```json
//! { "name": "Kim Park", "service": "Slack",
//!   "reactions": [{ "emoji": "👍", "count": 3, "names": ["Lena Ortiz"] }] }
//! ```
//!
//! Nobody is told, nobody has anything new to read, and nobody can change the
//! words later. `check` sees to the last one.

use crate::act::me;
use crate::send::{describe, last, spot};
use crate::text;
use nbk_driver::*;
use std::collections::BTreeMap;

/// The most messages in one go.
pub const MOST: usize = 500;
/// The longest name.
const NAME: usize = 100;
/// The most reactions on one message, and names on one reaction.
const REACTIONS: usize = 50;

fn wrong<T>(field: &str, why: impl Into<String>) -> Result<T> {
    Err(Error::bad_input(field, why))
}

/// Whether somebody wrote this somewhere else.
pub fn is_brought(message: &Record) -> bool {
    message.fields.contains_key("brought")
}

/// Whose words it has, as search and files say it. Never only a name, because
/// that could be the ID of somebody here.
pub fn written_by(message: &Record) -> Option<String> {
    let brought = message.fields.get("brought")?;
    let part = |name: &str| brought[name].as_str().unwrap_or_default();
    Some(format!("{} ({})", part("name"), part("service")))
}

fn good_name(field: &str, name: &str) -> Result<()> {
    text::no_controls(field, name)?;
    if name.trim().is_empty() || name.contains(['\n', '\t']) {
        return wrong(field, "needs a name on one line");
    }
    match name.chars().count() > NAME {
        true => wrong(field, format!("is longer than {NAME} characters")),
        false => Ok(()),
    }
}

/// Checks the field that says where a message is from.
pub fn good(brought: &Value) -> Result<()> {
    let field = "brought";
    for part in ["name", "service"] {
        good_name(field, brought[part].as_str().unwrap_or_default())?;
    }
    let all = brought.as_object().into_iter().flatten();
    for (key, value) in all {
        match (key.as_str(), value) {
            ("name" | "service", _) => {}
            ("reactions", Value::Array(all)) if all.len() <= REACTIONS => {
                all.iter().try_for_each(|one| good_reaction(field, one))?;
            }
            _ => return wrong(field, format!("has something odd in {key}")),
        }
    }
    Ok(())
}

fn good_reaction(field: &str, one: &Value) -> Result<()> {
    let emoji = one["emoji"].as_str().unwrap_or_default();
    good_name(field, emoji)?;
    let names = one["names"].as_array().map(Vec::as_slice);
    let names = names.unwrap_or_default();
    for name in names {
        good_name(field, name.as_str().unwrap_or_default())?;
    }
    let count = one["count"].as_u64().unwrap_or_default();
    if count == 0 || names.len() > REACTIONS || (names.len() as u64) > count {
        return wrong(field, "has a reaction with a wrong count");
    }
    Ok(())
}

fn word<'a>(one: &'a Value, name: &str) -> Option<&'a str> {
    one[name].as_str().filter(|text| !text.is_empty())
}

/// Adds messages that were written somewhere else. The same ones again change
/// nothing.
pub async fn bring_in(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let from = me(cx)?;
    let service = input.get("service").and_then(Value::as_str);
    let service = service.unwrap_or_default();
    good_name("service", service)?;
    let given = input.get("messages").and_then(Value::as_array);
    let given = given.map(Vec::as_slice).unwrap_or_default();
    if given.is_empty() || given.len() > MOST {
        return wrong("messages", format!("must be 1 to {MOST}"));
    }

    // What they are about and what is there already, in one question.
    let ids = given.iter().flat_map(|one| [&one["id"], &one["thread"]]);
    let ids: Vec<_> = ids.filter_map(Value::as_str).collect();
    let found = cx.find_all("message", &ids).await?;
    let mut known: BTreeMap<String, Record> =
        found.into_iter().map(|one| (one.id.clone(), one)).collect();
    let mut n = last(cx).await?;
    // The order is the order of arriving, and old words below new ones would only
    // confuse. Once some are here, the rest follows, also if people started to
    // talk meanwhile.
    let brought = Query::of("message", 1).only("brought", Is::There, ());
    let talk = match cx.records(&brought).await?.is_empty() {
        true => cx.records(&Query::of("message", 1).down("n")).await?,
        false => vec![],
    };
    let talk = talk.first().and_then(|newest| newest.number("at"));

    let mut out = Outcome::default();
    let mut added: Vec<String> = Vec::new();
    let mut hung: BTreeMap<String, Record> = BTreeMap::new();
    for (at, one) in given.iter().enumerate() {
        let here = |why: Error| match why {
            Error::BadInput { field, why } => {
                Error::bad_input("messages", format!("message {}: {field} {why}", at + 1))
            }
            other => other,
        };
        let id = one["id"].as_str().unwrap_or_default();
        crate::send::good_id(id).map_err(here)?;
        if let Some(there) = known.get(id) {
            if is_brought(there) && there.text("from") == from {
                continue;
            }
            return wrong("id", "is the ID of another message").map_err(here);
        }
        let thread = match word(one, "thread") {
            None => None,
            Some(thread) => {
                let root = known.get(thread);
                let root = root.ok_or_else(|| Error::bad_input("thread", "is not there"));
                let root = root.map_err(here)?;
                if root.fields.contains_key("thread") {
                    return wrong("thread", "is in a thread itself").map_err(here);
                }
                Some(thread)
            }
        };
        let message = message(cx, from, service, one, thread, n + 1).map_err(here)?;
        if talk > message.number("at") {
            let why =
                "are older than what people said here. Bring them in to a channel of their own";
            return wrong("messages", why);
        }
        n += 1;
        if let Some(root) = thread {
            let replies = known.get(root).and_then(|root| root.number("replies"));
            let patch = Record::new("message", root)
                .with("replies", replies.unwrap_or(0) + 1)
                .with("last_n", n)
                .with("last_at", message.number("at"));
            if let Some(root) = known.get_mut(root) {
                root.fields.extend(patch.fields.clone());
            }
            hung.insert(root.to_owned(), patch);
        }
        known.insert(id.to_owned(), message.clone());
        added.push(id.to_owned());
        out = out.put(message);
    }
    for patch in hung.into_values() {
        out = out.patch(patch);
    }
    let reply = json!({ "added": added.len(), "there": given.len() - added.len(), "n": n });
    if added.is_empty() {
        return Ok(out.reply(reply));
    }
    let values = Fields::from_iter([
        ("count".to_owned(), added.len().into()),
        ("service".to_owned(), service.into()),
    ]);
    out.activity.push(Activity::new("brought_in", values));
    Ok(out.reply(reply))
}

fn message(
    cx: &Cx,
    from: &str,
    service: &str,
    one: &Value,
    thread: Option<&str>,
    n: i64,
) -> Result<Record> {
    let said = text::clean("text", one["text"].as_str().unwrap_or_default())?;
    if said.is_empty() {
        return wrong("text", "is empty");
    }
    let found = text::read(&said);
    if !found.mentions.is_empty() {
        let why = "mentions somebody here. Words from another service cannot call anybody";
        return wrong("text", why);
    }
    let at = one["at"].as_i64().filter(|at| *at <= cx.now);
    let at = at.ok_or_else(|| Error::bad_input("at", "must be a time that has passed"))?;
    let mut brought = json!({ "name": one["name"], "service": service });
    if one["reactions"]
        .as_array()
        .is_some_and(|all| !all.is_empty())
    {
        brought["reactions"] = one["reactions"].clone();
    }
    good(&brought)?;
    let mut out = Record::new("message", one["id"].as_str().unwrap_or_default())
        .with("from", from)
        .with("at", at)
        .with("n", n)
        .with("text", said)
        .with("brought", brought);
    if cx.caller.ai {
        out = out.with("ai", true);
        if cx.caller.by_itself {
            out = out.with("by_itself", true);
        }
        if let Some(through) = &cx.caller.through {
            out = out.with("through", through.as_str());
        }
    }
    if let Some(edited) = one["edited"].as_i64().filter(|edited| *edited <= cx.now) {
        out = out.with("edited", edited);
    }
    if thread.is_none() || one["also"] == true {
        out = out.with("line", n);
    }
    if let Some(thread) = thread {
        out = out.with("thread", thread).with("spot", spot(thread, n));
    }
    describe(&mut out, &found, &[]);
    // `@everyone` in there meant other people.
    out.fields.remove("calls");
    Ok(out)
}
