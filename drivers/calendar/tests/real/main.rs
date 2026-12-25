//! The calendar on the real tree, with real storage.

mod caldav;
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

/// What somebody was told and has not seen, the newest first, in words.
async fn told(stage: &Stage, who: &nbk_core::Caller) -> Vec<(String, Value)> {
    let all = json!({ "unseen": true });
    let all = stage.ok_as(who, "notices", all).await;
    let said = |it: &Value| {
        let mut text = it["said"]["text"].as_str().unwrap().to_owned();
        for (name, value) in it["said"]["values"].as_object().unwrap() {
            let value = value.as_str().map_or(value.to_string(), str::to_owned);
            text = text.replace(&format!("{{{name}}}"), &value);
        }
        (text, it.clone())
    };
    all["items"].as_array().unwrap().iter().map(said).collect()
}

/// Takes the file of a notice into a calendar, the way the app does.
async fn take(stage: &Stage, who: &nbk_core::Caller, notice: &Value, into: &str) -> Value {
    let id = json!({ "id": notice["id"] });
    let file = stage.ok_as(who, "read_notice", id).await;
    let blob = stage.upload(who, file["text"].as_str().unwrap()).await;
    let call = json!({ "ref": into, "action": "receive", "input": { "file": blob } });
    stage.ok_as(who, "call", call).await["reply"].clone()
}

