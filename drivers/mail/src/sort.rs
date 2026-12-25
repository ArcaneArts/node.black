//! What people do with conversations, one or many at once.

use crate::junk;
use crate::rules::place;
use crate::work::{Set, Work};
use nbk_driver::*;

/// More than this at once would hold everybody else up. A client that has more
/// asks several times.
const MANY: usize = 1000;

fn has(message: &Record, folder: &str) -> bool {
    message.texts("folders").contains(&folder)
}

/// Makes sure one of the usual folders is there. The sync makes it on the server
/// if it is not.
pub(crate) async fn need(work: &mut Work<'_>, folder: &str) -> Result<()> {
    let name = match folder {
        "archive" => "Archive",
        "trash" => "Trash",
        "spam" => "Spam",
        "inbox" => "Inbox",
        _ => return Err(Error::bad_input("folder", "is not a folder here")),
    };
    if work.find("folder", folder).await?.is_none() {
        let folder = Record::new("folder", folder)
            .with("name", name)
            .with("role", folder);
        work.put(folder);
    }
    Ok(())
}

/// Moves to one folder and out of every other.
fn only_in(message: &mut Record, folder: &str) {
    message.set("folders", Some(json!([folder])));
}

pub(crate) async fn act(work: &mut Work<'_>, call: &Call, first: &Record) -> Result<()> {
    let action = call.action.as_str();
    let input = &call.input;
    let text = |field: &str| input.get(field).and_then(Value::as_str).unwrap_or_default();
    let time = |field: &str| input.get(field).and_then(Value::as_i64);
    let texts = |field: &str| -> Vec<String> {
        let all = input.get(field).and_then(Value::as_array);
        let all = all.into_iter().flatten().filter_map(Value::as_str);
        all.map(str::to_owned).collect()
    };
    let now = work.cx.now;

    // Everything that can be wrong comes before anything is changed.
    let folder = text("folder").to_owned();
    let mut folder_name = String::new();
    match action {
        "archive" | "mute" => need(work, "archive").await?,
        "trash" => need(work, "trash").await?,
        "spam" => need(work, "spam").await?,
        "to_inbox" | "snooze" => need(work, "inbox").await?,
        "move" => {
            let found = work.find("folder", &folder).await?;
            let found = found.filter(|f| !f.yes("label") && f.text("role") != "drafts");
            let found = found.ok_or_else(|| Error::bad_input("folder", "is not a folder here"))?;
            folder_name = found.text("name").to_owned();
        }
        "label" => {
            for label in texts("add") {
                let found = work.find("folder", &label).await?;
                if found.is_none_or(|f| !f.yes("label")) {
                    return Err(Error::bad_input(
                        "add",
                        format!("{label} is not a label here"),
                    ));
                }
            }
        }
        _ => {}
    }
    let until = time("until").unwrap_or_default();
    if action == "snooze" && until <= now {
        return Err(Error::bad_input("until", "is in the past"));
    }
    let mut ids = vec![first.id.clone()];
    ids.extend(texts("also"));
    ids.sort();
    ids.dedup();
    if ids.len() > MANY {
        return Err(Error::bad_input("also", format!("has more than {MANY}")));
    }
    work.load("thread", ids.iter().cloned()).await?;
    let only = text("only").to_owned();
    // Otherwise it goes once it is gone from the server as well.
    let is_alone = work.find("account", "account").await?.is_none();
    let mut count = 0;

    for id in &ids {
        let Some(mut thread) = work.find("thread", id).await? else {
            // Somebody else was faster.
            continue;
        };
        let of = Query::of("message", 0).only("thread", Is::Equal, id.as_str());
        let mut all = work.all(of).await?;
        all.sort_by_key(|m| (m.number("at"), m.id.clone()));
        if !only.is_empty() {
            all.retain(|m| m.id == only);
            if all.is_empty() {
                return Err(Error::bad_input("only", "is not in this conversation"));
            }
        }
        let newest = all.iter().rposition(|m| !m.yes("mine"));
        let newest = newest.or(all.len().checked_sub(1));
        for (i, message) in all.iter_mut().enumerate() {
            let is_newest = Some(i) == newest || !only.is_empty();
            let was_junk = has(message, "spam");
            match action {
                "archive" | "mute" if has(message, "inbox") => place(message, "archive"),
                "to_inbox" | "bring_back" | "snooze" => {
                    let back = action == "to_inbox" && !(has(message, "sent") && only.is_empty());
                    let gone = has(message, "trash") || has(message, "spam");
                    // Something to put off has to be in the inbox first.
                    let missing = first_in(&thread) && is_newest;
                    if back || (action == "to_inbox" && gone) || (action == "snooze" && missing) {
                        place(message, "inbox");
                    }
                }
                "trash" => only_in(message, "trash"),
                "spam" if !message.yes("mine") => only_in(message, "spam"),
                "move" if folder == "trash" => only_in(message, "trash"),
                "move" if !message.yes("mine") || !only.is_empty() => place(message, &folder),
                "label" => {
                    let remove = texts("remove");
                    let mut labels: Vec<_> = message
                        .texts("labels")
                        .into_iter()
                        .map(str::to_owned)
                        .filter(|l| !remove.contains(l))
                        .chain(texts("add"))
                        .collect();
                    labels.sort();
                    labels.dedup();
                    message.set("labels", (!labels.is_empty()).then_some(labels));
                }
                "read" => message.flag("unread", false),
                "unread" if is_newest => message.flag("unread", true),
                "star" if is_newest => message.flag("starred", true),
                "unstar" => message.flag("starred", false),
                "delete" if has(message, "trash") || has(message, "spam") => {
                    if is_alone {
                        work.remove("message", &message.id);
                        continue;
                    }
                    message.set("folders", None::<Value>);
                }
                _ => {}
            }
            let is_junk = has(message, "spam");
            if is_junk != was_junk && !has(message, "trash") {
                junk::note(work, message, is_junk);
                if !is_junk {
                    message.set("doubt", None::<&str>);
                }
            }
            work.put(message.clone());
        }
        match action {
            "snooze" => {
                thread.set("snoozed", Some(until));
                thread.set("snoozed_by", work.cx.caller.user.clone());
                thread.set("back", None::<Time>);
            }
            "bring_back" => {
                thread.set("snoozed", None::<Time>);
                thread.set("snoozed_by", None::<&str>);
                thread.set("back", Some(now));
            }
            "assign" => thread.set("assigned", Some(text("who")).filter(|w| !w.is_empty())),
            "mute" => thread.flag("muted", true),
            "unmute" => thread.flag("muted", false),
            _ => {}
        }
        work.put(thread);
        work.stale.insert(id.clone());
        count += 1;
    }

    let mut about = Record::new("thread", &first.id);
    let subject = first.text("subject");
    about.set(
        "subject",
        Some(if subject.is_empty() {
            "(no subject)"
        } else {
            subject
        }),
    );
    about.set("count", Some(count));
    about.set("folder", Some(folder_name));
    about.set("until", Some(until));
    let who = text("who");
    // Named like the field, so that whoever reads the line sees their name.
    about.set("assigned", Some(who).filter(|w| !w.is_empty()));
    let line = match action {
        "archive" => "archived",
        "to_inbox" => "inboxed",
        "trash" => "trashed",
        "spam" => "spammed",
        "move" => "moved",
        "label" => "labelled",
        "star" => "starred",
        "unstar" => "unstarred",
        "snooze" => "snoozed",
        "bring_back" => "returned",
        "assign" if who.is_empty() => "unassigned",
        "assign" => "assigned",
        "mute" => "muted",
        "unmute" => "unmuted",
        "delete" => "deleted",
        same => same,
    };
    match count > 1 {
        true => work.say(&format!("{line}_many"), &about),
        false => work.say(line, &about),
    }
    if action == "assign" && !who.is_empty() {
        work.tell(To::User(who.to_owned()), "given", &about);
    }
    if action == "snooze" {
        work.wake("return", until);
    }
    work.wake("sync", now);
    Ok(())
}

