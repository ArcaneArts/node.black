//! How long a large calendar takes on the real tree, with real storage.
//!
//! `cargo run --release -p nbk-calendar --example speed`

#[path = "../tests/real/stage.rs"]
#[allow(dead_code, reason = "the tests use the rest")]
mod stage;

use nbk_driver::{Value, json};
use stage::Stage;
use std::time::Instant;

/// One event of twenty repeats, and one of those has a changed time.
fn file(events: i64) -> String {
    let mut out = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    for i in 0..events {
        let day = jiff::civil::date(2026, 1, 1).checked_add(jiff::Span::new().days(i % 365));
        let day = day
            .map(|d| d.strftime("%Y%m%d").to_string())
            .unwrap_or_default();
        let hour = 8 + i % 10;
        let head = format!(
            "BEGIN:VEVENT\r\nUID:{i}@speed\r\nDTSTAMP:20260101T000000Z\r\nSUMMARY:Event {i}\r\nLOCATION:Room {}\r\n",
            i % 9
        );
        let at = |hour| {
            format!(
                "DTSTART;TZID=Europe/Amsterdam:{day}T{hour:02}0000\r\nDTEND;TZID=Europe/Amsterdam:{day}T{hour:02}4500\r\n"
            )
        };
        let rule = if i % 20 == 0 {
            "RRULE:FREQ=WEEKLY\r\n"
        } else {
            ""
        };
        out += &format!("{head}{}{rule}END:VEVENT\r\n", at(hour));
        if i % 20 == 0 {
            let which = format!("RECURRENCE-ID;TZID=Europe/Amsterdam:{day}T{hour:02}0000\r\n");
            out += &format!("{head}{}{which}END:VEVENT\r\n", at(hour + 2));
        }
    }
    out + "END:VCALENDAR\r\n"
}

#[tokio::main]
async fn main() {
    let events = 20_000;
    let stage = Stage::new().await;
    let at = stage.calendar("Large").await;
    let text = file(events);
    let size = text.len() / 1000;
    let start = Instant::now();
    stage.take_in(&at, &text).await;
    println!("Take in {events} events, {size} KB: {:?}", start.elapsed());

    for (name, from, to) in [
        ("a day", "2026-06-15", "2026-06-16"),
        ("a week", "2026-06-15", "2026-06-22"),
        ("a month", "2026-06-01", "2026-07-01"),
        ("a year", "2026-01-01", "2027-01-01"),
        ("a week in 2040", "2040-06-11", "2040-06-18"),
    ] {
        let input = json!({ "from": from, "to": to, "zone": "Europe/Amsterdam" });
        report(&stage, &at, name, None, "look", &input).await;
    }
    let made = json!({ "title": "One more", "start": "2026-06-16T09:00", "zone": "Europe/Amsterdam", "repeats": "every week" });
    let id = stage.act(&at, "add", None, made).await["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let input = json!({ "key": "20260623", "title": "Changed" });
    report(&stage, &at, "changing one", Some(&id), "change", &input).await;
    let start = Instant::now();
    let whole = stage
        .ok("read", json!({ "ref": format!("{at}/calendar.ics") }))
        .await;
    let long = whole["text"].as_str().map_or(0, str::len) / 1000;
    println!(
        "The whole calendar as a file, {long} KB: {:?}",
        start.elapsed()
    );
}

async fn report(
    stage: &Stage,
    at: &str,
    name: &str,
    on: Option<&str>,
    action: &str,
    input: &Value,
) {
    let (mut times, mut found) = (Vec::new(), 0);
    for _ in 0..7 {
        let start = Instant::now();
        let seen = stage.act(at, action, on, input.clone()).await;
        times.push(start.elapsed());
        found = seen["events"].as_array().map_or(0, Vec::len);
    }
    times.sort();
    println!(
        "{action}, {name}: {found} events, {:?} (middle of 7), {:?} (fastest)",
        times[3], times[0]
    );
}
