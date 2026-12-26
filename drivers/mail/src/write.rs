//! Drafts, and answering.

use crate::Mail;
use crate::address;
use crate::gmail::{self, Was};
use crate::message;
use crate::net::imap::Got;
use crate::send::{self, Extra};
use crate::sync::ACCOUNT;
use crate::thread;
use crate::work::{Set, Work};
use nbk_driver::*;
use nbk_formats::mail::Mail as Letter;
use nbk_formats::mbox;
use std::collections::{BTreeMap, BTreeSet};

/// What somebody writes. The same fields are in a draft and in the outbox.
const FIELDS: &[&str] = &[
    "from", "to", "cc", "bcc", "subject", "text", "plain", "files", "names", "answers", "how",
    "quote",
];

fn written(kind: &str, id: impl Into<String>, from: &Fields) -> Record {
    let mut out = Record::new(kind, id);
    for field in FIELDS {
        out.set(field, from.get(*field).filter(|v| !v.is_null()).cloned());
    }
    out
}

/// Saves a draft. What is not mentioned stays as it was.
pub(crate) async fn save(work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let id = input.get("id").and_then(Value::as_str).unwrap_or_default();
    let id = match id {
        "" => work.cx.new_id(),
        id if id.len() > 64 => return Err(Error::bad_input("id", "is too long")),
        id => id.to_owned(),
    };
    let old = work.find("draft", &id).await?;
    let mut draft = old.unwrap_or_else(|| Record::new("draft", &id));
    for field in FIELDS {
        if let Some(value) = input.get(*field) {
            draft.set(field, Some(value.clone()).filter(|v| !v.is_null()));
        }
    }
    draft.set("changed", Some(work.cx.now));
    work.put(draft);
    work.out.reply = json!({ "id": id });
    Ok(())
}

/// Starts an answer to a message: who it goes to, the subject, and what it
/// answers.
pub(crate) async fn answer(work: &mut Work<'_>, old: &Record, input: &Fields) -> Result<()> {
    let how = input.get("how").and_then(Value::as_str);
    let how = how.unwrap_or("reply");
    let account = crate::sync::account(work.cx).await?;
    let identities = work.all(Query::of("identity", 0)).await?;
    let own = account.iter().chain(&identities);
    let mut own: BTreeSet<_> = own.map(|a| a.text("address").to_lowercase()).collect();
    own.extend(crate::own::addresses(work.cx).await?);
    let texts =
        |field: &str| -> Vec<String> { old.texts(field).into_iter().map(str::to_owned).collect() };
    let received = [texts("to"), texts("cc")].concat();

    let mut draft = Record::new("draft", work.cx.new_id());
    draft.set("answers", Some(old.id.as_str()));
    draft.set("how", Some(how));
    draft.flag("quote", true);
    draft.set("changed", Some(work.cx.now));
    // From the address it was sent to. The door knows it, also for a hidden copy.
    let came = old.text(crate::arrive::CAME_TO).to_owned();
    let mut to = [vec![came], received.clone()].concat().into_iter();
    let from = to.find_map(|to| {
        let plain = address::plain(&to);
        let bare = crate::own::without_tag(&plain);
        [plain, bare].into_iter().find(|one| own.contains(one))
    });
    let from = match old.yes("mine") {
        true => Some(old.text("from").to_owned()),
        false => from,
    };
    let from = from.filter(|f| own.contains(&f.to_lowercase()));
    let text = input
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let signature = send::signature(work, from.as_deref().unwrap_or_default()).await?;
    let text = match signature.as_str() {
        "" => text.to_owned(),
        signature => format!("{text}\n\n{signature}"),
    };
    draft.set("text", Some(text).filter(|t| !t.is_empty()));
    draft.set("from", from);

    let subject = old.text("subject").trim();
    let mark = if how == "forward" { "Fwd:" } else { "Re:" };
    let start = subject.get(..mark.len()).unwrap_or_default();
    draft.set(
        "subject",
        Some(match start.eq_ignore_ascii_case(mark) {
            true => subject.to_owned(),
            false => format!("{mark} {subject}"),
        }),
    );

    let to = match (old.yes("mine"), texts("reply_to")) {
        // Writing again to whoever did not answer.
        (true, _) => texts("to"),
        (false, reply_to) if !reply_to.is_empty() => reply_to,
        (false, _) => {
            let name = Some(old.text("name")).filter(|n| !n.is_empty());
            vec![address::write(&nbk_formats::mail::Person {
                name: name.map(str::to_owned),
                address: old.text("from").to_owned(),
            })]
        }
    };
    let mut seen = BTreeSet::new();
    let mut others = |all: Vec<String>, own_too: bool| -> Vec<String> {
        let mut all = all;
        all.retain(|t| {
            let plain = address::plain(t);
            (own_too || !own.contains(&plain)) && !plain.is_empty() && seen.insert(plain)
        });
        all
    };
    if how != "forward" {
        let to = others(to, true);
        draft.set("to", (!to.is_empty()).then_some(to));
    }
    if how == "all" {
        let cc = others(received, false);
        draft.set("cc", (!cc.is_empty()).then_some(cc));
    }
    work.out.reply = json!({ "id": draft.id, "draft": draft.fields });
    work.put(draft);
    Ok(())
}