/// Whether nothing of a conversation is in the inbox.
fn first_in(thread: &Record) -> bool {
    !thread.texts("folders").contains(&"inbox")
}

/// Brings back what was put off until now.
pub(crate) async fn bring_back(cx: &Cx) -> Result<Outcome> {
    let mut work = Work::new(cx);
    let due = Query::of("thread", 0).only("snoozed", Is::Below, cx.now + 1);
    for mut thread in work.all(due).await? {
        let who = match thread.text("snoozed_by") {
            "" => To::Everyone,
            user => To::User(user.to_owned()),
        };
        thread.set("snoozed", None::<Time>);
        thread.set("snoozed_by", None::<&str>);
        thread.set("back", Some(cx.now));
        let mut about = Record::new("thread", &thread.id);
        let subject = thread.text("subject");
        about.set(
            "subject",
            Some(if subject.is_empty() {
                "(no subject)"
            } else {
                subject
            }),
        );
        work.tell(who, "back", &about);
        work.stale.insert(thread.id.clone());
        work.put(thread);
    }
    crate::thread::recount(&mut work).await?;
    let next = Query::of("thread", 1)
        .only("snoozed", Is::AtLeast, cx.now + 1)
        .up("snoozed");
    if let Some(at) = cx
        .records(&next)
        .await?
        .first()
        .and_then(|t| t.number("snoozed"))
    {
        work.wake("return", at);
    }
    Ok(work.take())
}

