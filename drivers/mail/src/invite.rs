//! Invitations to events.

use crate::Mail;
use crate::address;
use crate::send::{self, Extra};
use crate::work::Work;
use nbk_driver::*;
use nbk_formats::component::{Component, Components, Property};
use nbk_formats::ics::{self, When};
use nbk_formats::mail::Mail as Letter;

fn odd(why: &str) -> Error {
    Error::bad_input("invite", why)
}

/// The event an invitation is about, and what the sender wants: `REQUEST`,
/// `CANCEL`, `REPLY`.
fn event(all: &Components) -> Option<(String, &Component)> {
    let whole = all.components.iter().find(|c| c.name == "VCALENDAR")?;
    let method = whole.text("METHOD").unwrap_or_else(|| "PUBLISH".into());
    let event = whole.inside("VEVENT").next()?;
    Some((method.to_uppercase(), event))
}

/// Reads the invitation a message came with.
async fn of(mail: &Mail, letter: &Letter, raw: &[u8]) -> Result<Option<Components>> {
    let part = letter.parts.iter().find(|p| p.media == "text/calendar");
    let part = part.or_else(|| {
        let mut all = letter.parts.iter();
        all.find(|p| p.media == "application/ics")
    });
    let Some(part) = part else {
        return Ok(None);
    };
    let bytes = mail.reader.part(raw, part.index).await?;
    mail.reader.calendar(bytes).await
}

fn time(event: &Component, name: &str) -> Value {
    let when = event.get(name).and_then(|p| p.when().ok());
    match when {
        Some(When::Utc(at)) => json!({ "at": at.as_millisecond() }),
        Some(When::Day(day)) => json!({ "day": day.to_string() }),
        Some(When::Floating(at)) => json!({ "clock": at.to_string() }),
        Some(When::Zoned { at, zone }) => json!({ "clock": at.to_string(), "zone": zone }),
        None => Value::Null,
    }
}

fn mailto(text: &str) -> &str {
    let start = text.get(..7).unwrap_or_default();
    match start.eq_ignore_ascii_case("mailto:") {
        true => &text[7..],
        false => text,
    }
}

/// What a screen shows of the invitation in a message.
pub(crate) async fn shown(mail: &Mail, letter: &Letter, raw: &[u8]) -> Result<Value> {
    let Some(all) = of(mail, letter, raw).await? else {
        return Ok(Value::Null);
    };
    let Some((method, event)) = event(&all) else {
        return Ok(Value::Null);
    };
    let person = |p: &Property| {
        json!({
            "address": mailto(&p.value),
            "name": p.param("CN"),
            "says": p.param("PARTSTAT"),
        })
    };
    Ok(json!({
        "method": method,
        "uid": event.text("UID"),
        "title": event.text("SUMMARY"),
        "place": event.text("LOCATION"),
        "text": event.text("DESCRIPTION"),
        "start": time(event, "DTSTART"),
        "end": time(event, "DTEND"),
        "repeats": event.text("RRULE"),
        "from": event.get("ORGANIZER").map(person),
        "who": event.all("ATTENDEE").take(100).map(person).collect::<Vec<_>>(),
    }))
}

/// Checks a calendar file that somebody wants to send, and says what it is for.
pub(crate) async fn to_send(mail: &Mail, bytes: Vec<u8>) -> Result<(String, Vec<u8>)> {
    let read = mail.reader.calendar(bytes.clone()).await?;
    let read = read.ok_or_else(|| odd("is not a calendar file"))?;
    let (method, _) = event(&read).ok_or_else(|| odd("has no event in it"))?;
    let plain = method.chars().all(|c| c.is_ascii_uppercase());
    match plain {
        true => Ok((method, bytes)),
        false => Err(odd("does not say what it is for")),
    }
}

/// Answers an invitation, by mail to whoever sent it.
pub(crate) async fn answer(
    mail: &Mail,
    work: &mut Work<'_>,
    message: &Record,
    input: &Fields,
) -> Result<()> {
    let text = |field: &str| input.get(field).and_then(Value::as_str).unwrap_or_default();
    let raw = message.text("raw");
    if raw.is_empty() {
        return Err(odd("is not here yet"));
    }
    let raw = work.cx.blob(raw).await?;
    let letter = mail.reader.mail(&raw).await?.unwrap_or_default();
    let all = of(mail, &letter, &raw).await?;
    let found = all.as_ref().and_then(event);
    let (_, event) = found.ok_or_else(|| odd("is not in this message"))?;
    let organizer = event
        .get("ORGANIZER")
        .ok_or_else(|| odd("does not say who sent it"))?;
    let to = mailto(&organizer.value).to_owned();

    let identities = work.all(Query::of("identity", 0)).await?;
    let account = crate::sync::account(work.cx).await?;
    let own: Vec<_> = account
        .iter()
        .chain(&identities)
        .map(|a| a.text("address").to_lowercase())
        .collect();
    // As whoever was invited, which can be any address of this inbox.
    let invited = event
        .all("ATTENDEE")
        .map(|p| mailto(&p.value).to_lowercase());
    let me = invited.into_iter().find(|a| own.contains(a));
    let me = me.or_else(|| own.first().cloned());
    let me = me.ok_or_else(|| Error::bad_input("from", "no address is connected yet"))?;

    let (says, word) = match text("answer") {
        "yes" => ("ACCEPTED", "Accepted"),
        "maybe" => ("TENTATIVE", "Maybe"),
        _ => ("DECLINED", "Declined"),
    };
    let title = event.text("SUMMARY").unwrap_or_else(|| "(no title)".into());
    let mut reply = Component::new("VEVENT");
    for name in [
        "UID",
        "RECURRENCE-ID",
        "SEQUENCE",
        "DTSTART",
        "DTEND",
        "SUMMARY",
    ] {
        reply.properties.extend(event.get(name).cloned());
    }
    reply.properties.push(organizer.clone());
    let mine = Property::new("ATTENDEE", format!("mailto:{me}")).with("PARTSTAT", says);
    reply.properties.push(mine);
    let now = jiff::Timestamp::from_millisecond(work.cx.now);
    let now = When::Utc(now.map_err(|e| Error::broken(e.to_string()))?);
    reply.properties.push(Property::of_when("DTSTAMP", &now));
    let mut whole = Component::new("VCALENDAR");
    whole.properties = vec![
        Property::new("VERSION", "2.0"),
        Property::new("PRODID", "-//node.black//mail//EN"),
        Property::new("METHOD", "REPLY"),
    ];
    whole.components.push(reply);

    let words = text("text");
    let it = Record::new("draft", "")
        .with("from", me)
        .with("to", json!([to]))
        .with("subject", format!("{word}: {title}"))
        .with("text", if words.is_empty() { word } else { words })
        .with("answers", message.id.as_str())
        .with("how", "reply");
    let extra = Extra {
        invite: Some(("REPLY".into(), ics::write(&[whole]).into_bytes())),
        ..Extra::default()
    };
    let out = send::queue(mail, work, &it, extra).await?;
    let line = format!(
        "answered_{}",
        match says {
            "ACCEPTED" => "yes",
            "TENTATIVE" => "maybe",
            _ => "no",
        }
    );
    let about = Record::new("message", &message.id).with("subject", title);
    work.say(&line, &about);
    work.out.reply = json!({ "id": out.id, "at": out.number("at") });
    Ok(())
}

/// The name of a sender, for a sentence.
pub(crate) fn name(message: &Record) -> String {
    match message.text("name") {
        "" => address::plain(message.text("from")),
        name => name.to_owned(),
    }
}