/// Sends a draft, or something written in one go.
pub(crate) async fn send(
    mail: &Mail,
    work: &mut Work<'_>,
    draft: Option<&Record>,
    input: &Fields,
) -> Result<()> {
    let it = match draft {
        Some(draft) => draft.clone(),
        None => written("draft", "", input),
    };
    let at = input.get("at").and_then(Value::as_i64);
    if at.is_some_and(|at| at > work.cx.now + 366 * 24 * 3_600_000) {
        return Err(Error::bad_input("at", "is more than a year away"));
    }
    let invite = match input.get("invite").and_then(Value::as_str) {
        Some(blob) => Some(crate::invite::to_send(mail, work.cx.blob(blob).await?).await?),
        None => None,
    };
    let extra = Extra {
        at,
        invite,
        ..Extra::default()
    };
    let out = send::queue(mail, work, &it, extra).await?;
    if let Some(draft) = draft {
        work.remove("draft", &draft.id);
    }
    let goes = out.number("at").unwrap_or_default();
    let line = match goes > work.cx.now + 5 * 60_000 {
        true => "later",
        false => "sending",
    };
    work.say(line, &send::shown(&out));
    work.out.reply = json!({ "id": out.id, "at": goes });
    Ok(())
}

/// Keeps something in the outbox from going out.
pub(crate) fn stop(work: &mut Work<'_>, it: &Record) -> Result<()> {
    still_here(it)?;
    let mut it = it.clone();
    work.say("stopped", &send::shown(&it));
    if it.yes("some") {
        // Some have it already, so it cannot be as if nothing had happened.
        crate::own::stop(work, &mut it);
        work.put(it);
        return Ok(());
    }
    it.set("state", Some("stopped"));
    work.put(it);
    Ok(())
}

fn still_here(it: &Record) -> Result<()> {
    match it.text("state") {
        "sending" | "sent" => Err(Error::Conflict {
            what: "it is on its way, so it".into(),
        }),
        _ => Ok(()),
    }
}

/// Makes something in the outbox a draft again, for whoever asks.
pub(crate) fn edit(work: &mut Work<'_>, it: &Record) -> Result<()> {
    still_here(it)?;
    if it.yes("some") {
        let why = "has reached some of them already. Stop it, and write another one";
        return Err(Error::bad_input("on", why));
    }
    let mut draft = written("draft", work.cx.new_id(), &it.fields);
    draft.set("changed", Some(work.cx.now));
    work.remove("outgoing", &it.id);
    work.say("edited", &send::shown(it));
    work.out.reply = json!({ "id": draft.id });
    work.put(draft);
    Ok(())
}

/// Tries again with something that did not go out, or perhaps did.
pub(crate) fn retry(work: &mut Work<'_>, it: &Record) -> Result<()> {
    still_here(it)?;
    if work.cx.caller.by_itself {
        let why = "somebody has to look at it first, and send it";
        return Err(Error::bad_input("on", why));
    }
    let mut it = it.clone();
    // An AI has to wait here too, or this would be the way around it.
    let wait = if work.cx.caller.ai { 60_000 } else { 0 };
    it.set("state", Some("waiting"));
    it.set("at", Some(work.cx.now + wait));
    it.set("tries", None::<i64>);
    it.set("problem", None::<&str>);
    crate::own::again(&mut it);
    work.say("retried", &send::shown(&it));
    work.wake("send", work.cx.now + wait);
    work.put(it);
    Ok(())
}

