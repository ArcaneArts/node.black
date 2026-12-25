//! What happens to new mail by itself.

use crate::Mail;
use crate::address;
use crate::message;
use crate::send;
use crate::sync::in_inbox;
use crate::work::{Set, Work};
use nbk_driver::*;

/// People are told about this many new messages at once, and only about recent
/// ones. After a week away nobody wants a thousand notices.
const TELL: usize = 10;
const RECENT: i64 = 60 * 60 * 1000;

/// Applies everything to messages that just came in.
pub(crate) async fn arrived(mail: &Mail, work: &mut Work<'_>, ids: &[String]) -> Result<()> {
    let rules = in_order(work.cx).await?;
    let mut told = 0;
    for id in ids {
        let Some(mut message) = work.find("message", id).await? else {
            continue;
        };
        if !in_inbox(&message) || message.yes("mine") {
            continue;
        }
        let thread = message.text("thread").to_owned();
        let sender = address::plain(message.text("from"));
        let known = work.find("person", &person(&sender)).await?;
        if known.is_some_and(|p| p.yes("blocked")) {
            place(&mut message, "spam");
            work.stale.insert(thread);
            work.put(message);
            continue;
        }
        if let Some(mut whole) = work.find("thread", &thread).await? {
            if whole.yes("muted") {
                place(&mut message, "archive");
                message.flag("unread", false);
            }
            // Somebody answered, so it should not wait any longer.
            if whole.fields.remove("snoozed").is_some() {
                whole.set("snoozed_by", None::<&str>);
                work.put(whole);
            }
        }
        work.stale.insert(thread.clone());
        work.put(message.clone());
        for rule in &rules {
            if fits(mail, work.cx, rule, &message).await? {
                apply(mail, work, rule, id).await?;
            }
        }
        let Some(message) = work.find("message", id).await? else {
            continue;
        };
        let recent = work.cx.now - message.number("at").unwrap_or_default() < RECENT;
        if in_inbox(&message) && message.yes("unread") && recent && told < TELL {
            told += 1;
            let found = work.find("thread", &thread).await?;
            let assigned = found
                .as_ref()
                .map(|t| t.text("assigned"))
                .unwrap_or_default();
            let to = match assigned {
                "" => To::Everyone,
                user => To::User(user.to_owned()),
            };
            tell_new(work, to, &message);
        }
    }
    Ok(())
}

fn tell_new(work: &mut Work<'_>, to: To, message: &Record) {
    let mut about = message.clone();
    about
        .fields
        .retain(|k, _| matches!(k.as_str(), "name" | "subject" | "bulk"));
    if about.text("name").is_empty() {
        about.set("name", Some("Somebody"));
    }
    if about.text("subject").is_empty() {
        about.set("subject", Some("(no subject)"));
    }
    about.set("thread", Some(message.text("thread")));
    work.tell(to, "new", &about);
}

/// The ID of what is known about somebody with this address.
pub(crate) fn person(address: &str) -> String {
    message::id("p", &[&address.to_lowercase()])
}

/// Puts a message in one folder and takes it out of the inbox, the archive, the
/// trash and spam. A copy among the sent ones stays there.
pub(crate) fn place(message: &mut Record, folder: &str) {
    let now = message.texts("folders").into_iter();
    let mut now: Vec<String> = now.filter(|f| *f == "sent").map(str::to_owned).collect();
    if !now.iter().any(|f| f == folder) {
        now.push(folder.to_owned());
    }
    now.sort();
    message.set("folders", Some(now));
}

async fn in_order(cx: &Cx) -> Result<Vec<Record>> {
    let mut all = cx.all(Query::of("rule", 0)).await?;
    all.retain(|r| !r.yes("off"));
    all.sort_by_key(|r| (r.number("order").unwrap_or_default(), r.id.clone()));
    Ok(all)
}

/// Whether a rule is about this message. Everything it asks for has to be true.
pub(crate) async fn fits(mail: &Mail, cx: &Cx, rule: &Record, message: &Record) -> Result<bool> {
    let has = |text: &str, part: &str| text.to_lowercase().contains(&part.to_lowercase());
    // Several words with commas between them: any of these.
    let any = |text: &str, parts: &str| {
        let mut parts = parts.split(',').map(str::trim).filter(|p| !p.is_empty());
        parts.any(|p| has(text, p))
    };
    let mut asks = false;
    let from = rule.text("if_from");
    if !from.is_empty() {
        asks = true;
        let text = format!("{} {}", message.text("name"), message.text("from"));
        if !any(&text, from) {
            return Ok(false);
        }
    }
    let to = rule.text("if_to");
    if !to.is_empty() {
        asks = true;
        let all = [message.texts("to"), message.texts("cc")].concat();
        if !any(&all.join(" "), to) {
            return Ok(false);
        }
    }
    let subject = rule.text("if_subject");
    if !subject.is_empty() {
        asks = true;
        if !any(message.text("subject"), subject) {
            return Ok(false);
        }
    }
    if rule.yes("if_files") {
        asks = true;
        if message::files(message).is_empty() {
            return Ok(false);
        }
    }
    let words = rule.text("if_words");
    if !words.is_empty() {
        asks = true;
        let raw = message.text("raw");
        let text = match raw.is_empty() {
            true => None,
            false => mail.reader.mail(&cx.blob(raw).await?).await?,
        };
        let text = text.map(|m| m.text).unwrap_or_default();
        if !any(&format!("{} {text}", message.text("subject")), words) {
            return Ok(false);
        }
    }
    // One that asks for nothing would do something to all mail.
    Ok(asks)
}

/// Does what a rule says with one message.
pub(crate) async fn apply(mail: &Mail, work: &mut Work<'_>, rule: &Record, id: &str) -> Result<()> {
    let Some(mut message) = work.find("message", id).await? else {
        return Ok(());
    };
    let folder = match rule.text("folder") {
        "" if rule.yes("trash") => "trash",
        "" if rule.yes("archive") => "archive",
        other => other,
    };
    if !folder.is_empty() && work.find("folder", folder).await?.is_some() {
        place(&mut message, folder);
    }
    if rule.yes("star") {
        message.flag("starred", true);
    }
    if rule.yes("read") {
        message.flag("unread", false);
    }
    let mut labels: Vec<String> = message
        .texts("labels")
        .iter()
        .map(|l| (*l).into())
        .collect();
    for label in rule.texts("labels") {
        let real = work.find("folder", label).await?;
        if real.is_some_and(|f| f.yes("label")) && !labels.iter().any(|l| l == label) {
            labels.push(label.to_owned());
        }
    }
    labels.sort();
    message.set("labels", (!labels.is_empty()).then_some(labels));
    let thread = message.text("thread").to_owned();
    work.stale.insert(thread.clone());
    work.put(message.clone());
    let who = rule.text("assign");
    if !who.is_empty()
        && let Some(mut whole) = work.find("thread", &thread).await?
    {
        whole.set("assigned", Some(who));
        work.put(whole);
    }
    let to = rule.text("forward");
    if !to.is_empty() {
        send::pass_on(mail, work, rule, &message, to).await?;
    }
    Ok(())
}
