//! The contract, and what is particular to calendars.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_example_calendar::Calendars;
use std::sync::Arc;

const HOUR: i64 = 3_600_000;
const NOON: i64 = 1_798_113_600_000;

async fn calendar() -> Rig {
    Rig::create(Arc::new(Calendars), "example_calendar", Value::Null)
        .await
        .unwrap()
}

fn event(title: &str, start: i64) -> Value {
    json!({ "title": title, "start": start, "end": start + HOUR })
}

fn sample() -> Sample {
    let awkward = "Tea; coffee, \\ cake\nand a very long title with ünïcode that has to be folded over more than one line 🎂";
    let steps = vec![
        (
            "add",
            json!({ "title": awkward, "start": NOON, "end": NOON + HOUR, "place": "Kitchen: upstairs" }),
        ),
        ("move", json!({ "start": NOON + HOUR })),
        ("star", Value::Null),
        ("star", Value::Null),
        ("add", event("Standup", NOON)),
        ("remove", Value::Null),
    ];
    Sample {
        kind: "example_calendar",
        create: Value::Null,
        steps,
    }
}

#[tokio::test]
async fn keeps_the_contract() {
    let found = problems(Arc::new(Calendars), vec![sample()]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn lives_on_the_real_core() {
    let found = nbk_tree_test::problems(Arc::new(Calendars), vec![sample()]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn reading_is_not_writing() {
    let rig = calendar().await;
    let refused = rig
        .act(Level::Read, "add", None, event("Standup", NOON))
        .await;
    assert_eq!(
        refused,
        Err(Error::NoAccess {
            needs: Level::Write
        })
    );
}

#[tokio::test]
async fn moving_keeps_the_length_and_says_so() {
    let rig = calendar().await;
    let id = rig
        .act(Level::Write, "add", None, event("Standup", NOON))
        .await
        .unwrap()["id"]
        .clone();
    rig.act(
        Level::Write,
        "move",
        id.as_str(),
        json!({ "start": NOON + HOUR }),
    )
    .await
    .unwrap();
    assert_eq!(rig.records("event")[0].number("end"), Some(NOON + 2 * HOUR));
    assert_eq!(
        rig.activity(),
        [
            "added Standup".to_owned(),
            format!("moved Standup to {}", NOON + HOUR)
        ]
    );
}

#[tokio::test]
async fn an_offline_edit_gets_the_same_checks() {
    let rig = calendar().await;
    let id = rig
        .act(Level::Write, "add", None, event("Standup", NOON))
        .await
        .unwrap()["id"]
        .clone();
    let before = rig.records("event");
    let mut patch = before[0].clone();
    patch.fields = json!({ "end": NOON - HOUR }).as_object().unwrap().clone();
    assert_eq!(id, patch.id);
    assert_eq!(
        rig.from_device(Change::Patch(patch)).await,
        Err(Error::bad_input("end", "is before the start"))
    );
    assert_eq!(rig.records("event"), before);
}

#[tokio::test]
async fn reminds_once() {
    let rig = calendar().await;
    rig.act(
        Level::Write,
        "add",
        None,
        event("Standup", rig.now() + 5 * 60_000),
    )
    .await
    .unwrap();
    for _ in 0..10 {
        rig.run("remind").await.unwrap();
        rig.wait(60_000);
    }
    let told = (To::Everyone, "Standup starts soon".to_owned());
    assert_eq!(rig.notices(), [told]);
}

#[tokio::test]
async fn a_star_is_only_yours() {
    let rig = calendar().await;
    let added = rig.act(Level::Write, "add", None, event("Standup", NOON));
    let id = added.await.unwrap()["id"].clone();
    let star = |user| rig.act_as(user, Level::Read, "star", id.as_str(), Value::Null);
    star("lee").await.unwrap();
    let sees = async |user| {
        let cx = rig.cx(user, Level::Read);
        cx.all(Query::of("star", 0)).await.unwrap().len()
    };
    assert_eq!((sees("lee").await, sees("sam").await), (1, 0));
    star("lee").await.unwrap();
    assert_eq!(sees("lee").await, 0);
    assert_eq!(rig.activity(), ["added Standup"]);
}

#[tokio::test]
async fn refuses_a_file_it_would_damage() {
    let rig = calendar().await;
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART:20261224T120000Z\r\nRRULE:FREQ=DAILY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let file = File {
        name: "daily.ics".into(),
        bytes: text.into(),
    };
    let refused = Calendars
        .import(&rig.cx("sam", Level::Write), &file, None)
        .await;
    assert_eq!(
        refused,
        Err(Error::bad_input(
            "file",
            "uses RRULE, which this example does not keep"
        ))
    );
}

#[tokio::test]
async fn opening_is_logged_without_the_driver() {
    let rig = calendar().await;
    let id = rig
        .act(Level::Write, "add", None, event("Standup", NOON))
        .await
        .unwrap()["id"]
        .clone();
    rig.open("lee", "event", id.as_str().unwrap()).unwrap();
    assert_eq!(rig.opened(), ["lee opened event id000000"]);
}

#[tokio::test]
async fn refuses_text_a_file_cannot_hold() {
    let rig = calendar().await;
    let refused = rig
        .act(Level::Write, "add", None, event("Standup\r", NOON))
        .await;
    assert_eq!(
        refused,
        Err(Error::bad_input("title", "has invisible characters in it"))
    );
}
