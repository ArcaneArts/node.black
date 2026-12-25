//! English in and out: "lunch with Dana friday 12:30 at the harbor" becomes an
//! event, and a rule becomes "Every 2 weeks on Monday".
//!
//! It never guesses quietly. What it took each word for goes back with the
//! answer, so a screen can show it while somebody types.

mod describe;
mod read;

pub use describe::describe;
pub use read::{Understood, repeats, understood};

use crate::acts::{Input, add};
use crate::book::Book;
use crate::days;
use nbk_driver::*;

async fn read_text(book: &Book<'_>, given: &Fields) -> Result<Understood> {
    let input = Input(given);
    let text = input
        .text("text")
        .ok_or_else(|| Error::bad_input("text", "is required"))?;
    if text.chars().count() > 2000 {
        return Err(Error::bad_input("text", "is too long for one event"));
    }
    let zone = book.zone(input.text("zone")).await?;
    let whole = input.text("clock") == Some("24");
    understood(text, zone.clock(book.cx.now), &zone, book.zones, whole)
}

/// Says what a sentence would become.
pub async fn understand(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let found = read_text(book, given).await?;
    let viewer = book.zone(Input(given).text("zone")).await?;
    let mut out = found.timing.show(&viewer);
    out.insert("title".into(), found.title.clone().into());
    for (field, value) in [("place", &found.place), ("url", &found.url)] {
        out.extend(value.clone().map(|v| (field.to_owned(), v.into())));
    }
    if let Some(rule) = &found.rule {
        out.insert("repeats".into(), rule.to_string().into());
        out.insert(
            "rule_words".into(),
            describe(rule, found.timing.start(), &found.timing.zone()).into(),
        );
    }
    if !found.before.is_empty() {
        out.insert("before".into(), found.before.clone().into());
    }
    // Only names. Whoever types decides whether they are invited.
    let mut people = Vec::new();
    for name in &found.people {
        let user = match crate::tell::who(book.cx, name).await {
            Ok(guest) => guest.user,
            Err(_) => None,
        };
        people.push(json!({ "text": name, "user": user }));
    }
    out.insert("people".into(), people.into());
    out.insert("guests".into(), found.guests.clone().into());
    let parts = found
        .parts
        .iter()
        .map(|p| json!({ "what": p.what, "text": p.text, "from": p.from, "to": p.to }));
    out.insert("parts".into(), parts.collect());
    Ok(Outcome::default().reply(out.into()))
}

/// Adds what a sentence says. Only full addresses are invited, since a first
/// name in a title is not a wish to write to somebody.
pub async fn quick_add(book: &Book<'_>, given: &Fields) -> Result<Outcome> {
    let found = read_text(book, given).await?;
    let mut form = Fields::new();
    let mut stored = Fields::new();
    found.timing.write(&mut stored);
    let text = |field: &str| stored.get(field).and_then(Value::as_str).map(str::to_owned);
    let days = found.timing.is_days();
    form.insert("title".into(), found.title.clone().into());
    form.insert(
        "start".into(),
        text(if days { "start" } else { "from" }).into(),
    );
    form.insert("end".into(), text(if days { "end" } else { "to" }).into());
    for (field, value) in [
        ("zone", text("zone")),
        ("place", found.place.clone()),
        ("url", found.url.clone()),
        ("repeats", found.rule.as_ref().map(ToString::to_string)),
    ] {
        form.extend(value.map(|v| (field.to_owned(), v.into())));
    }
    form.insert("guests".into(), found.guests.clone().into());
    if !found.before.is_empty() {
        form.insert("before".into(), found.before.clone().into());
    }
    let mut out = add(book, &form).await?;
    let understood = understand(book, given).await?;
    out.reply["understood"] = understood.reply;
    Ok(out)
}

pub(crate) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub(crate) const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// `1st`, `22nd`, `13th`.
pub(crate) fn nth(n: i64) -> String {
    let end = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

pub(crate) fn weekday_of(date: jiff::civil::Date) -> u8 {
    days::weekday(days::number(date))
}