/// Adds a message from a file, or all of them from a mailbox.
pub(crate) async fn bring_in(mail: &Mail, work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let text = |field: &str| input.get(field).and_then(Value::as_str).unwrap_or_default();
    let bytes = match (text("file"), text("text")) {
        ("", "") => return Err(Error::bad_input("file", "is required")),
        ("", text) => text.as_bytes().to_vec(),
        (blob, _) => work.cx.blob(blob).await?,
    };
    let many = bytes.trim_ascii_start().starts_with(b"From ");
    let folder = match text("folder") {
        // Nobody wants years of old mail in there.
        "" if many => "archive",
        "" => "inbox",
        folder => folder,
    };
    if !matches!(folder, "inbox" | "archive") {
        let found = work.find("folder", folder).await?;
        if found.is_none_or(|f| f.yes("label")) {
            return Err(Error::bad_input("folder", "is not a folder here"));
        }
    }
    if many {
        return mailbox(mail, work, &bytes, folder, text("source")).await;
    }
    let id = take_in(mail, work, bytes, folder).await?;
    work.out.reply = json!({ "id": id });
    Ok(())
}

/// Adds the messages of a mailbox. A large one comes in pieces, and the same piece
/// again changes nothing. Nobody is told, no rule applies, and nothing in them
/// does anything by itself.
async fn mailbox(
    mail: &Mail,
    work: &mut Work<'_>,
    piece: &[u8],
    folder: &str,
    source: &str,
) -> Result<()> {
    let source = match source.trim() {
        "" => "a mailbox",
        source if source.chars().count() > 100 || source.contains(char::is_control) => {
            return Err(Error::bad_input("source", "is not a name on one line"));
        }
        source => source,
    };
    let all = mail.reader.mailbox(piece).await?;
    let all = all.ok_or_else(|| Error::bad_input("file", "this is not a mailbox"))?;
    // A letter from a stranger could say that it has labels. Google says it of
    // every one.
    let google = is_from_google(&all);

    let count = all.len();
    let mut found = Vec::with_capacity(count);
    for (mail, bytes) in all {
        let Some(mail) = mail else { continue };
        let got = Got {
            size: bytes.len() as u64,
            ..Got::default()
        };
        let mut message = message::from_head(&mail, &got, work.cx.now);
        message::fill(&mut message, &mail);
        let labels = google.then(|| mbox::gmail_labels(&mail)).flatten();
        let thread = google.then(|| mbox::gmail_thread(&mail)).flatten();
        let was = match labels {
            Some(labels) => gmail::was(&labels),
            None => Was::default(),
        };
        found.push((message, bytes, was, thread.map(str::to_owned)));
    }
    let left_out = count - found.len();

    let ids: Vec<_> = found.iter().map(|(m, ..)| m.id.clone()).collect();
    work.load("message", ids).await?;
    let records: Vec<_> = found.iter().map(|(m, ..)| m.clone()).collect();
    let threads: Vec<_> = found.iter().filter_map(|(.., t)| t.clone()).collect();
    thread::load(work, &records, &threads).await?;
    let account = work.find(ACCOUNT, ACCOUNT).await?.is_some();
    let mut labels = Labels::of(work).await?;

    let who = work.cx.caller.user.clone();
    let brought = message::id("b", &[who.as_deref().unwrap_or_default(), source]);
    let (mut added, mut known) = (0_i64, 0_i64);
    let (mut fresh, mut letters) = (Vec::with_capacity(found.len()), Vec::new());
    let mut seen = BTreeSet::new();
    for (message, bytes, was, thread) in found {
        // Also if it is in there twice.
        let there = work.find("message", &message.id).await?.is_some();
        if there || !seen.insert(message.id.clone()) {
            known += 1;
            continue;
        }
        fresh.push((message, was, thread));
        letters.push(bytes);
    }
    let blobs = save_all(work.cx, letters).await?;
    for ((mut message, was, thread), blob) in fresh.into_iter().zip(blobs) {
        message.set("raw", Some(blob));
        message.set("brought", Some(brought.as_str()));
        match google {
            true => message.set("folders", Some(json!(was.folders))),
            false => message.set("folders", Some(json!([folder]))),
        }
        message.flag("mine", was.folders.contains("sent"));
        message.flag("unread", was.unread);
        message.flag("starred", was.starred);
        let ours = labels.ids(work, &was.labels);
        message.set("labels", (!ours.is_empty()).then_some(ours));
        message.flag("upload", account);
        let thread = thread::find(work, &message, thread.as_deref()).await?;
        message.set("thread", Some(thread));
        work.put(message);
        added += 1;
    }

    let old = work.find("brought", &brought).await?;
    let mut about = old.unwrap_or_else(|| {
        Record::new("brought", brought.as_str())
            .with("source", source)
            .with("who", who)
            .with("at", work.cx.now)
    });
    let so_far = about.number("count").unwrap_or_default();
    about.set("count", Some(so_far + added));
    if added > 0 {
        work.put(about.clone());
        about.set("count", Some(added));
        work.say("brought_in_many", &about);
    }
    if account {
        work.wake("sync", work.cx.now);
    }
    work.out.reply = json!({ "added": added, "known": known, "left_out": left_out });
    Ok(())
}

