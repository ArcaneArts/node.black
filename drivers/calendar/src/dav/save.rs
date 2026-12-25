//! Events as files with a name and a version, as CalDAV wants them.

use super::place::to_id;
use crate::acts::{Input, finish};
use crate::book::Book;
use crate::edit::Which;
use crate::ics::{self, Sheet, own_uid};
use crate::series::difference;
use crate::take::reread;
use crate::whole::Whole;
use nbk_driver::*;
use nbk_formats::component::Components;

/// Which version of an event this is. The same event gives the same text, so
/// this changes when anything in it does.
pub fn version(sheet: &Sheet) -> String {
    let text = ics::write(sheet, None);
    let hash = |start: u64| {
        text.bytes().fold(start, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    format!(
        "\"{:016x}{:016x}\"",
        hash(0xcbf2_9ce4_8422_2325),
        hash(0x6c62_272e_07bb_0142)
    )
}

/// Whether a list in `If-Match` or `If-None-Match` has a version in it.
pub fn names(list: &str, version: &str) -> bool {
    let plain = |one: &str| one.trim().trim_start_matches("W/").to_owned();
    list.trim() == "*" || list.split(',').any(|one| plain(one) == version)
}

/// The event with a name, if there is one.
async fn find(book: &Book<'_>, name: &str) -> Result<Option<Record>> {
    // Our own IDs are names as they are.
    if let Some(event) = book.cx.find("event", name).await? {
        return Ok(Some(event));
    }
    book.cx.find("event", &to_id(name)).await
}

/// The event with a name, as a file has it.
pub async fn sheet(book: &Book<'_>, name: &str) -> Result<(String, Sheet)> {
    let event = find(book, name)
        .await?
        .ok_or_else(|| Error::not_found("this event"))?;
    let whole = Whole::of(book, &event).await?;
    let at = whole.series.parts.iter().position(|p| p.id == event.id);
    let at = at.ok_or_else(|| Error::not_found("this event"))?;
    Ok((event.id, whole.sheet(at)))
}

fn changed() -> Error {
    Error::Conflict {
        what: "this event".into(),
    }
}

/// Saves a file under a name, if nobody was there first.
pub async fn save(book: &Book<'_>, given: &Fields, file: &Components) -> Result<Outcome> {
    let (cx, input) = (book.cx, Input(given));
    let name = input
        .text("name")
        .ok_or_else(|| Error::bad_input("name", "is required"))?;
    let found = ics::read(file, book.zones)?;
    let [new] = found.sheets.as_slice() else {
        let why = found.left_out.first().cloned();
        return Err(Error::bad_input(
            "text",
            why.unwrap_or_else(|| "should have one event in it".into()),
        ));
    };
    let Some(event) = find(book, name).await? else {
        if input.text("if_match").is_some() {
            return Err(changed());
        }
        let same = cx
            .records(&Query::of("event", 1).only("uid", Is::Equal, new.uid.clone()))
            .await?;
        if !same.is_empty() {
            return Err(Error::bad_input(
                "uid",
                "is an event that is here already, under another name",
            ));
        }
        let id = to_id(name);
        if id.len() > 200 {
            return Err(Error::bad_input("name", "is too long"));
        }
        let mut whole = Whole::new(new, &id, cx);
        crate::acts::stamp(&mut whole, &[], cx.now);
        let one = whole.series.target(None)?;
        let out = Outcome {
            changes: difference(&[], &whole.records()),
            ..Outcome::default()
        };
        return Ok(
            crate::acts::say(out, "added", &whole, &one).reply(json!({ "id": id, "new": true }))
        );
    };
    let mut whole = Whole::of(book, &event).await?;
    let old = whole.clone();
    let at = whole
        .series
        .parts
        .iter()
        .position(|p| p.id == event.id)
        .unwrap_or(0);
    let before = whole.sheet(at);
    if input
        .text("if_none_match")
        .is_some_and(|list| names(list, &version(&before)))
        || input
            .text("if_match")
            .is_some_and(|list| !names(list, &version(&before)))
    {
        return Err(changed());
    }
    let ours = own_uid(&event.id, &cx.node.id);
    let uid = Some(event.text("uid"))
        .filter(|u| !u.is_empty())
        .unwrap_or(&ours);
    if new.uid != uid {
        return Err(Error::bad_input(
            "uid",
            "belongs to another event than the one with this name",
        ));
    }
    whole.absorb(at, &reread(book, &before)?, new, |sheet| {
        reread(book, sheet)
    })?;
    let one = old
        .series
        .first()
        .ok_or_else(|| Error::not_found("this event"))?;
    // The program that sent this writes to addresses itself.
    let out = finish(cx, old, whole, Which::All, &one, false).await?;
    Ok(out.reply(json!({ "id": event.id, "new": false })))
}

/// Removes a file. For a series that was changed from some day on, only that
/// part, since every other program sees it as an event of its own.
pub async fn remove(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let name = input
        .text("name")
        .ok_or_else(|| Error::bad_input("name", "is required"))?;
    let event = find(book, name)
        .await?
        .ok_or_else(|| Error::not_found("this event"))?;
    let mut whole = Whole::of(book, &event).await?;
    let old = whole.clone();
    let at = whole
        .series
        .parts
        .iter()
        .position(|p| p.id == event.id)
        .unwrap_or(0);
    if input
        .text("if_match")
        .is_some_and(|list| !names(list, &version(&whole.sheet(at))))
    {
        return Err(changed());
    }
    let one = old
        .series
        .first()
        .ok_or_else(|| Error::not_found("this event"))?;
    whole.remove_part(at);
    finish(book.cx, old, whole, Which::All, &one, false).await
}
