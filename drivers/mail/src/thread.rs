//! Conversations: which messages belong together, and what a list shows of
//! them.

use crate::message::id;
use crate::work::{Set, Work};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet};

/// A conversation with more messages than this goes on in a new one, as in
/// Gmail. Otherwise a robot that always answers its own mail makes one with ten
/// thousand.
const LONGEST: i64 = 200;

/// The subject without everything that answering and forwarding puts in front,
/// and without the name of a list if `lists` is set.
fn bare(subject: &str, lists: bool) -> &str {
    const MARKS: &[&str] = &[
        "re", "fw", "fwd", "aw", "wg", "sv", "vs", "vb", "antw", "doorst", "tr", "rif", "r", "i",
        "res", "enc", "odp", "pd", "ynt", "ilt", "回复", "转发", "答复",
    ];
    let mut rest = subject.trim();
    loop {
        let before = rest;
        if let Some((mark, after)) = rest.split_once([':', '：']) {
            // `Re[2]:` as well.
            let mark = mark.split('[').next().unwrap_or(mark).trim().to_lowercase();
            if MARKS.contains(&mark.as_str()) {
                rest = after.trim_start();
            }
        }
        // `[list]`, but not if that is all there is.
        if let Some(after) = rest.strip_prefix('[').and_then(|r| r.split_once(']'))
            && lists
            && !after.1.trim().is_empty()
        {
            rest = after.1.trim_start();
        }
        if rest == before {
            return rest;
        }
    }
}

