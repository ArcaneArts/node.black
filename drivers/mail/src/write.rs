//! Drafts, and answering.

use crate::Mail;
use crate::address;
use crate::message;
use crate::send::{self, Extra};
use crate::work::{Set, Work};
use nbk_driver::*;
use std::collections::BTreeSet;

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

/// Adds a message from a file.
pub(crate) async fn bring_in(mail: &Mail, work: &mut Work<'_>, input: &Fields) -> Result<()> {
    let text = |field: &str| input.get(field).and_then(Value::as_str).unwrap_or_default();
    let bytes = match (text("file"), text("text")) {
        ("", "") => return Err(Error::bad_input("file", "is required")),
        ("", text) => text.as_bytes().to_vec(),
        (blob, _) => work.cx.blob(blob).await?,
    };
    let folder = match text("folder") {
        "" => "inbox",
        folder => folder,
    };
    if folder != "inbox" {
        let found = work.find("folder", folder).await?;
        if found.is_none_or(|f| f.yes("label")) {
            return Err(Error::bad_input("folder", "is not a folder here"));
        }
    }
    let id = take_in(mail, work, bytes, folder).await?;
    work.out.reply = json!({ "id": id });
    Ok(())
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
