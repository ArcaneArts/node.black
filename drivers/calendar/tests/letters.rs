//! Invitations for people elsewhere, on their way to an inbox.

use nbk_calendar::Calendars;
use nbk_driver::*;
use nbk_driver_test::Rig;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn a_letter_goes_out_from_the_address_of_an_inbox() {
    let rig = Rig::create(Arc::new(Calendars::default()), "calendar", Value::Null)
        .await
        .unwrap();
    rig.give("sam", Some(Level::Write));
    let act = |action: &'static str, on: Option<String>, input: Value| {
        let rig = &rig;
        async move {
            rig.act_as("sam", Level::Write, action, on.as_deref(), input)
                .await
        }
    };
    act(
        "add",
        None,
        json!({
            "title": "Regatta", "start": "2026-12-24T15:00", "end": "2026-12-24T16:00", "zone": "Europe/Amsterdam",
            "place": "Pier 4", "guests": ["pat@example.org", "Lee"],
        }),
    )
    .await
    .unwrap();
    let letter = rig.records("letter").pop().unwrap();
    let from = json!({ "address": "sam@example.org", "name": "Sam" });
    let mail = act("envelope", Some(letter.id.clone()), from)
        .await
        .unwrap();
    assert_eq!(mail["to"], json!(["pat@example.org"]));
    assert_eq!(mail["subject"], "Invitation: Regatta");
    assert_eq!(
        mail["text"],
        "Regatta\n\n2026-12-24 15:00, Europe/Amsterdam\n\nPier 4"
    );

    // Whoever gets it can answer, and does not learn the IDs of accounts here.
    let file = mail["file"].as_str().unwrap().replace("\r\n ", "");
    let organizer = file.lines().find(|l| l.starts_with("ORGANIZER")).unwrap();
    assert!(
        organizer.ends_with(":mailto:sam@example.org"),
        "{organizer}"
    );
    assert!(file.contains("METHOD:REQUEST") && file.contains("mailto:pat@example.org"));
    assert!(
        !file.to_lowercase().contains("nbk-user") && !file.contains("urn:nbk"),
        "{file}"
    );

    // It waits until the inbox says that it went out.
    assert_eq!(rig.records("letter").len(), 1);
    let wrong = act(
        "envelope",
        Some(letter.id.clone()),
        json!({ "address": "sam" }),
    )
    .await;
    assert!(wrong.is_err());
    act("sent", Some(letter.id), json!({})).await.unwrap();
    assert_eq!(rig.records("letter").len(), 0);
}