/// Adds, renames and removes folders and labels.
pub(crate) async fn folder(work: &mut Work<'_>, call: &Call) -> Result<()> {
    let text = |field: &str| call.input.get(field).and_then(Value::as_str);
    let name = text("name").unwrap_or_default().trim();
    if call.action != "remove_folder" {
        let odd = |c: char| c.is_control();
        if name.is_empty() || name.len() > 200 || name.contains(odd) {
            return Err(Error::bad_input("name", "is empty or not a name"));
        }
        let all = work.all(Query::of("folder", 0)).await?;
        let mut others = all
            .iter()
            .filter(|f| call.on.as_ref().is_none_or(|on| on.id != f.id));
        if others.any(|f| f.text("name").eq_ignore_ascii_case(name)) {
            return Err(Error::bad_input("name", "is taken"));
        }
    }
    match &call.on {
        None => {
            let mut folder = Record::new("folder", format!("own-{}", work.cx.new_id()))
                .with("name", name)
                .with("role", "other");
            folder.flag("label", call.input.get("label") == Some(&Value::Bool(true)));
            work.out.reply = json!({ "id": folder.id });
            work.say("folder_added", &folder);
            work.put(folder);
        }
        Some(folder) if folder.text("role") != "other" => {
            return Err(Error::bad_input(
                "on",
                "is one of the usual folders, which stay",
            ));
        }
        Some(folder) if call.action == "rename_folder" => {
            let mut folder = folder.clone();
            folder.set("name", Some(name));
            work.find("folder", &folder.id).await?;
            work.say("folder_renamed", &folder);
            work.put(folder);
        }
        Some(folder) => {
            let label = folder.yes("label");
            let field = if label { "labels" } else { "folders" };
            let inside = Query::of("message", 0).only(field, Is::Has, folder.id.as_str());
            let count = work.cx.count(&inside).await?;
            if !label && count > 0 {
                let why = format!("still has {count} messages. Move them somewhere else first.");
                return Err(Error::bad_input("on", why));
            }
            if count > MANY as u64 * 5 {
                let why = format!("is on {count} messages, which is too many to change at once");
                return Err(Error::bad_input("on", why));
            }
            for mut message in work.all(inside).await? {
                let labels = message.texts("labels").into_iter();
                let labels: Vec<_> = labels
                    .filter(|l| *l != folder.id)
                    .map(str::to_owned)
                    .collect();
                message.set("labels", (!labels.is_empty()).then_some(labels));
                work.stale.insert(message.text("thread").to_owned());
                work.put(message);
            }
            work.find("folder", &folder.id).await?;
            work.say("folder_removed", folder);
            work.remove("folder", &folder.id);
        }
    }
    work.wake("sync", work.cx.now);
    Ok(())
}

/// The part of a message that a device may change by itself. Everything else is
/// for actions and for the server.
pub(crate) fn may_change(edit: &Edit) -> bool {
    let (Some(before), Some(after)) = (&edit.before, &edit.after) else {
        return false;
    };
    let mut all = before.fields.keys().chain(after.fields.keys());
    let free: &[&str] = match after.kind.as_str() {
        "message" => &["unread", "starred", "folders", "labels"],
        "thread" => &["assigned", "muted", "snoozed", "snoozed_by", "back"],
        _ => &[],
    };
    all.all(|f| before.fields.get(f) == after.fields.get(f) || free.contains(&f.as_str()))
}
