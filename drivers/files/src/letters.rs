//! Mail and contacts that are files: one letter as a screen wants it, and the
//! names of what is in a letter or a mailbox.

use nbk_driver::{Fields, Thing, Value, What, json};
use nbk_formats::html::Clean;
use nbk_formats::mail::{Mail, Part, Person, Role};
use nbk_formats::mbox::Entry;

/// More hidden text than this is not the line that a mailbox shows before a
/// letter is opened.
const PREVIEW: usize = 250;

/// The name of a part, with its number in front so there are no two the same.
fn file_name(part: &Part) -> String {
    let index = part.index;
    match &part.name {
        Some(name) => format!("{index}-{name}"),
        None => format!("{index}-{}", kind_name(&part.media)),
    }
}

/// What to call something by its kind alone. Browsers go by the ending.
fn kind_name(media: &str) -> &'static str {
    match media {
        "image/png" => "picture.png",
        "image/jpeg" => "picture.jpg",
        "image/gif" => "picture.gif",
        "image/webp" => "picture.webp",
        "message/rfc822" => "letter.eml",
        "text/calendar" => "invitation.ics",
        "application/pdf" => "document.pdf",
        _ => "file",
    }
}

fn enclosed(mail: &Mail) -> impl Iterator<Item = &Part> {
    let wanted = |part: &&Part| matches!(part.role, Role::Attachment | Role::Inline);
    mail.parts.iter().filter(wanted)
}

/// The files that came with a letter.
pub(crate) fn parts(mail: &Mail) -> Vec<Thing> {
    let thing = |part: &Part| Thing {
        path: format!("parts/{}", file_name(part)),
        what: What::File,
        bytes: Some(part.bytes),
        changed: None,
        facts: Fields::new(),
    };
    enclosed(mail).map(thing).collect()
}

/// The part a path is about, what it is called, and what is left of the path.
pub(crate) fn part_at(path: &str) -> Option<(usize, &str, &str)> {
    let (one, rest) = first(path.strip_prefix("parts/")?)?;
    let (index, name) = one.split_once('-')?;
    Some((index.parse().ok()?, name, rest))
}

/// Where in a mailbox the letter a path is about begins, and what is left of
/// the path.
pub(crate) fn letter_at(path: &str) -> Option<(u64, &str)> {
    let (one, rest) = first(path.strip_prefix("mails/")?)?;
    Some((one.strip_suffix(".eml")?.parse().ok()?, rest))
}

/// The first name in a path, and the rest. A path cannot end with a slash.
fn first(path: &str) -> Option<(&str, &str)> {
    match path.split_once('/') {
        Some((_, "")) => None,
        Some(both) => Some(both),
        None => Some((path, "")),
    }
}

/// The letters in a mailbox, with what a list shows of each.
pub(crate) fn letters(found: &[Entry]) -> Vec<Thing> {
    let thing = |one: &Entry| {
        let who = one.head.from.first();
        let from = who.map(|p| p.name.as_ref().unwrap_or(&p.address));
        let facts = [("subject", json!(one.head.subject)), ("from", json!(from))];
        Thing {
            path: format!("mails/{}.eml", one.at),
            what: What::File,
            bytes: Some(one.length),
            changed: one.head.sent.map(|sent| sent.at),
            facts: facts
                .map(|(name, value)| (name.to_owned(), value))
                .into_iter()
                .collect(),
        }
    };
    found.iter().map(thing).collect()
}

/// One letter for a screen, with its page made safe.
pub(crate) fn letter(mail: &Mail, page: Option<&Clean>) -> Value {
    let people = |all: &[Person]| -> Vec<Value> {
        all.iter()
            .map(|p| json!({ "name": p.name, "address": p.address }))
            .collect()
    };
    let shown = |id: &str| page.is_some_and(|page| page.html.contains(&cid(id)));
    // What the page shows is not a file as well.
    let files = enclosed(mail).filter(|part| match part.role {
        Role::Inline => !part.content_id.as_deref().is_some_and(shown),
        _ => true,
    });
    let files = files.map(|part| {
        let name = file_name(part);
        let plain = name.split_once('-').map_or(&*name, |(_, name)| name);
        json!({ "path": format!("parts/{name}"), "name": plain, "bytes": part.bytes, "media": part.media })
    });
    let hidden = page.is_some_and(|page| {
        let letters = page.hidden.chars().filter(|c| c.is_alphanumeric());
        letters.take(PREVIEW).count() == PREVIEW
    });
    let outside = page.map_or(0, |page| page.outside.iter().filter(|p| !p.hidden).count());
    json!({
        "subject": mail.subject,
        "from": people(&mail.from),
        "to": people(&mail.to),
        "cc": people(&mail.cc),
        "at": mail.sent.map(|sent| sent.at),
        "text": mail.text,
        "html": page.map(|page| marked(page, mail)),
        "outside": outside,
        "hidden": hidden,
        "files": files.collect::<Vec<_>>(),
    })
}

fn cid(id: &str) -> String {
    let id = id.replace('&', "&amp;").replace('<', "&lt;");
    let id = id.replace('>', "&gt;").replace('"', "&quot;");
    format!("data-cid=\"{id}\"")
}

/// Puts in where the pictures are that came with it: `data-picture="parts/2-…"`.
/// The ones from outside stay marked, and those that only count readers lose
/// their mark.
fn marked(page: &Clean, mail: &Mail) -> String {
    let mut html = page.html.clone();
    for part in enclosed(mail) {
        if let Some(id) = &part.content_id {
            let (index, name) = (part.index, kind_name(&part.media));
            html = html.replace(&cid(id), &format!("data-picture=\"parts/{index}-{name}\""));
        }
    }
    for (n, _) in page.outside.iter().enumerate().filter(|(_, p)| p.hidden) {
        for mark in ["data-outside", "data-outside-background"] {
            html = html.replace(&format!("{mark}=\"{n}\""), "");
        }
    }
    html
}
