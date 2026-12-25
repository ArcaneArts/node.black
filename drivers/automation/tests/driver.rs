//! The driver by itself, on the test kit.

use nbk_automation::Automations;
use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;

fn start() -> Value {
    json!({ "when": "happens", "at": "node:mail", "what": "added", "record": "message",
            "only": [{ "what": "{start.subject}", "is": "has", "value": "boat" }] })
}

fn steps() -> Value {
    json!([
        { "id": "row", "title": "Add it to the bugs", "does": "call", "at": "node:bugs",
          "action": "add", "input": { "title": "{start.subject}" } },
        { "id": "pause", "does": "wait", "n": 2, "unit": "days" },
        { "id": "say", "title": "Tell Dana", "does": "tell", "who": "dana",
          "text": "Two days ago: {start.subject}" },
    ])
}

fn mail(id: &str, subject: &str, rounds: u32) -> Happening {
    Happening {
        number: 0,
        at: 0,
        node: "node:mail".into(),
        kind: "inbox".into(),
        places: vec!["node:mail".into()],
        what: Done::Added {
            record: Record::new("message", id).with("subject", subject),
        },
        user: None,
        rounds,
        through: None,
    }
}

async fn rig() -> Rig {
    let rig = Rig::create(Arc::new(Automations), "automation", Value::Null).await;
    let rig = rig.unwrap();
    rig.give("sam", Some(Level::Admin));
    rig.give("dana", Some(Level::Read));
    let all = json!({ "start": start(), "steps": steps(), "on": true });
    rig.act(Level::Write, "save", None, all).await.unwrap();
    rig
}

#[tokio::test]
async fn it_keeps_every_promise_a_driver_makes() {
    let sample = Sample {
        kind: "automation",
        create: Value::Null,
        steps: vec![
            ("save", json!({ "start": start(), "steps": steps() })),
            ("turn_on", json!({})),
            ("show", json!({})),
            ("try", json!({})),
            ("run", json!({})),
            ("turn_off", json!({})),
        ],
    };
    let found = problems(Arc::new(Automations), vec![sample]).await;
    // Runs are only made by a runner, so no sample can have one.
    let known = ["again", "stop"].map(|a| format!("automation: no sample uses action {a}"));
    let found: Vec<_> = found.into_iter().filter(|it| !known.contains(it)).collect();
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn it_waits_and_goes_on_without_doing_anything_twice() {
    let rig = rig().await;
    rig.happens(mail("m1", "My boat leaks", 0));
    rig.happens(mail("m2", "Lunch", 0));
    rig.run("hear").await.unwrap();
    rig.run("hear").await.unwrap();
    let runs = rig.records("run");
    assert_eq!(runs.len(), 1, "only the one about a boat, and once");
    assert_eq!(runs[0].text("because"), "node:mail#message/m1");

    let adds = |rig: &Rig| rig.errands().iter().filter(|it| it.op == "call").count();
    rig.run("work").await.unwrap();
    let run = &rig.records("run")[0];
    assert_eq!((adds(&rig), run.text("state")), (1, "waiting"));
    let log = &run.fields["log"];
    assert_eq!(log["row"]["state"], "done");
    assert_eq!(log["pause"]["state"], "waiting");
    // Nothing of the mail is written where everybody here can read it.
    assert!(!json!(run.fields).to_string().contains("leaks"), "{run:?}");

    rig.wake_until(rig.now() + 3 * 86_400_000).await.unwrap();
    let run = &rig.records("run")[0];
    assert_eq!((adds(&rig), run.text("state")), (1, "done"));
    assert_eq!(rig.told("dana"), ["Two days ago: My boat leaks"]);
}

#[tokio::test]
async fn what_goes_wrong_is_told_and_says_no_more_than_it_may() {
    let rig = rig().await;
    rig.give("ines", Some(Level::Admin));
    rig.happens(mail("m1", "boat", 0));
    rig.run("hear").await.unwrap();
    // The first question is which actions there are.
    rig.will_run(Ran::default());
    rig.will_run(Ran {
        refused: Some(Refused {
            error: "bad_input".into(),
            field: Some("due".into()),
            why: "due: \"the secret boat\" is no date".into(),
            stopped: None,
        }),
        ..Ran::default()
    });
    rig.run("work").await.unwrap();
    let run = &rig.records("run")[0];
    let said = ["state", "error", "step", "field"].map(|name| run.text(name));
    assert_eq!(said, ["failed", "bad_input", "row", "due"]);
    assert!(!json!(run.fields).to_string().contains("secret"));
    let told = &rig.told("sam")[0];
    let whole = told.contains("Add it to the bugs") && told.contains("the secret boat");
    assert!(whole, "{told}");
    assert_eq!(
        rig.told("ines"),
        ["Did not work. Add it to the bugs went wrong"]
    );
}

#[tokio::test]
async fn two_that_start_each_other_stop_and_say_so() {
    let rig = rig().await;
    rig.happens(mail("m1", "boat", 3));
    rig.happens(mail("m2", "boat", 4));
    rig.run("hear").await.unwrap();
    let runs = rig.records("run");
    let states: Vec<_> = runs
        .iter()
        .map(|run| (run.text("state"), run.text("error")))
        .collect();
    assert_eq!(states, [("waiting", ""), ("stopped", "circles")]);
    let told = rig.told("sam");
    assert!(told[0].contains("goes round in circles"), "{told:?}");
}

#[tokio::test]
async fn too_much_at_once_is_left_out_and_told_once() {
    let rig = rig().await;
    for n in 0..620 {
        rig.happens(mail(&format!("m{n}"), "boat", 0));
    }
    for _ in 0..8 {
        rig.run("hear").await.unwrap();
    }
    let runs = rig.records("run");
    let waiting = runs
        .iter()
        .filter(|run| run.text("state") == "waiting")
        .count();
    let left_out = runs
        .iter()
        .filter(|run| run.text("error") == "too_many")
        .count();
    assert_eq!((waiting, left_out), (500, 1));
    assert_eq!(rig.told("sam").len(), 1);
}

#[tokio::test]
async fn it_says_once_that_it_stopped_and_why() {
    let rig = rig().await;
    rig.run("look").await.unwrap();
    assert!(rig.told("sam").is_empty());
    let other = Record::new("step", "row").with("input", json!({ "title": "x" }));
    rig.from_device_of("lee", Change::Patch(other))
        .await
        .unwrap();
    for _ in 0..3 {
        rig.run("look").await.unwrap();
    }
    let told = rig.told("sam");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("since it was changed"));
}