/// Saves many letters, and gives their blobs in the same order. Each has to wait until
/// the disk says that it is safe, and a disk says that of many as quickly as of one.
async fn save_all(cx: &Cx, letters: Vec<Vec<u8>>) -> Result<Vec<String>> {
    const AT_ONCE: usize = 24;
    let broken = |e: tokio::task::JoinError| Error::broken(e.to_string());
    let mut out = vec![String::new(); letters.len()];
    let mut going = tokio::task::JoinSet::new();
    let mut letters = letters.into_iter().enumerate();
    loop {
        while going.len() < AT_ONCE
            && let Some((n, bytes)) = letters.next()
        {
            let (cx, here) = (cx.clone(), tokio::runtime::Handle::current());
            // Not on the threads that answer everybody else.
            going.spawn_blocking(move || (n, here.block_on(cx.put_blob("messages", bytes))));
        }
        match going.join_next().await {
            None => return Ok(out),
            Some(done) => {
                let (n, blob) = done.map_err(broken)?;
                out[n] = blob?.id;
            }
        }
    }
}

fn is_from_google(all: &[(Option<Letter>, Vec<u8>)]) -> bool {
    let read: Vec<_> = all.iter().filter_map(|(mail, _)| mail.as_ref()).collect();
    let labelled =
        |mail: &&Letter| mbox::gmail_labels(mail).is_some() && mbox::gmail_thread(mail).is_some();
    !read.is_empty() && read.iter().all(labelled)
}

/// The labels of an inbox, by their names.
struct Labels {
    known: BTreeMap<String, String>,
}

impl Labels {
    /// More than Gmail allows. A file could make up one for every letter.
    const MOST: usize = 10_000;

    async fn of(work: &mut Work<'_>) -> Result<Self> {
        let all = work.all(Query::of("folder", 0)).await?;
        let all = all.into_iter().filter(|f| f.yes("label"));
        let known = all.map(|f| (f.text("name").to_lowercase(), f.id));
        Ok(Self {
            known: known.collect(),
        })
    }

    /// The IDs of these, and makes those that are not there yet.
    fn ids(&mut self, work: &mut Work<'_>, names: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for name in names {
            let plain = name.replace(char::is_control, " ");
            let name = message::cut(plain.trim(), 200);
            let key = name.to_lowercase();
            if name.is_empty() {
                continue;
            }
            if !self.known.contains_key(&key) && self.known.len() < Self::MOST {
                // The same one every time, also if two pieces come at once.
                let id = message::id("own-", &["label", &key]);
                work.put(
                    Record::new("folder", id.as_str())
                        .with("name", name)
                        .with("role", "other")
                        .with("label", true),
                );
                self.known.insert(key.clone(), id);
            }
            out.extend(self.known.get(&key).cloned());
        }
        out.sort();
        out.dedup();
        out
    }
}

/// The same for bytes. Returns the message's ID, also if we had it already.
pub(crate) async fn take_in(
    mail: &Mail,
    work: &mut Work<'_>,
    bytes: Vec<u8>,
    folder: &str,
) -> Result<String> {
    let read = mail.reader.mail(&bytes).await?;
    let read = read.ok_or_else(|| Error::bad_input("file", "this is not a mail"))?;
    let id = message::id_of(&read, bytes.len() as u64);
    let blob = work.cx.put_blob("messages", bytes.clone()).await?;
    let at = read.sent.map_or(work.cx.now, |s| s.at);
    let added = send::add(work, &read, &bytes, &blob.id, folder, at).await?;
    if let Some(message) = added {
        let mut about = message.clone();
        if about.text("subject").is_empty() {
            about.set("subject", Some("(no subject)"));
        }
        work.say("brought_in", &about);
        work.wake("sync", work.cx.now);
    }
    Ok(id)
}
