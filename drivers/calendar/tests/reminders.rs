//! What a device can know about reminders before they come.

use nbk_calendar::Calendars;
use nbk_driver::*;
use nbk_driver_test::Rig;
use serde_json::json;
use std::sync::Arc;

const MINUTE: i64 = 60_000;

async fn calendar() -> Rig {
    let rig = Rig::create(Arc::new(Calendars::default()), "calendar", Value::Null)
        .await
        .unwrap();
    rig.give("sam", Some(Level::Admin));
    rig.give("lee", Some(Level::Read));
    rig
}

async fn act(rig: &Rig, user: &str, action: &str, on: Option<&str>, input: Value) -> Value {
    let level = if user == "sam" {
        Level::Admin
    } else {
        Level::Read
    };
    rig.act_as(user, level, action, on, input).await.unwrap()
}

/// Title, minutes from now, and ID.
async fn ahead(rig: &Rig, user: &str, hours: i64) -> Vec<(String, i64, String)> {
    let at = |ms: i64| jiff::Timestamp::from_millisecond(ms).unwrap().to_string();
    let ask = json!({ "from": at(rig.now()), "to": at(rig.now() + hours * 60 * MINUTE) });
    let reply = act(rig, user, "reminders", None, ask).await;
    let all = reply["reminders"].as_array().unwrap().iter().map(|it| {
        (
            it["title"].as_str().unwrap().to_owned(),
            (it["at"].as_i64().unwrap() - rig.now()) / MINUTE,
            it["id"].as_str().unwrap().to_owned(),
        )
    });
    all.collect()
}

#[tokio::test]
async fn a_device_knows_what_comes_and_only_for_whoever_asks() {
    let rig = calendar().await;
    let start = |minutes: i64| {
        jiff::Timestamp::from_millisecond(rig.now() + minutes * MINUTE)
            .unwrap()
            .to_string()
    };
    let daily =
        json!({ "title": "Standup", "start": start(60), "repeats": "every day", "zone": "UTC" });
    let id = act(&rig, "sam", "add", None, daily).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let secret =
        json!({ "title": "Interview", "start": start(120), "private": true, "place": "Upstairs" });
    act(&rig, "sam", "add", None, secret).await;
    act(
        &rig,
        "lee",
        "remind_all",
        None,
        json!({ "before": [30, 5] }),
    )
    .await;

    let sam = ahead(&rig, "sam", 30).await;
    let shown: Vec<_> = sam
        .iter()
        .map(|(title, at, _)| (title.as_str(), *at))
        .collect();
    assert_eq!(
        shown,
        [
            ("Standup", 50),
            ("Interview", 110),
            ("Standup", 50 + 24 * 60)
        ]
    );
    // Lee sees nothing of the private one, and has two of their own for the other.
    let lee = ahead(&rig, "lee", 24).await;
    let shown: Vec<_> = lee
        .iter()
        .map(|(title, at, _)| (title.as_str(), *at))
        .collect();
    assert_eq!(shown, [("Standup", 30), ("Standup", 55)]);

    // Each has an ID of its own, which stays when the event moves.
    let mut ids: Vec<_> = sam.iter().chain(&lee).map(|(.., id)| id.clone()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 5);
    let first = sam[0].2.clone();
    let key = first.split(['_', '@']).nth(1).unwrap().to_owned();
    act(
        &rig,
        "sam",
        "move",
        Some(&id),
        json!({ "key": key, "which": "one", "start": start(90) }),
    )
    .await;
    let sam = ahead(&rig, "sam", 24).await;
    assert_eq!((sam[0].1, &sam[0].2), (80, &first));

    // What somebody said no to does not come.
    act(&rig, "lee", "answer", Some(&id), json!({ "answer": "no" })).await;
    assert!(ahead(&rig, "lee", 48).await.is_empty());
}

#[tokio::test]
async fn a_long_list_says_that_there_is_more() {
    let rig = calendar().await;
    let hourly = json!({ "title": "Drink", "start": "2027-01-01T00:00", "zone": "UTC", "repeats": "FREQ=HOURLY" });
    act(&rig, "sam", "add", None, hourly).await;
    let ask = json!({ "from": "2027-01-01", "to": "2027-01-08", "zone": "UTC" });
    let reply = act(&rig, "sam", "reminders", None, ask.clone()).await;
    assert_eq!(
        (reply["reminders"].as_array().unwrap().len(), &reply["more"]),
        (60, &json!(true))
    );
    let mut all = ask;
    all["limit"] = json!(1000);
    let reply = act(&rig, "sam", "reminders", None, all).await;
    assert_eq!(
        (reply["reminders"].as_array().unwrap().len(), &reply["more"]),
        (168, &json!(false))
    );
}