/// What a conversation is about, for comparing.
pub(crate) fn topic(subject: &str) -> String {
    let words: Vec<_> = bare(subject, true).split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// What stands for a message ID. The topic is part of it: somebody who answers
/// an old mail with a new subject starts something new.
fn key(mid: &str, topic: &str) -> String {
    id("", &[mid, topic])
}

/// The message IDs a message knows of: its own, and the ones before it.
fn knows(message: &Record) -> Vec<String> {
    let mut all = vec![message.text("mid").to_owned()];
    all.extend(message.texts("refs").into_iter().map(str::to_owned));
    all.retain(|mid| !mid.is_empty());
    if all.is_empty() {
        // Nothing to go by, so it is alone.
        all.push(message.id.clone());
    }
    all
}

fn keys(message: &Record) -> Vec<String> {
    let topic = topic(message.text("subject"));
    let known = knows(message);
    known.iter().map(|mid| key(mid, &topic)).collect()
}

/// What stands for a conversation that Gmail put together.
fn google(conversation: &str) -> String {
    id("", &["gmail", conversation])
}

/// Reads everything that [`find`] will look at for these messages. `google` are
/// the conversations they were in on Gmail.
pub(crate) async fn load(
    work: &mut Work<'_>,
    messages: &[Record],
    google_ids: &[String],
) -> Result<()> {
    let all = messages.iter().flat_map(keys);
    let all: Vec<_> = all.chain(google_ids.iter().map(|id| google(id))).collect();
    work.load("link", all.iter().cloned()).await?;
    let threads = all.iter().map(|k| format!("t{k}"));
    work.load("thread", threads).await
}

/// Finds the conversation of a new message, and joins two if it belongs to
/// both. Works in whatever order messages arrive, because an import starts with
/// the newest.
///
/// `google_id` is the conversation it was in on Gmail, if it is from there.
pub(crate) async fn find(
    work: &mut Work<'_>,
    message: &Record,
    google_id: Option<&str>,
) -> Result<String> {
    let keys = keys(message);
    let google = google_id.map(google);
    let own = keys[0].clone();
    let root = keys.get(1).unwrap_or(&own).clone();
    let parent = keys.last().unwrap_or(&own).clone();

    let mut found: BTreeMap<String, Record> = BTreeMap::new();
    for key in keys.iter().chain(&google) {
        let link = work.find("link", key).await?;
        let id = match &link {
            Some(link) => link.text("thread").to_owned(),
            None => format!("t{key}"),
        };
        if let Some(thread) = work.find("thread", &id).await? {
            found.insert(id, thread);
        }
    }
    let size = |t: &Record| t.number("count").unwrap_or_default();
    let mut open: Vec<_> = found.into_values().filter(|t| size(t) < LONGEST).collect();
    open.sort_by_key(|t| (-size(t), t.id.clone()));
    let mut open = open.into_iter();
    let thread = match open.next() {
        Some(first) => {
            let mut total = size(&first);
            for other in open {
                total += size(&other);
                if total <= LONGEST {
                    join(work, &other, &first.id).await?;
                }
            }
            first.id
        }
        // A full one has the root's place, so this starts at the message itself.
        None if work.find("thread", &format!("t{root}")).await?.is_some() => format!("t{own}"),
        None => format!("t{root}"),
    };
    for key in [own, parent].into_iter().chain(google) {
        if format!("t{key}") != thread {
            work.find("link", &key).await?;
            work.put(Record::new("link", key).with("thread", thread.as_str()));
        }
    }
    if work.find("thread", &thread).await?.is_none() {
        // Counted properly at the end. This is for the next one that looks.
        work.put(
            Record::new("thread", &thread)
                .with("at", 0)
                .with("count", 0),
        );
    }
    work.stale.insert(thread.clone());
    Ok(thread)
}

/// What people decided about a conversation.
const DECIDED: &[&str] = &["assigned", "muted", "snoozed", "snoozed_by", "back"];

/// Moves everything from one conversation to another.
async fn join(work: &mut Work<'_>, from: &Record, to: &str) -> Result<()> {
    let of = Query::of("message", 0).only("thread", Is::Equal, from.id.as_str());
    for mut message in work.all(of).await? {
        message.set("thread", Some(to));
        work.put(message);
    }
    if let Some(mut thread) = work.find("thread", to).await? {
        for field in DECIDED {
            if !thread.fields.contains_key(*field)
                && let Some(value) = from.fields.get(*field)
            {
                thread.set(field, Some(value.clone()));
            }
        }
        work.put(thread);
    }
    // Whoever looks for the old one finds the new one.
    if let Some(key) = from.id.strip_prefix('t') {
        work.find("link", key).await?;
        work.put(Record::new("link", key).with("thread", to));
    }
    work.remove("thread", &from.id);
    work.stale.remove(&from.id);
    work.stale.insert(to.to_owned());
    Ok(())
}

/// Works out again what a list shows of every conversation that changed.
pub(crate) async fn recount(work: &mut Work<'_>) -> Result<()> {
    let stale: Vec<String> = std::mem::take(&mut work.stale).into_iter().collect();
    work.load("thread", stale.iter().cloned()).await?;
    for some in stale.chunks(100) {
        let of = Query::of("message", 0).only("thread", Is::OneOf, json!(some));
        let mut inside: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        for message in work.all(of).await? {
            let thread = message.text("thread").to_owned();
            inside.entry(thread).or_default().push(message);
        }
        for id in some {
            let all = inside.remove(id).unwrap_or_default();
            let old = work.find("thread", id).await?;
            match shown(id, all, old.as_ref()) {
                Some(thread) => work.put(thread),
                None => work.remove("thread", id),
            }
        }
    }
    Ok(())
}

/// What a list shows of a conversation. `None` if there is nothing left of it.
fn shown(id: &str, mut all: Vec<Record>, old: Option<&Record>) -> Option<Record> {
    // One that is being deleted for good is in no folder.
    all.retain(|m| m.fields.contains_key("folders"));
    let at = |m: &Record| m.number("at").unwrap_or_default();
    all.sort_by_key(|m| (at(m), m.id.clone()));
    let in_folder = |m: &Record, folder: &str| m.texts("folders").contains(&folder);
    let gone = |m: &Record| in_folder(m, "trash") || in_folder(m, "spam");
    let kept: Vec<&Record> = all.iter().filter(|m| !gone(m)).collect();
    let shown: Vec<&Record> = match kept.is_empty() {
        true => all.iter().collect(),
        false => kept,
    };
    let (first, last) = (shown.first()?, shown.last()?);

    let mut out = Record::new("thread", id);
    for field in DECIDED {
        let value = old.and_then(|o| o.fields.get(*field)).cloned();
        out.set(field, value);
    }
    let subject = bare(first.text("subject"), false);
    out.set("subject", Some(subject).filter(|s| !s.is_empty()));
    out.set("at", Some(at(last)));
    let start = shown.iter().rev().map(|m| m.text("start"));
    out.set("start", start.into_iter().find(|s| !s.is_empty()));
    let mut who: Vec<&str> = Vec::new();
    for message in &shown {
        let name = match message.yes("mine") {
            true => "me",
            false => message.text("name"),
        };
        if !name.is_empty() && !who.contains(&name) {
            who.push(name);
        }
    }
    // The first and the most recent say the most.
    if who.len() > 6 {
        who.drain(1..who.len() - 5);
    }
    out.set("who", Some(json!(who)));
    let count = |test: &dyn Fn(&Record) -> bool| shown.iter().filter(|m| test(m)).count();
    let some = |n: usize| (n > 0).then_some(n);
    out.set("count", Some(shown.len()));
    out.set("unread", some(count(&|m| m.yes("unread"))));
    out.set(
        "starred",
        count(&|m| m.yes("starred")).gt(&0).then(|| at(last)),
    );
    let files: usize = shown.iter().map(|m| crate::message::files(m).len()).sum();
    out.set("files", some(files));
    for field in ["folders", "labels"] {
        let set: BTreeSet<_> = all.iter().flat_map(|m| m.texts(field)).collect();
        out.set(field, (!set.is_empty()).then(|| json!(set)));
    }
    out.flag("bulk", last.yes("bulk"));
    out.flag("invites", shown.iter().any(|m| m.yes("invites")));

    let theirs = shown.iter().rev().find(|m| !m.yes("mine"));
    let mine = shown.iter().rev().find(|m| m.yes("mine"));
    let answered = theirs.is_none_or(|t| t.yes("answered") || mine.is_some_and(|m| at(m) >= at(t)));
    out.flag("answered", answered && mine.is_some());

    let in_inbox = shown.iter().any(|m| in_folder(m, "inbox"));
    if !in_inbox {
        out.set("snoozed", None::<Time>);
        out.set("snoozed_by", None::<&str>);
    }
    let snoozed = out.number("snoozed").is_some();
    if in_inbox && !snoozed {
        let back = out.number("back").unwrap_or_default();
        out.set("inbox", Some(back.max(at(last))));
        // Since when somebody has been waiting: the first message after our
        // last answer. Nobody waits for an answer to a newsletter.
        let since = mine.map(|m| at(m)).unwrap_or(Time::MIN);
        let mut open = shown.iter().filter(|m| !m.yes("mine") && at(m) > since);
        let first = open.find(|m| !m.yes("bulk"));
        let waits = first.filter(|_| !answered && !last.yes("bulk"));
        out.set("waiting", waits.map(|m| at(m)));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics() {
        for subject in [
            "Lunch on Friday",
            "Re: Lunch on  friday",
            "RE: Fwd: AW: Lunch on Friday",
            "Re[2]: [team] Re: Lunch on Friday",
            "[team] Lunch on Friday",
        ] {
            assert_eq!(topic(subject), "lunch on friday", "{subject}");
        }
        assert_eq!(topic("[team]"), "[team]");
        assert_eq!(topic("Note: Re: x"), "note: re: x");
        assert_eq!(topic(""), "");
        topic(&"Re: ".repeat(10_000));
    }

    fn message(id: &str, at: i64, folder: &str) -> Record {
        Record::new("message", id)
            .with("at", at)
            .with("subject", "Hi")
            .with("name", id)
            .with("folders", json!([folder]))
    }

    #[test]
    fn what_a_list_shows() {
        let all = vec![
            message("dana", 1, "archive"),
            message("sam", 2, "sent").with("mine", true),
            message("dana", 3, "inbox").with("unread", true),
            message("eve", 9, "trash"),
        ];
        let out = shown("t", all, None).unwrap();
        assert_eq!(out.number("at"), Some(3));
        assert_eq!(out.texts("who"), ["dana", "me"]);
        assert_eq!(out.number("inbox"), Some(3));
        assert_eq!(out.number("waiting"), Some(3));
        assert_eq!(
            (out.number("count"), out.number("unread")),
            (Some(3), Some(1))
        );
        assert_eq!(out.texts("folders"), ["archive", "inbox", "sent", "trash"]);
    }

    #[test]
    fn put_off_until_later() {
        let old = Record::new("thread", "t").with("snoozed", 99);
        let out = shown("t", vec![message("a", 1, "inbox")], Some(&old)).unwrap();
        assert_eq!(
            (out.number("inbox"), out.number("snoozed")),
            (None, Some(99))
        );
        let old = Record::new("thread", "t").with("back", 50);
        let out = shown("t", vec![message("a", 1, "inbox")], Some(&old)).unwrap();
        assert_eq!(out.number("inbox"), Some(50));
        assert!(shown("t", vec![], None).is_none());
    }
}
