//! Slack: every channel becomes a channel, in one new folder.

use crate::jobs::count;
use crate::work::{Did, Export, Found, Work, name_or, part, pieces};
use nbk_core::{Crumb, Error, ImportLeft, ImportState, NodeId, op};
use nbk_driver::{Is, Query, Value, json};
use nbk_formats::export::slack::{Channel, Count, Day, Message, Openness, Place};
use std::collections::BTreeMap;

const NAME: &str = "Slack";
/// How many messages are read and saved in one step.
const STEP: usize = 500;
/// How much of a workspace is counted in one go, unpacked.
const COUNTED: u64 = 64 << 20;
/// The longest message there can be here, in characters.
const LONGEST: usize = 20_000;

/// What can turn out to be missing on the way, and what to say about it.
pub(crate) const EMPTY: (&str, &str) = (
    "empty messages",
    "There was nothing in them that we can show.",
);
pub(crate) const TWICE: (&str, &str) = (
    "messages that were there twice",
    "Two in one channel had the same time to the microsecond, which is how Slack tells them apart. The first one counts.",
);
pub(crate) const LOOSE: (&str, &str) = (
    "answers without their thread",
    "The message they answer is not in the file. They stand in the channel instead.",
);
pub(crate) const EARLY: (&str, &str) = (
    "messages from the future",
    "Their date has not come yet, so they have the time of the import.",
);

/// How much there is in all days of a channel.
async fn count_all(export: &Export, days: &[Day]) -> Did<Count> {
    let mut out = Count::default();
    let mut rest = days;
    while !rest.is_empty() {
        let mut bytes = 0;
        let fits = rest.iter().take_while(|day| {
            bytes += day.bytes;
            bytes <= COUNTED
        });
        let (some, more) = rest.split_at(fits.count().max(1));
        let some = some.iter().map(|day| day.entry).collect();
        let found = export.formats.slack_count(export.again()?, some).await?;
        out.messages += found.messages;
        out.files += found.files;
        out.notes += found.notes;
        out.changes += found.changes;
        out.broken += found.broken;
        rest = more;
    }
    Ok(out)
}

/// `Tidewater Slack export Nov 14 2025 - Dec 1 2025.zip` is `Tidewater Slack`.
fn name_of(file: &str) -> String {
    let name = file.split(" Slack export").next().unwrap_or_default();
    match name.is_empty() || name == file {
        true => NAME.to_owned(),
        false => name_or(&format!("{name} {NAME}"), NAME),
    }
}

pub(crate) async fn look(export: &Export, file: &str) -> Did<Found> {
    let space = export.formats.slack(export.again()?).await?;
    let mut all = Count::default();
    let (mut parts, mut open, mut closed) = (Vec::new(), 0, 0);
    for channel in &space.channels {
        let found = count_all(export, &channel.days).await?;
        let shut = channel.kind != Openness::Open;
        // An empty one that is still in use is worth having.
        if found.messages == 0 && (shut || channel.archived) {
            continue;
        }
        *if shut { &mut closed } else { &mut open } += 1;
        all.messages += found.messages;
        all.files += found.files;
        all.notes += found.notes;
        all.changes += found.changes;
        all.broken += found.broken;
        let mut one = part(&channel.id, &channel.name, "channel", found.messages);
        one.closed = shut;
        one.holds = vec![count("messages", found.messages)];
        parts.push(one);
    }
    let mut holds = vec![
        count("channels", open),
        count("closed conversations", closed),
        count("messages", all.messages),
        count("people", space.people),
        count("files", all.files),
    ];
    holds.retain(|one| one.count > 0);
    let mut left = vec![];
    let mut leave = |what: &str, count: u64, why: &str| {
        if count > 0 {
            left.push(ImportLeft {
                what: what.into(),
                count: Some(count),
                why: why.into(),
            });
        }
    };
    leave(
        "files",
        all.files,
        "Slack gives links and not the files. The links are in the messages, and Slack asks whoever opens one to sign in.",
    );
    leave(
        "accounts",
        space.people,
        "People stay names on what they wrote. Nobody gets an account, and nobody is taken for somebody here.",
    );
    leave(
        "lines such as “Kim joined”",
        all.notes,
        "Slack wrote them by itself.",
    );
    leave(
        "notes about changes and deletions",
        all.changes,
        "They have what a message said before.",
    );
    leave(
        "things that cannot be read",
        all.broken,
        "They are damaged in the file.",
    );
    if space.cut {
        left.push(ImportLeft {
            what: "the end of the file".into(),
            count: None,
            why: "It has more days in it than can be read in one go.".into(),
        });
    }
    Ok(Found {
        service: NAME,
        name: name_of(file),
        holds,
        parts,
        left,
    })
}