/// Sam invites Dana from a calendar that Dana cannot open.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_an_answer_and_a_reminder() {
    let stage = Stage::new().await;
    let (sam, sams) = stage.person("Sam").await;
    let danas = stage.calendar("Dana").await;
    let dana = &stage.dana;
    let call = |on: &str, at: &str, action: &str, input: Value| {
        let on = if on.is_empty() {
            Value::Null
        } else {
            on.into()
        };
        json!({ "ref": at, "action": action, "on": on, "input": input })
    };

    // In an hour, every week.
    let race = json!({
        "title": "Regatta", "start": "2026-12-24T18:00", "end": "PT1H", "zone": "Europe/Amsterdam",
        "repeats": "every week", "guests": ["dana"],
    });
    let made = stage
        .ok_as(&sam, "call", call("", &sams, "add", race))
        .await;
    let id = made["reply"]["id"].as_str().unwrap().to_owned();
    let got = told(&stage, dana).await;
    let [(words, notice)] = &got[..] else {
        panic!("{got:?}")
    };
    assert_eq!(words, "invited you to Regatta");
    assert_eq!(notice["who"]["user"]["name"], "Sam");
    let closed = stage.run_as(dana, "get", json!({ "ref": sams })).await;
    assert!(closed.is_err(), "Dana cannot open it");

    // Dana takes it into a calendar of their own, and says yes to all of it.
    let taken = take(&stage, dana, notice, &danas).await;
    let copy = taken["ids"][0].as_str().unwrap().to_owned();
    let yes = json!({ "answer": "yes" });
    stage
        .ok_as(dana, "call", call(&copy, &danas, "answer", yes))
        .await;
    assert_eq!(
        stage.seen(&danas, "2026-12-24", "2027-01-01").await,
        ["2026-12-24T18:00 Regatta", "2026-12-31T18:00 Regatta"]
    );

    // Sam hears of it, and it stands with the event once the file is taken in.
    let answers = async |key: &str| {
        let open = call(&id, &sams, "open", json!({ "key": key }));
        let open = stage.ok_as(&sam, "call", open).await;
        open["reply"]["guests"][0]["answer"].clone()
    };
    assert_eq!(answers("20261224").await, Value::Null);
    let got = told(&stage, &sam).await;
    let (words, notice) = &got[0];
    assert_eq!(words, "said yes to Regatta");
    let taken = take(&stage, &sam, notice, &sams).await;
    assert_eq!(taken["left_out"], json!([]));
    assert_eq!(answers("20261224").await, "yes");
    assert_eq!(told(&stage, &sam).await.len(), 1, "it was said once");
    // Taking it in again changes nothing.
    take(&stage, &sam, notice, &sams).await;
    assert_eq!(answers("20261231").await, "yes");

    // A phone knows before, and can say it without a connection.
    let hour = json!({ "from": "2026-12-24T16:00:00Z", "to": "2026-12-24T17:00:00Z", "zone": "Europe/Amsterdam" });
    let mut known = Vec::new();
    for (who, at) in [(dana, &danas), (&sam, &sams)] {
        let ask = call("", at, "reminders", hour.clone());
        let reply = stage.ok_as(who, "call", ask).await["reply"].clone();
        let [one] = &reply["reminders"].as_array().unwrap()[..] else {
            panic!("{reply}")
        };
        assert_eq!(one["title"], "Regatta");
        assert_eq!(one["body"], "Starts at 18:00");
        assert_eq!(one["at"], 1_798_128_000_000_i64 + 50 * 60_000);
        known.push((
            format!("{at}{}", one["about"].as_str().unwrap()),
            one["at"].as_i64().unwrap(),
        ));
    }

    // Ten minutes before, both are reminded, once.
    stage.ok_as(dana, "see_notices", json!({})).await;
    stage.ok_as(&sam, "see_notices", json!({})).await;
    stage.later(45).await;
    assert_eq!(told(&stage, dana).await.len(), 0, "too early");
    stage.later(6).await;
    stage.later(1).await;
    for (who, known) in [dana, &sam].into_iter().zip(&known) {
        let got = told(&stage, who).await;
        assert_eq!(got.len(), 1, "{got:?}");
        // What it is about and when it came tell the phone that this is the one
        // it said already.
        assert_eq!(got[0].1["ref"], known.0);
        assert!(
            (0..2 * 60_000).contains(&(got[0].1["at"].as_i64().unwrap() - known.1)),
            "{got:?}"
        );
        assert!(got[0].0.starts_with("Regatta starts at"), "{got:?}");
        // The app shows it on the clock of whoever reads it.
        assert_eq!(got[0].1["said"]["holds"]["first"], "time");
    }

    // Sam moves next week's. Dana takes that over as well.
    let moved = json!({ "key": "20261231", "which": "one", "start": "2026-12-31T20:00" });
    stage
        .ok_as(&sam, "call", call(&id, &sams, "move", moved))
        .await;
    let got = told(&stage, dana).await;
    assert!(got[0].0.starts_with("moved Regatta to"), "{got:?}");
    assert_eq!(got[0].1["said"]["holds"]["first"], "time");
    take(&stage, dana, &got[0].1, &danas).await;
    assert_eq!(
        stage.seen(&danas, "2026-12-24", "2027-01-08").await,
        [
            "2026-12-24T18:00 Regatta",
            "2026-12-31T20:00 Regatta",
            "2027-01-07T18:00 Regatta"
        ]
    );

    // The history keeps who it was. Whoever shows it puts in the name they have
    // by then.
    let gone = call(&id, &sams, "uninvite", json!({ "guests": ["Dana"] }));
    stage.ok_as(&sam, "call", gone).await;
    let me = stage.ok_as(dana, "me", json!({})).await["user"]["id"].clone();
    let history = json!({ "ref": sams });
    let history = stage.ok_as(&sam, "history", history).await;
    for id in ["user_answer", "uninvited_user"] {
        let all = history["items"].as_array().unwrap().iter();
        let mut all = all.flat_map(|it| it["said"].as_array().unwrap());
        let said = all.find(|said| said["id"] == id).expect(id);
        let user = (&said["values"]["user"], &said["holds"]["user"]);
        assert_eq!(user, (&me, &json!("user")), "{said}");
        assert_eq!(said["values"]["who"], Value::Null, "{said}");
    }
    assert!(stage.trouble().is_empty(), "{:?}", stage.trouble());
}
