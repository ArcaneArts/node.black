//! How long a large calendar takes, on the stand-in core, which keeps
//! everything in memory and looks at every record for each question.
//!
//! `cargo run --release -p nbk-calendar --example speed`

use nbk_calendar::Calendars;
use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;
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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let events = 20_000;
    let rig = Rig::create(Arc::new(Calendars::default()), "calendar", Value::Null).await?;
    let cx = rig.cx("sam", Level::Admin);
    let bytes = file(events).into_bytes();
    let size = bytes.len();
    let start = Instant::now();
    let given = File {
        name: "all.ics".into(),
        bytes,
    };
    let out = Calendars::default().import(&cx, &given, None).await?;
    println!(
        "Take in {events} events, {size} bytes: {:?}",
        start.elapsed()
    );
    rig.save_for_test(&cx, out).await?;

    for (name, from, to) in [
        ("a day", "2026-06-15", "2026-06-16"),
        ("a week", "2026-06-15", "2026-06-22"),
        ("a month", "2026-06-01", "2026-07-01"),
        ("a year", "2026-01-01", "2027-01-01"),
        ("a week in 2040", "2040-06-11", "2040-06-18"),
    ] {
        let input = json!({ "from": from, "to": to, "zone": "Europe/Amsterdam", "limit": 100_000 });
        let mut times = Vec::new();
        let mut found = 0;
        for _ in 0..5 {
            let start = Instant::now();
            let seen = rig.act(Level::Read, "look", None, input.clone()).await?;
            times.push(start.elapsed());
            found = seen["events"].as_array().map_or(0, Vec::len);
        }
        times.sort();
        println!(
            "Look at {name}: {found} events, {:?} (middle of 5), {:?} (fastest)",
            times[2], times[0]
        );
    }
    Ok(())
}
