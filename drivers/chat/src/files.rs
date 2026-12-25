//! A channel as files: each message as Markdown, and what was sent with them.

use crate::act;
use crate::bring;
use crate::send::{Draft, Sender, attached_names};
use nbk_driver::*;

/// Who wrote it and when, above the text. Good for reading, and it must not be
/// changed.
fn head(cx: &Cx, message: &Record) -> Result<String> {
    let time = |at: Time| {
        let at = jiff::Timestamp::from_millisecond(at);
        let bad = |_| Error::bad_input("at", "is not a usable time");
        at.map(|at| at.to_string()).map_err(bad)
    };
    let at = message.number("at").unwrap_or_default();
    let mut out = format!(
        "---\nfrom: node:{}\nat: {}\n",
        message.text("from"),
        time(at)?
    );
    if let Some(name) = bring::written_by(message) {
        out += &format!("written by: {name}\n");
    }
    if message.yes("ai") {
        out += "ai: true\n";
    }
    if let Some(edited) = message.number("edited") {
        out += &format!("edited: {}\n", time(edited)?);
    }
    if let Some(gone) = message.number("gone") {
        out += &format!("deleted: {}\n", time(gone)?);
    }
    for field in ["thread", "answers"] {
        let id = message.text(field);
        if !id.is_empty() {
            out += &format!("{field}: node:{}#message/{id}\n", cx.node.id);
        }
    }
    for file in message.texts("files") {
        out += &format!("file: {file}\n");
    }
    for name in attached_names(message) {
        out += &format!("file: files/{}/{name}\n", message.id);
    }
    for option in message.texts("options") {
        out += &format!("option: {option}\n");
    }
    Ok(out + "---\n\n")
}

pub fn export(cx: &Cx, message: &Record) -> Result<File> {
    let n = message.number("n").unwrap_or_default();
    let safe: String = message
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Ok(File {
        name: format!("{n:09}-{safe}.md"),
        bytes: format!("{}{}\n", head(cx, message)?, message.text("text")).into_bytes(),
    })
}

pub async fn import(cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
    let wrong = |why: &str| Error::bad_input("file", why);
    let text = std::str::from_utf8(&file.bytes).map_err(|_| wrong("is not text"))?;
    let text = text.replace("\r\n", "\n");
    let Some(message) = existing else {
        if text.starts_with("---\nfrom: ") {
            return Err(wrong(
                "has a sender in it. A new message is always from you",
            ));
        }
        let draft = Draft {
            fields: Fields::from_iter([("text".to_owned(), text.into())]),
            ai: cx.caller.ai,
            through: cx.caller.through.clone(),
            ..Draft::default()
        };
        let mut sender = Sender::new(cx);
        let sent = sender.send(draft).await?;
        return Ok(sender.out.reply(sent.reply()));
    };
    let head = head(cx, message)?;
    let Some(text) = text.strip_prefix(&head) else {
        return Err(wrong(
            "has something changed above the text, which cannot change",
        ));
    };
    // The one line end that export added.
    if text.trim_end() == message.text("text") {
        return Ok(Outcome::default());
    }
    act::edit(cx, message, text).await
}

const FILES: &str = "files";

fn thing(path: String, what: What, message: &Record) -> Thing {
    let from = message.fields.get("from").cloned();
    Thing {
        path,
        what,
        bytes: None,
        changed: message.number("at"),
        facts: Fields::from_iter(from.map(|from| ("from".to_owned(), from))),
    }
}

/// What was sent from a device: `files/{message}/{name}`.
pub async fn list(cx: &Cx, at: &str, after: Option<&str>, limit: usize) -> Result<Vec<Thing>> {
    let with_files = |from: i64| {
        Query::of("message", limit)
            .only("filed", Is::AtLeast, from)
            .only("blobs", Is::There, ())
            .up("filed")
    };
    if at.is_empty() {
        let mut one = with_files(0);
        one.limit = 1;
        let any = cx.records(&one).await?;
        let folder = any
            .first()
            .map(|first| thing(FILES.into(), What::Folder, first));
        return Ok(folder
            .filter(|_| after.is_none() && limit > 0)
            .into_iter()
            .collect());
    }
    if at == FILES {
        let mut from = 0;
        if let Some(id) = after.and_then(|a| a.strip_prefix("files/")) {
            let last = cx.record("message", id).await?;
            from = last.number("n").unwrap_or_default() + 1;
        }
        let found = cx.records(&with_files(from)).await?;
        let folder = |m: &Record| thing(format!("{FILES}/{}", m.id), What::Folder, m);
        return Ok(found.iter().map(folder).collect());
    }
    let id = at.strip_prefix("files/").filter(|id| !id.contains('/'));
    let message = cx.find("message", id.unwrap_or_default()).await?;
    let message = message.filter(|m| m.fields.contains_key("blobs"));
    let message = message.ok_or_else(|| Error::not_found(at))?;
    let about = message.fields.get("attached").and_then(Value::as_array);
    let mut all = Vec::new();
    for one in about.into_iter().flatten() {
        let name = one["name"].as_str().unwrap_or_default();
        let mut file = thing(format!("{at}/{name}"), What::File, &message);
        file.bytes = one["bytes"].as_u64();
        all.push(file);
    }
    let skip = match after {
        Some(after) => all
            .iter()
            .position(|t| t.path == after)
            .map_or(all.len(), |i| i + 1),
        None => 0,
    };
    Ok(all.into_iter().skip(skip).take(limit).collect())
}

pub async fn read(cx: &Cx, at: &str) -> Result<Body> {
    let missing = || Error::not_found(at);
    let path = at.strip_prefix("files/").and_then(|p| p.split_once('/'));
    let (id, name) = path.ok_or_else(missing)?;
    let message = cx.find("message", id).await?.ok_or_else(missing)?;
    let place = attached_names(&message).iter().position(|n| n == name);
    let blobs = message.texts("blobs");
    let blob = place.and_then(|i| blobs.get(i)).ok_or_else(missing)?;
    cx.open_blob(blob).await
}