/// What a run did, and who pressed what, cannot be made up on a device.
#[tokio::test]
async fn nobody_writes_what_only_it_knows() {
    let rig = rig().await;
    let refused = async |change: Change| {
        let done = rig.from_device_of("lee", change).await;
        assert!(matches!(done, Err(Error::NoAccess { .. })), "{done:?}");
    };
    let run = Record::new("run", "x")
        .with("state", "waiting")
        .with("at", 1);
    refused(Change::Put(run)).await;
    let press = |by: &str| {
        let press = Record::new("press", "p1").with("by", by).with("at", 1);
        press.with("what", "run")
    };
    refused(Change::Put(press("sam"))).await;
    rig.from_device_of("lee", Change::Put(press("lee")))
        .await
        .unwrap();
    let other = Record::new("press", "p1").with("item", "node:mail#message/m2");
    refused(Change::Patch(other)).await;
    // Before anything came of it, whoever pressed can take it back, and nobody else.
    let gone = || Change::Remove {
        kind: "press".into(),
        id: "p1".into(),
    };
    let done = rig.from_device_of("kay", gone()).await;
    assert!(matches!(done, Err(Error::NoAccess { .. })), "{done:?}");
    rig.from_device_of("lee", gone()).await.unwrap();
    // Neither can something be left that nobody can read.
    let broken = Record::new("step", "row").with("does", "wait");
    let done = rig.from_device_of("lee", Change::Patch(broken)).await;
    assert!(matches!(done, Err(Error::BadInput { .. })), "{done:?}");
}

#[tokio::test]
async fn it_goes_by_the_clock() {
    let rig = Rig::create(Arc::new(Automations), "automation", Value::Null).await;
    let rig = rig.unwrap();
    rig.give("dana", Some(Level::Read));
    let hour = 3_600_000;
    let start = json!({ "when": "time", "first": rig.now() + hour, "every": { "unit": "days" } });
    let steps = json!([{ "does": "tell", "who": "dana", "text": "Good morning" }]);
    let all = json!({ "start": start, "steps": steps, "on": true });
    rig.act(Level::Write, "save", None, all).await.unwrap();
    rig.wake_until(rig.now() + hour / 2).await.unwrap();
    assert_eq!(rig.told("dana").len(), 0);
    rig.wake_until(rig.now() + 3 * 24 * hour).await.unwrap();
    assert_eq!(rig.told("dana").len(), 3);
    // The server was off for a week. That is one good morning, and not seven.
    rig.wait(7 * 24 * hour);
    rig.wake_until(rig.now()).await.unwrap();
    assert_eq!(rig.told("dana").len(), 4);
}
