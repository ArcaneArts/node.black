//! A letter, ready for the inbox it goes out from.
//!
//! The calendar knows people by their account. Somebody elsewhere can only
//! answer a mail address, so the letter gets the address of that inbox.

use crate::acts::Input;
use nbk_driver::*;
use nbk_formats::component::{Component, Property};
use nbk_formats::ics;
use serde_json::json;

/// What to send, and to whom. Nothing changes, since only the inbox knows
/// whether it went out.
pub async fn envelope(cx: &Cx, letter: &Record, given: &Fields) -> Result<Outcome> {
    let input = Input(given);
    let address = input.text("address").unwrap_or_default().trim();
    if !address.contains('@') || address.contains(char::is_whitespace) {
        return Err(Error::bad_input("address", "has to be a mail address"));
    }
    let mut file = ics::read(&cx.blob(letter.text("file")).await?)?;
    let by = format!("urn:nbk:user:{}", letter.text("by"));
    let mut text = String::new();
    for event in file.components.iter_mut().flat_map(|c| &mut c.components) {
        for person in &mut event.properties {
            if !matches!(person.name.as_str(), "ORGANIZER" | "ATTENDEE") {
                continue;
            }
            let own = person.param("X-NBK-USER") == Some(letter.text("by")) || person.value == by;
            person.params.retain(|param| param.name != "X-NBK-USER");
            // Answers go to whoever invites, so that is the inbox. A guest was
            // asked at an address, and answers with that one.
            if !own || (person.name == "ATTENDEE" && person.value != by) {
                continue;
            }
            person.value = format!("mailto:{address}");
            if let (Some(name), None) = (input.text("name"), person.param("CN")) {
                *person = person.clone().with("CN", name);
            }
        }
        // Others here have no address, and their ID is nobody's business.
        let hidden = |p: &Property| p.value.starts_with("urn:nbk:user:");
        event.properties.retain(|property| !hidden(property));
        if event.name == "VEVENT" && text.is_empty() {
            text = words(event);
        }
    }
    Ok(Outcome {
        reply: json!({
            "to": letter.texts("to"),
            "subject": letter.text("title"),
            "text": text,
            "file": ics::write(&file.components),
        }),
        ..Outcome::default()
    })
}

/// For a mail program that does not know what a calendar file is.
fn words(event: &Component) -> String {
    let when = event.get("DTSTART").map(clock);
    let all = [event.text("SUMMARY"), when, event.text("LOCATION")];
    let all: Vec<_> = all
        .into_iter()
        .flatten()
        .filter(|line| !line.is_empty())
        .collect();
    all.join("\n\n")
}

/// `2026-12-24 15:00, Europe/Amsterdam`, which nobody reads as another day.
fn clock(at: &Property) -> String {
    let digit = |from: usize, to: usize| at.value.get(from..to).unwrap_or_default();
    let mut out = format!("{}-{}-{}", digit(0, 4), digit(4, 6), digit(6, 8));
    if at.value.contains('T') {
        out += &format!(" {}:{}", digit(9, 11), digit(11, 13));
        match at.param("TZID") {
            Some(zone) => out += &format!(", {zone}"),
            None if at.value.ends_with('Z') => out += ", UTC",
            None => {}
        }
    }
    out
}