/// Makes the folder for what was closed to others, in the folder of whoever
/// imports, and makes sure that nobody else can open it.
pub(crate) async fn closed_folder(work: &Work<'_>, name: &str) -> Did<NodeId> {
    let hand = work.hand;
    let node = hand.node(&["closed"])?;
    let home = &hand.caller().user;
    let name = format!("{name}, only for you");
    let made = hand.make(node.clone(), home, &name, "folder", Value::Null);
    let made = made.await?;
    let limit = op::Limit {
        r#ref: node.clone().into(),
        on: true,
    };
    let limited = hand.step("closed-limit", limit).await;
    let shut =
        "what was closed there needs a folder that only you can open, and you cannot make one";
    limited.map_err(|e| match e {
        Error::NoAccess { .. } => Error::refused(shut),
        e => e,
    })?;
    // People can share their own folder. So look at who really gets in.
    let get = op::GetAccess {
        r#ref: node.clone().into(),
    };
    let access = hand.look(get).await?;
    if let Some(other) = access.users.iter().find(|has| has.user.id != *home) {
        let why = format!(
            "{} can open everything in your own folder, so what was closed there cannot go in it",
            other.user.name
        );
        return Err(Error::refused(why).into());
    }
    work.it.jobs.change(work.id, |job| {
        let made = Crumb {
            r#ref: made.r#ref.clone(),
            name: made.name.clone(),
        };
        if !job
            .import
            .made
            .iter()
            .any(|known| known.r#ref == made.r#ref)
        {
            job.import.made.push(made);
        }
    })?;
    Ok(node)
}

pub(crate) async fn bring(work: &Work<'_>) -> Did<()> {
    let job = work.job()?;
    let hand = work.hand;
    let space = work.export.formats.slack(work.export.again()?).await?;
    let known: BTreeMap<_, _> = space.channels.iter().map(|c| (c.id.as_str(), c)).collect();
    let wanted: Vec<_> = job
        .import
        .parts
        .iter()
        .filter(|part| part.on)
        .filter_map(|part| Some((part, *known.get(part.id.as_str())?)))
        .collect();
    let top = hand.node(&["top"])?;
    let closed = match wanted.iter().any(|(part, _)| part.closed) {
        true => Some(closed_folder(work, &job.import.name).await?),
        false => None,
    };
    // All of them first, so that a message can lead to any of them.
    let mut nodes = BTreeMap::new();
    for (part, channel) in &wanted {
        work.go_on()?;
        let folder = match (&closed, part.closed) {
            (Some(closed), true) => closed,
            _ => &top,
        };
        let node = hand.node(&["part", &part.id])?;
        let input = json!({
            "topic": short(&channel.topic, 250),
            "description": short(&channel.purpose, 5000),
            "section": if channel.archived { "Archived" } else { "" },
        });
        let name = name_or(&channel.name, "channel");
        hand.make(node.clone(), folder, &name, "channel", input)
            .await?;
        work.became(&part.id, &node)?;
        nodes.insert(part.id.as_str(), (node, part.closed));
    }
    let open: BTreeMap<&str, &NodeId> = nodes
        .iter()
        .filter(|(_, (_, closed))| !closed)
        .map(|(id, (node, _))| (*id, node))
        .collect();
    for (part, channel) in &wanted {
        let at = match job.at.get(&part.id) {
            // All of it is here.
            Some(Value::Null) => continue,
            Some(at) => serde_json::from_value(at.clone()).unwrap_or_default(),
            None => Place::default(),
        };
        let (node, _) = &nodes[part.id.as_str()];
        // Where it goes on may have been written down before the count was.
        talk(work, channel, node, &open, at, part.done).await?;
    }
    let shut = job.import.parts.iter().filter(|part| !part.on);
    let (shut, unwanted): (Vec<_>, Vec<_>) = shut.partition(|part| part.closed);
    work.it.jobs.change(work.id, |job| {
        for (what, why) in [EMPTY, TWICE, LOOSE, EARLY] {
            let count = job.lost.get(what).copied().unwrap_or_default();
            job.leave(what, count, why);
        }
        let why =
            "Only the people in them could read them there. You can bring them in for yourself.";
        job.leave("closed conversations", shut.len() as u64, why);
        job.leave("channels", unwanted.len() as u64, "That was your choice.");
    })?;
    debug_assert_eq!(work.job()?.import.state, ImportState::Running);
    Ok(())
}

fn short(text: &str, most: usize) -> String {
    match text.chars().count() > most {
        true => text.chars().take(most - 1).chain(['…']).collect(),
        false => text.to_owned(),
    }
}

/// Everything that was said in one channel, from a place on.
async fn talk(
    work: &Work<'_>,
    channel: &Channel,
    node: &NodeId,
    open: &BTreeMap<&str, &NodeId>,
    mut at: Place,
    mut done: u64,
) -> Did<()> {
    let days: Vec<usize> = channel.days.iter().map(|day| day.entry).collect();
    // Whoever wrote the file cannot know this word.
    let mark = format!("{}:", work.hand.id(&["mark"]));
    loop {
        work.go_on()?;
        let page = work.export.formats.slack_messages(
            work.export.again()?,
            days.clone(),
            at,
            STEP,
            mark.clone(),
        );
        let page = page.await?;
        let read = page.messages.len() as u64;
        let (messages, mut lost) = prepare(work, &channel.id, node, page.messages, |text| {
            lead(&text, &mark, open)
        })
        .await?;
        for (n, some) in messages.chunks(STEP).enumerate() {
            let step = format!("talk-{node}-{}-{}-{n}", at.day, at.entry);
            let input = json!({ "service": NAME, "messages": some });
            let reply = work.hand.act(&step, node, "bring_in", input).await?;
            lost.push((TWICE.0, reply["there"].as_u64().unwrap_or_default()));
        }
        done += read;
        let next = page.next;
        work.done(&channel.id, done, json!(next), &lost)?;
        match next {
            Some(next) => at = next,
            None => return Ok(()),
        }
    }
}

/// Messages the way the driver takes them, and what does not fit.
pub(crate) async fn prepare(
    work: &Work<'_>,
    channel: &str,
    node: &NodeId,
    messages: Vec<Message>,
    lead: impl Fn(String) -> String,
) -> Did<(Vec<Value>, Vec<(&'static str, u64)>)> {
    let id = |ts: &str| work.hand.id(&["message", channel, ts]);
    // Threads that begin on another page.
    let wanted: Vec<String> = messages
        .iter()
        .filter_map(|m| m.thread.as_deref().map(id))
        .collect();
    // For each message a thread can hang from, the one it really hangs from.
    let mut roots: BTreeMap<String, String> = BTreeMap::new();
    if !wanted.is_empty() {
        let query = Query::of("message", wanted.len()).only(nbk_driver::ID, Is::OneOf, wanted);
        let ask = op::Records {
            r#ref: node.clone().into(),
            query,
        };
        for root in work.hand.look(ask).await?.items {
            let under = Some(root.text("thread")).filter(|under| !under.is_empty());
            let under = under.unwrap_or(&root.id).to_owned();
            roots.insert(root.id, under);
        }
    }
    let (mut empty, mut loose, mut early) = (0, 0, 0);
    let mut out = Vec::new();
    let now = work.now();
    for message in messages {
        if message.text.trim().is_empty() {
            empty += 1;
            continue;
        }
        let own = id(&message.ts);
        let thread = message.thread.as_deref().map(id);
        let thread = thread.and_then(|thread| {
            let root = roots.get(&thread).cloned();
            loose += u64::from(root.is_none());
            root
        });
        roots
            .entry(own.clone())
            .or_insert_with(|| thread.clone().unwrap_or_else(|| own.clone()));
        early += u64::from(message.at > now);
        let text = lead(message.text);
        for (n, text) in pieces(&text, LONGEST).into_iter().enumerate() {
            // The rest of a long one comes right after it.
            let id = match n {
                0 => own.clone(),
                n => work.hand.id(&["more", &own, &n.to_string()]),
            };
            let mut one = json!({
                "id": id,
                "name": message.name,
                "at": message.at.min(now),
                "text": text,
                "thread": thread,
                "also": message.also,
                "edited": message.edited,
            });
            if n == 0 {
                one["reactions"] = json!(message.reactions);
            }
            out.push(one);
        }
    }
    Ok((
        out,
        vec![(EMPTY.0, empty), (LOOSE.0, loose), (EARLY.0, early)],
    ))
}

/// Turns the marked links to channels into links to what they became. One that
/// did not come along is only a name.
fn lead(text: &str, mark: &str, open: &BTreeMap<&str, &NodeId>) -> String {
    let start = format!("]({mark}");
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(&start) {
        let Some((id, after)) = after.split_once(')') else {
            break;
        };
        out += before;
        match open.get(id) {
            Some(node) => out += &format!("](node:{node})"),
            None => {
                if let Some(at) = out.rfind("[#") {
                    out.remove(at);
                }
            }
        }
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lead_to_what_came_along() {
        let node: NodeId = "abc".parse().unwrap();
        let open = BTreeMap::from([("C1", &node)]);
        let text = "[#general](m:C1), [#money](m:C2) and [x](https://example.org)";
        let expected = "[#general](node:abc), #money and [x](https://example.org)";
        assert_eq!(lead(text, "m:", &open), expected);
        assert_eq!(lead("](m:C1", "m:", &open), "](m:C1");
    }

    #[test]
    fn what_it_is_called() {
        let name = "Tidewater Slack export Nov 14 2025 - Dec 1 2025.zip";
        assert_eq!(name_of(name), "Tidewater Slack");
        assert_eq!(name_of("export.zip"), "Slack");
        assert_eq!(name_of(" Slack export.zip"), "Slack");
    }
}
