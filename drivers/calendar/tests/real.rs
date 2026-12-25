//! The calendar on the real tree, with real storage.

mod stage;

use nbk_driver::{Value, json};
use stage::Stage;

#[tokio::test(flavor = "multi_thread")]
async fn on_the_real_tree() {
    let stage = Stage::new().await;
    let at = stage.calendar("Work").await;
    let weekly = json!({
        "title": "Standup", "start": "2026-12-22T09:00", "end": "PT15M", "zone": "Europe/Amsterdam",
        "repeats": "every week", "place": "Upstairs",
    });
    let id = stage.act(&at, "add", None, weekly).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    stage
        .act(
            &at,
            "change",
            Some(&id),
            json!({ "key": "20261229", "title": "Year in review" }),
        )
        .await;
    stage
        .act(
            &at,
            "move",
            Some(&id),
            json!({ "key": "20270105", "start": "2027-02-02T15:00" }),
        )
        .await;
    let later = json!({ "key": "20270119", "which": "later", "start": "2027-01-20T10:00" });
    stage.act(&at, "move", Some(&id), later).await;
    stage
        .act(
            &at,
            "remove",
            Some(&id),
            json!({ "key": "20270112", "which": "one" }),
        )
        .await;
    let private = json!({ "title": "Interview", "start": "2026-12-23T12:00", "zone": "Europe/Amsterdam", "private": true });
    stage.act(&at, "add", None, private).await;
    let all = [
        "2026-12-22T09:00 Standup",
        "2026-12-23T12:00 Interview",
        "2026-12-29T09:00 Year in review",
        "2027-01-20T10:00 Standup",
        "2027-01-27T10:00 Standup",
        "2027-02-02T15:00 Standup",
    ];
    assert_eq!(stage.seen(&at, "2026-12-21", "2027-02-03").await, all);
    // One that was moved here from a month before.
    assert_eq!(
        stage.seen(&at, "2027-02-02", "2027-02-03").await,
        ["2027-02-02T15:00 Standup"]
    );

    // The same after a restart, and as one file in another calendar.
    let stage = stage.again();
    assert_eq!(stage.seen(&at, "2026-12-21", "2027-02-03").await, all);
    let whole = stage
        .ok("read", json!({ "ref": format!("{at}/calendar.ics") }))
        .await;
    let text = whole["text"].as_str().unwrap();
    let copy = stage.calendar("Copy").await;
    let taken = stage.take_in(&copy, text).await;
    assert_eq!(taken["left_out"], json!([]), "{text}");
    assert_eq!(stage.seen(&copy, "2026-12-21", "2027-02-03").await, all);
    assert!(stage.trouble().is_empty(), "{:?}", stage.trouble());
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_things_say_what_is_wrong() {
    let stage = Stage::new().await;
    let at = stage.calendar("Work").await;
    for (input, word) in [
        (json!({ "title": "x" }), "start"),
        (json!({ "title": " ", "start": "2026-12-24" }), "title"),
        (
            json!({ "title": "x", "start": "tomorrow" }),
            "2026-12-24T09:30",
        ),
        (
            json!({ "title": "x", "start": "2026-12-24", "repeats": "now and then" }),
            "every 2 weeks",
        ),
        (
            json!({ "title": "x", "start": "2026-12-24", "color": "mauve" }),
            "color",
        ),
        (
            json!({ "title": "x", "start": "2026-12-24", "guests": ["Nobody Here"] }),
            "mail address",
        ),
    ] {
        let Err(e) = stage.try_act(&at, "add", None, input.clone()).await else {
            panic!("{input} was accepted")
        };
        assert!(e.to_string().contains(word), "{input}: {e}");
    }
    assert!(stage.seen(&at, "2026-01-01", "2028-01-01").await.is_empty());
    assert_eq!(
        stage
            .act(
                &at,
                "look",
                None,
                json!({ "from": "2026-01-01", "to": "2027-01-01" })
            )
            .await["more"],
        Value::Bool(false)
    );
}
