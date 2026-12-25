//! The contract, and what people do with a calendar.

use nbk_calendar::{Calendars, Zones};
use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

async fn calendar() -> Rig {
    with(Calendars::default()).await
}

async fn with(driver: Calendars) -> Rig {
    let rig = Rig::create(Arc::new(driver), "calendar", Value::Null)
        .await
        .unwrap();
    for (user, level) in [
        ("sam", Level::Admin),
        ("dana", Level::Write),
        ("lee", Level::Read),
    ] {
        rig.give(user, Some(level));
    }
    rig
}

fn moment(text: &str) -> i64 {
    text.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

/// Uses an action as Sam.
async fn act(rig: &Rig, action: &str, on: Option<&str>, input: Value) -> Value {
    let done = rig.act(Level::Write, action, on, input.clone()).await;
    done.unwrap_or_else(|e| panic!("{action} {input}: {e}"))
}

async fn add(rig: &Rig, input: Value) -> String {
    act(rig, "add", None, input).await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// What somebody sees between two days: when it starts on the clock, and what
/// it is called.
async fn seen_by(rig: &Rig, user: &str, from: &str, to: &str) -> Vec<String> {
    let input = json!({ "from": from, "to": to, "zone": "Europe/Amsterdam" });
    let found = rig
        .act_as(user, Level::Read, "look", None, input)
        .await
        .unwrap();
    let show = |e: &Value| {
        let text = |field: &str| e[field].as_str().unwrap_or_default();
        let start = if e["from"].is_null() {
            text("start")
        } else {
            &text("from")[..16]
        };
        format!("{start} {}", text("title"))
    };
    found["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(show)
        .collect()
}

async fn seen(rig: &Rig, from: &str, to: &str) -> Vec<String> {
    seen_by(rig, "sam", from, to).await
}

fn weekly() -> Value {
    json!({
        "title": "Standup", "start": "2026-12-22T09:00", "end": "PT15M",
        "zone": "Europe/Amsterdam", "repeats": "every week",
    })
}

fn with_more(mut value: Value, extra: Value) -> Value {
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    value
}

fn sample(steps: Vec<(&'static str, Value)>) -> Sample {
    Sample {
        kind: "calendar",
        create: Value::Null,
        steps,
    }
}

/// An event with everything awkward in it, and people.
fn party() -> Vec<(&'static str, Value)> {
    let awkward = "Tea; coffee, \\ cake and a very long title with ünïcode that has to be folded over more than one line 🎂";
    vec![
        (
            "add",
            json!({
                "title": awkward, "start": "2026-12-24T09:30", "zone": "America/New_York", "place": "Kitchen: upstairs",
                "notes": "First line\nSecond \"line\"\\n", "url": "https://example.com/?a=1;b=2,3", "tags": ["food, drink", "team"],
                "links": ["node:k29x#row/r1"], "color": "teal", "status": "maybe", "before": [15, 60],
                "guests": ["lee", "Pat <pat@example.org>"],
            }),
        ),
        (
            "envelope",
            json!({ "address": "sam@example.org", "name": "Sam" }),
        ),
        ("sent", Value::Null),
        ("invite", json!({ "guests": ["robin@example.org", "dana"] })),
        ("answer", json!({ "answer": "yes", "note": "with cake" })),
        ("uninvite", json!({ "guests": ["pat@example.org"] })),
        ("remind", json!({ "before": [5] })),
        ("open", Value::Null),
    ]
}

const FAIR: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART;VALUE=DATE:20261224\r\nSUMMARY:Fair\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    // The file of an invitation is what a calendar takes in later. Where it is
    // kept follows from what is in it, so a first try finds out.
    let rig = calendar().await;
    for (action, input) in party().into_iter().take(4) {
        let on = rig.kind().unwrap().action(action).unwrap().on.clone();
        let on = on.and_then(|kind| rig.records(&kind).pop()).map(|r| r.id);
        act(&rig, action, on.as_deref(), input).await;
    }
    let letter = rig.records("letter").pop().unwrap().text("file").to_owned();
    let mut party = party();
    party.insert(4, ("receive", json!({ "file": letter })));
    let week = json!({ "from": "2026-12-21", "to": "2027-01-18", "zone": "Europe/Amsterdam" });
    let sentence = json!({ "text": "lunch with Dana friday 12:30 at the harbor" });
    let mut samples = vec![
        sample(party),
        // A series that is private at first, changed in every way.
        sample(vec![
            (
                "add",
                with_more(
                    weekly(),
                    json!({ "private": true, "notes": "Nobody else reads this" }),
                ),
            ),
            ("change", json!({ "private": false })),
            (
                "change",
                json!({ "key": "20261229", "title": "Long standup", "place": "", "busy": false }),
            ),
            ("answer", json!({ "answer": "no", "key": "20261229" })),
            (
                "move",
                json!({ "key": "20270105", "which": "later", "start": "2027-01-06T10:00" }),
            ),
            ("remove", json!({ "key": "20270112", "which": "one" })),
        ]),
        sample(vec![
            ("remind_all", json!({ "before": [10], "days": [-540] })),
            ("look_like", json!({ "color": "pink" })),
            ("understand", sentence.clone()),
            ("quick_add", sentence),
            ("look", week.clone()),
            ("reminders", week.clone()),
            ("busy", week.clone()),
            ("find_time", with_more(week, json!({ "minutes": 30 }))),
            ("remove", Value::Null),
            ("save_file", json!({ "name": "x", "text": FAIR })),
            ("remove_file", json!({ "name": "x" })),
            (
                "add",
                json!({ "title": "Fair", "start": "2026-12-24", "end": "2026-12-26" }),
            ),
        ]),
        sample(vec![
            (
                "subscribe",
                json!({ "address": "https://example.com/private/x.ics", "every": 2 }),
            ),
            ("refresh", Value::Null),
            ("unsubscribe", Value::Null),
            (
                "add",
                json!({ "title": "Mine again", "start": "2026-12-24" }),
            ),
        ]),
    ];
    assert_eq!(
        problems(Arc::new(Calendars::default()), samples.clone()).await,
        Vec::<String>::new()
    );
    // On the real core, without the letter: its file is only in the rig.
    for sample in &mut samples {
        sample.steps.retain(|(action, _)| *action != "receive");
    }
    let found = nbk_tree_test::problems(Arc::new(Calendars::default()), samples).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn this_one_later_and_all() {
    let rig = calendar().await;
    let id = add(&rig, weekly()).await;
    act(
        &rig,
        "change",
        Some(&id),
        json!({ "key": "20261229", "title": "Year in review" }),
    )
    .await;
    act(
        &rig,
        "move",
        Some(&id),
        json!({ "key": "20270105", "start": "2027-01-08T15:00" }),
    )
    .await;
    // The same one again.
    let again = json!({ "key": "20270105", "start": "2027-01-07T14:00" });
    act(&rig, "move", Some(&id), again).await;
    act(
        &rig,
        "remove",
        Some(&id),
        json!({ "key": "20270112", "which": "one" }),
    )
    .await;
    let later = act(
        &rig,
        "move",
        Some(&id),
        json!({ "key": "20270126", "which": "later", "start": "2027-01-27T10:00" }),
    )
    .await;
    assert_eq!(
        seen(&rig, "2026-12-21", "2027-02-08").await,
        [
            "2026-12-22T09:00 Standup",
            "2026-12-29T09:00 Year in review",
            "2027-01-07T14:00 Standup",
            "2027-01-19T09:00 Standup",
            "2027-01-27T10:00 Standup",
            "2027-02-03T10:00 Standup",
        ]
    );
    // All of them, from the part that moved. What has its own title keeps it.
    act(
        &rig,
        "change",
        later["id"].as_str(),
        json!({ "which": "all", "title": "Check-in" }),
    )
    .await;
    let all = seen(&rig, "2026-12-21", "2027-02-08").await;
    assert_eq!(
        all.iter().filter(|e| e.ends_with("Check-in")).count(),
        5,
        "{all:?}"
    );
    assert!(all[1].ends_with("Year in review"));
    // Somebody was offline and still means the old one.
    act(
        &rig,
        "remove",
        Some(&id),
        json!({ "key": "20270202", "which": "later" }),
    )
    .await;
    let left = seen(&rig, "2027-01-25", "2027-06-01").await;
    assert_eq!(left, ["2027-01-27T10:00 Check-in"]);
    let gone = rig
        .act(
            Level::Write,
            "change",
            Some(&id),
            json!({ "key": "20270112", "title": "x" }),
        )
        .await;
    assert!(matches!(gone, Err(Error::Conflict { .. })), "{gone:?}");
    act(&rig, "remove", Some(&id), Value::Null).await;
    assert!(rig.records("event").is_empty() && rig.records("change").is_empty());
}

#[tokio::test]
async fn nine_stays_nine_when_clocks_change() {
    let rig = calendar().await;
    for zone in [
        "Europe/Amsterdam",
        "America/New_York",
        "Australia/Sydney",
        "America/Santiago",
        "Asia/Kolkata",
    ] {
        let id = add(&rig, json!({ "title": zone, "start": "2026-01-05T09:00", "zone": zone, "repeats": "every day" })).await;
        let input = json!({ "from": "2026-01-05", "to": "2027-01-05", "zone": zone });
        let found = act(&rig, "look", None, input).await;
        let all = found["events"].as_array().unwrap();
        assert_eq!(all.len(), 365, "{zone}");
        assert!(
            all.iter()
                .all(|e| e["from"].as_str().unwrap().ends_with("T09:00:00")),
            "{zone}"
        );
        let hours = all
            .windows(2)
            .map(|w| (w[1]["start"].as_i64().unwrap() - w[0]["start"].as_i64().unwrap()) / HOUR);
        let odd: Vec<_> = hours.filter(|h| *h != 24).collect();
        assert_eq!(
            odd.len(),
            if zone == "Asia/Kolkata" { 0 } else { 2 },
            "{zone} {odd:?}"
        );
        act(&rig, "remove", Some(&id), Value::Null).await;
    }
    // Half past two does not exist that night, and the pill has to be taken.
    add(&rig, json!({ "title": "Pill", "start": "2026-03-28T02:30", "zone": "Europe/Amsterdam", "repeats": "every day" })).await;
    assert_eq!(
        seen(&rig, "2026-03-28", "2026-03-31").await,
        [
            "2026-03-28T02:30 Pill",
            "2026-03-29T03:30 Pill",
            "2026-03-30T02:30 Pill"
        ]
    );
}

#[tokio::test]
async fn a_government_changes_its_mind() {
    let rig = calendar().await;
    add(&rig, weekly()).await;
    let summer =
        json!({ "title": "Swim", "start": "2027-07-06T09:00", "zone": "Europe/Amsterdam" });
    let id = add(&rig, summer).await;
    rig.run("rules").await.unwrap();
    let start = |rig: &Rig| {
        rig.records("event")
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .number("start")
            .unwrap()
    };
    assert_eq!(start(&rig), moment("2027-07-06T07:00:00Z"));
    // No more summer time. The records move to a program that knows.
    let rules = Zones::default().with_rules(
        "Europe/Amsterdam",
        jiff::tz::TimeZone::posix("CET-1").unwrap(),
    );
    let newer = with(Calendars::default().with_zones(rules)).await;
    for record in rig.records("event") {
        newer
            .save_for_test(
                &newer.cx("sam", Level::Write),
                Outcome::default().put(record),
            )
            .await
            .unwrap();
    }
    newer.run("rules").await.unwrap();
    assert_eq!(start(&newer), moment("2027-07-06T08:00:00Z"));
    assert_eq!(
        seen(&newer, "2027-07-06", "2027-07-07").await,
        ["2027-07-06T09:00 Swim", "2027-07-06T09:00 Standup"]
    );
    let said = newer.activity().len();
    newer.run("rules").await.unwrap();
    assert_eq!(newer.activity().len(), said);
}

#[tokio::test]
async fn private_means_busy_for_others() {
    let rig = calendar().await;
    let secret = json!({
        "title": "Job interview", "start": "2026-12-28T14:00", "zone": "Europe/Amsterdam", "place": "Rival Inc",
        "notes": "wear a tie", "private": true, "repeats": "every week", "tags": ["career"],
    });
    let id = add(&rig, secret).await;
    act(
        &rig,
        "change",
        Some(&id),
        json!({ "key": "20270104", "title": "Second interview" }),
    )
    .await;
    act(
        &rig,
        "change",
        Some(&id),
        json!({ "key": "20270118", "which": "later", "place": "Elsewhere" }),
    )
    .await;
    let week = ("2026-12-28", "2027-01-20");
    assert_eq!(
        seen(&rig, week.0, week.1).await,
        [
            "2026-12-28T14:00 Job interview",
            "2027-01-04T14:00 Second interview",
            "2027-01-11T14:00 Job interview",
            "2027-01-18T14:00 Job interview",
        ]
    );
    let others = seen_by(&rig, "dana", week.0, week.1).await;
    assert!(
        others.len() == 4 && others.iter().all(|e| e.ends_with(" Busy")),
        "{others:?}"
    );

    // Nothing of it in anything Dana can reach.
    let words = ["interview", "Rival", "tie", "career", "Elsewhere"];
    let mut reach = format!(
        "{:?}{:?}{:?}",
        rig.activity(),
        rig.notices(),
        rig.records("event")
    );
    reach += &format!("{:?}{:?}", rig.records("change"), rig.records("letter"));
    let cx = rig.cx("dana", Level::Write);
    assert!(cx.all(Query::of("detail", 0)).await.unwrap().is_empty());
    let driver = Calendars::default();
    for record in rig.records("event") {
        reach += &String::from_utf8(driver.export(&cx, &record).await.unwrap().bytes).unwrap();
        reach += &format!(
            "{:?}",
            driver.scrape(&cx, &Item::Record(record)).await.unwrap()
        );
    }
    let mut whole = driver.read(&cx, "calendar.ics").await.unwrap();
    let mut bytes = Vec::new();
    tokio::io::copy(&mut whole.from, &mut bytes).await.unwrap();
    reach += &String::from_utf8(bytes).unwrap();
    let open = rig
        .act_as(
            "dana",
            Level::Read,
            "open",
            Some(&id),
            json!({ "key": "20270104" }),
        )
        .await
        .unwrap();
    reach += &open.to_string();
    for word in words {
        assert!(!reach.contains(word), "{word} leaks: {reach}");
    }

    // Nor in what is saved beside a sentence, where nobody would look.
    let sam = rig.cx("sam", Level::Write);
    let event = rig.records("event").into_iter().find(|r| r.id == id);
    for (action, input) in [
        ("change", json!({ "title": "Third interview" })),
        (
            "move",
            json!({ "key": "20270111", "start": "2027-01-12T14:00" }),
        ),
        ("remove", json!({ "key": "20270111", "which": "later" })),
        ("remove", json!({})),
    ] {
        let input = input.as_object().unwrap().clone();
        let call = Call {
            action: action.into(),
            on: event.clone(),
            at: None,
            input,
        };
        let mut out = driver.act(&sam, &call).await.unwrap();
        let hers =
            |c: &Change| matches!(c, Change::Put(r) | Change::Patch(r) if r.kind == "detail");
        out.changes.retain(|c| !hers(c));
        out.reply = Value::Null;
        assert!(!out.activity.is_empty(), "{action}");
        let text = serde_json::to_string(&out).unwrap();
        for word in words {
            assert!(!text.contains(word), "{action} tells {word}: {text}");
        }
    }

    // Dana may move it, and may not say what it is.
    let refused = rig
        .act_as(
            "dana",
            Level::Write,
            "change",
            Some(&id),
            json!({ "title": "Gossip" }),
        )
        .await;
    assert!(
        matches!(refused, Err(Error::BadInput { .. })),
        "{refused:?}"
    );
    let refused = rig
        .act_as(
            "dana",
            Level::Write,
            "change",
            Some(&id),
            json!({ "private": false }),
        )
        .await;
    assert!(
        matches!(refused, Err(Error::BadInput { .. })),
        "{refused:?}"
    );
    let moved = json!({ "which": "all", "start": "2026-12-28T16:00" });
    rig.act_as("dana", Level::Write, "move", Some(&id), moved)
        .await
        .unwrap();
    assert_eq!(
        seen(&rig, week.0, "2027-01-05").await,
        [
            "2026-12-28T16:00 Job interview",
            "2027-01-04T16:00 Second interview"
        ]
    );
    // And back in the open, as it was.
    act(&rig, "change", Some(&id), json!({ "private": false })).await;
    let all = seen_by(&rig, "lee", week.0, week.1).await;
    assert!(
        all[1].ends_with("Second interview") && all[3].ends_with("Job interview"),
        "{all:?}"
    );
    assert!(rig.records("detail").is_empty());
}

#[tokio::test]
async fn reminds_each_person_once() {
    let rig = calendar().await;
    let now = rig.now();
    let start = |minutes: i64| {
        jiff::Timestamp::from_millisecond(now + minutes * MINUTE)
            .unwrap()
            .to_string()
    };
    let id = add(
        &rig,
        json!({ "title": "Standup", "start": start(60), "repeats": "every day" }),
    )
    .await;
    let remind = async |user: &'static str, input: Value| {
        rig.act_as(user, Level::Read, "remind_all", None, input)
            .await
            .unwrap();
    };
    remind("lee", json!({ "before": [30, 5] })).await;
    rig.run("remind").await.unwrap();
    rig.wake_until(now + 2 * HOUR).await.unwrap();
    assert_eq!(
        (
            rig.told("sam").len(),
            rig.told("lee").len(),
            rig.told("dana").len()
        ),
        (1, 2, 0)
    );
    assert!(rig.told("sam")[0].starts_with("Standup starts at"));

    // The program is off for two days. What is over is over, and the next one
    // still comes, once.
    rig.wait(2 * DAY + 50 * MINUTE + HOUR);
    rig.run("remind").await.unwrap();
    rig.run("remind").await.unwrap();
    assert_eq!((rig.told("sam").len(), rig.told("lee").len()), (1, 2));
    rig.wake_until(now + 4 * DAY).await.unwrap();
    assert_eq!(rig.told("sam").len(), 2);

    // Whoever said no hears nothing any more.
    let said = rig.told("lee").len();
    rig.act_as(
        "lee",
        Level::Read,
        "answer",
        Some(&id),
        json!({ "answer": "no" }),
    )
    .await
    .unwrap();
    rig.run("remind").await.unwrap();
    rig.wake_until(now + 6 * DAY).await.unwrap();
    // Sam does, and also that Lee said no.
    assert_eq!((rig.told("lee").len(), rig.told("sam").len()), (said, 5));
}

#[tokio::test]
async fn late_is_better_than_never() {
    let rig = calendar().await;
    let now = rig.now();
    let start = jiff::Timestamp::from_millisecond(now + 30 * MINUTE)
        .unwrap()
        .to_string();
    add(
        &rig,
        json!({ "title": "Board", "start": start, "end": "PT2H" }),
    )
    .await;
    rig.run("remind").await.unwrap();
    // Off from five minutes before the reminder until the meeting is under way.
    rig.wait(50 * MINUTE);
    rig.run("remind").await.unwrap();
    assert_eq!(rig.told("sam").len(), 1);
}

#[tokio::test]
async fn a_whole_day_starts_where_you_are() {
    let rig = calendar().await;
    // Nine in the morning of the day itself. Lee sets it in Amsterdam, and is in
    // Sydney by then.
    rig.lives_in("lee", "Europe/Amsterdam");
    let nine = json!({ "before": [], "days": [-540] });
    rig.act_as("lee", Level::Read, "remind_all", None, nine)
        .await
        .unwrap();
    rig.lives_in("lee", "Australia/Sydney");
    act(
        &rig,
        "remind_all",
        None,
        json!({ "before": [], "days": [] }),
    )
    .await;
    add(&rig, json!({ "title": "Birthday", "start": "2027-01-10" })).await;
    rig.run("remind").await.unwrap();
    // 09:00 in Sydney is 22:00 the evening before in UTC.
    rig.wake_until(moment("2027-01-09T21:59:59Z"))
        .await
        .unwrap();
    assert!(rig.told("lee").is_empty());
    rig.wake_until(moment("2027-01-09T22:00:00Z"))
        .await
        .unwrap();
    assert_eq!(rig.told("lee"), ["Birthday is on Sun 10 Jan 2027"]);
    assert!(rig.told("sam").is_empty());
}

/// Somebody who only wants to hear of one event is somewhere as well.
#[tokio::test]
async fn a_reminder_of_one_event_goes_by_the_same_clock() {
    let rig = calendar().await;
    rig.lives_in("lee", "America/New_York");
    let id = add(&rig, json!({ "title": "Birthday", "start": "2027-01-10" })).await;
    let evening = json!({ "before": [180] });
    rig.act_as("lee", Level::Read, "remind", Some(&id), evening)
        .await
        .unwrap();
    // A phone in another place plans it for the same moment, or it would come
    // twice.
    let ask = json!({ "from": "2027-01-08", "to": "2027-01-12", "zone": "Asia/Tokyo" });
    let plans = rig.act_as("lee", Level::Read, "reminders", None, ask).await;
    let nine_there = moment("2027-01-10T02:00:00Z");
    assert_eq!(plans.unwrap()["reminders"][0]["at"], nine_there);
    rig.run("remind").await.unwrap();
    rig.wake_until(nine_there - 1000).await.unwrap();
    assert!(rig.told("lee").is_empty());
    rig.wake_until(nine_there).await.unwrap();
    assert_eq!(rig.told("lee"), ["Birthday is on Sun 10 Jan 2027"]);
}

fn file(text: impl Into<Vec<u8>>) -> File {
    File {
        name: "x.ics".into(),
        bytes: text.into(),
    }
}

/// Puts a file in a calendar, as when somebody drops it there.
async fn drop_in(rig: &Rig, user: &str, bytes: impl Into<Vec<u8>>) -> Result<Value> {
    let cx = rig.cx(user, Level::Admin);
    let out = Calendars::default().import(&cx, &file(bytes), None).await?;
    let reply = out.reply.clone();
    rig.save_for_test(&cx, out).await?;
    Ok(reply)
}

/// The file that came with the last notice, or is in the last letter.
async fn carried(rig: &Rig, blob: &str) -> Vec<u8> {
    rig.cx("sam", Level::Read).blob(blob).await.unwrap()
}

#[tokio::test]
async fn an_invitation_there_and_back() {
    let (sam, lee) = (calendar().await, calendar().await);
    let mut party = weekly();
    party["guests"] = json!(["Lee", "pat@example.org"]);
    let made = act(&sam, "add", None, party).await;
    let id = made["id"].as_str().unwrap();
    assert_eq!(sam.told("lee"), ["invited you to Standup"]);
    let letter = &sam.records("letter")[0];
    assert_eq!(
        (letter.texts("to"), made["letters"][0].as_str()),
        (vec!["pat@example.org"], Some(letter.id.as_str()))
    );

    // Lee takes it into a calendar of their own, twice, and says yes.
    let invitation = carried(&sam, letter.text("file")).await;
    drop_in(&lee, "lee", invitation.clone()).await.unwrap();
    drop_in(&lee, "lee", invitation).await.unwrap();
    let [copy] = &lee.records("event")[..] else {
        panic!("not one event")
    };
    assert_eq!(copy.text("organizer_user"), "sam");
    lee.act_as(
        "lee",
        Level::Write,
        "answer",
        Some(&copy.id),
        json!({ "answer": "yes" }),
    )
    .await
    .unwrap();
    assert_eq!(lee.told("sam"), ["said yes to Standup"]);

    // Pat answers by mail, and somebody pretends to be Pat.
    let answer = |who: &str, said: &str, only: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nBEGIN:VEVENT\r\nUID:{id}.node1@nbk\r\nDTSTAMP:20261222T100000Z\r\n\
             DTSTART;TZID=Europe/Amsterdam:20261222T090000\r\n{only}ATTENDEE;PARTSTAT={said}:mailto:{who}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    let receive = async |text: String, sender: &str| {
        let blob = sam
            .cx("sam", Level::Write)
            .put_blob("mail", text.into_bytes())
            .await
            .unwrap();
        act(
            &sam,
            "receive",
            None,
            json!({ "file": blob.id, "sender": sender }),
        )
        .await
    };
    let fake = receive(
        answer("pat@example.org", "DECLINED", ""),
        "mallory@example.net",
    )
    .await;
    assert_eq!(fake["left_out"].as_array().unwrap().len(), 1, "{fake}");
    let stranger = receive(
        answer("mallory@example.net", "ACCEPTED", ""),
        "mallory@example.net",
    )
    .await;
    assert_eq!(
        stranger["left_out"].as_array().unwrap().len(),
        1,
        "{stranger}"
    );
    receive(answer("Pat@example.org", "ACCEPTED", ""), "pat@example.org").await;
    let one = "RECURRENCE-ID;TZID=Europe/Amsterdam:20261229T090000\r\n";
    receive(
        answer("pat@example.org", "DECLINED", one),
        "pat@example.org",
    )
    .await;
    let said = async |key: &str| {
        let open = act(&sam, "open", Some(id), json!({ "key": key })).await;
        let pat = open["guests"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g["email"] == "pat@example.org")
            .cloned();
        pat.unwrap()["answer"].as_str().map(str::to_owned)
    };
    assert_eq!(
        (
            said("20261222").await.as_deref(),
            said("20261229").await.as_deref()
        ),
        (Some("yes"), Some("no"))
    );

    // All of it moves, so everybody is asked again.
    act(
        &sam,
        "move",
        Some(id),
        json!({ "which": "all", "start": "2026-12-22T11:00" }),
    )
    .await;
    assert_eq!(said("20261222").await, None);
    assert_eq!(sam.told("lee").len(), 2);
    let update = carried(&sam, sam.records("letter")[0].text("file")).await;
    assert!(
        String::from_utf8(update.clone())
            .unwrap()
            .contains("SEQUENCE:")
    );
    drop_in(&lee, "lee", update).await.unwrap();
    assert_eq!(
        seen_by(&lee, "lee", "2026-12-22", "2026-12-23").await,
        ["2026-12-22T11:00 Standup"]
    );

    // One is called off, and then all of it.
    act(
        &sam,
        "remove",
        Some(id),
        json!({ "key": "20261229", "which": "one" }),
    )
    .await;
    let cancel = sam
        .records("letter")
        .into_iter()
        .find(|l| l.text("method") == "cancel")
        .unwrap();
    let cancel = String::from_utf8(carried(&sam, cancel.text("file")).await).unwrap();
    assert!(
        cancel.contains("METHOD:CANCEL") && cancel.contains("RECURRENCE-ID"),
        "{cancel}"
    );
    drop_in(&lee, "lee", cancel).await.unwrap();
    act(&sam, "remove", Some(id), Value::Null).await;
    let status = lee
        .act_as(
            "lee",
            Level::Read,
            "look",
            None,
            json!({ "from": "2026-12-29", "to": "2027-01-06" }),
        )
        .await
        .unwrap();
    let status: Vec<_> = status["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["status"].as_str())
        .collect();
    assert_eq!(status, [Some("cancelled"), None]);
}

#[tokio::test]
async fn everybody_has_colors_of_their_own() {
    let rig = calendar().await;
    let day = json!({ "from": "2026-12-24", "to": "2026-12-25" });
    let mine = json!({ "color": "pink", "hidden": true });
    rig.act_as("lee", Level::Read, "look_like", None, mine)
        .await
        .unwrap();
    let look = async |user| {
        rig.act_as(user, Level::Read, "look", None, day.clone())
            .await
            .unwrap()
    };
    let (lee, sam) = (look("lee").await, look("sam").await);
    assert_eq!(
        (lee["color"].as_str(), lee["hidden"].as_bool()),
        (Some("pink"), Some(true))
    );
    assert!(sam["color"].is_null() && sam["hidden"].is_null() && sam["follows"].is_null());
}

#[tokio::test]
async fn reading_is_enough_to_answer() {
    let rig = calendar().await;
    let mut party = weekly();
    party["guests"] = json!(["lee"]);
    let id = add(&rig, party).await;
    rig.act_as(
        "lee",
        Level::Read,
        "answer",
        Some(&id),
        json!({ "answer": "maybe" }),
    )
    .await
    .unwrap();
    assert_eq!(rig.told("sam"), ["said maybe to Standup"]);
    let refused = rig
        .act_as(
            "lee",
            Level::Read,
            "change",
            Some(&id),
            json!({ "title": "x" }),
        )
        .await;
    assert_eq!(
        refused,
        Err(Error::NoAccess {
            needs: Level::Write
        })
    );
}

#[tokio::test]
async fn finds_a_time_for_everybody() {
    let rig = calendar().await;
    let zone = "Europe/Amsterdam";
    for (from, to) in [("09:00", "10:30"), ("13:00", "15:00")] {
        let event = json!({ "title": "Busy", "start": format!("2026-12-28T{from}"), "end": format!("2026-12-28T{to}"), "zone": zone });
        add(&rig, event).await;
    }
    add(
        &rig,
        json!({ "title": "Out of office", "start": "2026-12-28" }),
    )
    .await;
    let at = |text: &str| moment(&format!("2026-12-28T{text}:00+01:00"));
    let ask = async |more: Value| {
        let mut input = json!({ "from": "2026-12-28", "to": "2026-12-29", "zone": zone, "minutes": 60, "limit": 3 });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        let found = act(&rig, "find_time", None, input).await;
        let show = |t: &Value| format!("{} {}", &t["from"].as_str().unwrap()[11..16], t["missing"]);
        found["times"]
            .as_array()
            .unwrap()
            .iter()
            .map(show)
            .collect::<Vec<_>>()
    };
    let dana = json!([[at("10:30"), at("12:00")]]);
    assert_eq!(
        ask(json!({ "busy": { "Dana": dana } })).await,
        ["12:00 []", "15:00 []", "16:00 []"]
    );
    // Lee does not have to be there, and that is said.
    let lee = json!([[at("08:00"), at("18:00")]]);
    let found = ask(json!({ "busy": { "Dana": dana, "Lee": lee }, "optional": ["Lee"] })).await;
    assert_eq!(found[0], "12:00 [\"Lee\"]");
    // People without access hear when, and never what.
    let outside = json!({ "from": "2026-12-28", "to": "2026-12-29", "zone": zone });
    let busy = rig.act_from_outside("pat", "busy", outside).await.unwrap();
    assert_eq!(
        busy,
        json!({ "busy": [[at("09:00"), at("10:30")], [at("13:00"), at("15:00")]] })
    );
}

#[tokio::test]
async fn a_device_changes_records_and_not_actions() {
    let rig = calendar().await;
    let id = add(&rig, weekly()).await;
    // It only knows moments. The clock follows.
    let patch = Record::new("event", &id)
        .with("start", moment("2026-12-22T09:30:00Z"))
        .with("end", moment("2026-12-22T10:00:00Z"));
    rig.from_device(Change::Patch(patch)).await.unwrap();
    let event = &rig.records("event")[0];
    assert_eq!(
        (event.text("from"), event.text("to")),
        ("2026-12-22T10:30:00", "2026-12-22T11:00:00")
    );
    assert_eq!(event.number("first"), Some(moment("2026-12-22T09:30:00Z")));
    let before = rig.records("event");
    for wrong in [
        json!({ "end": 5 }),
        json!({ "repeats": "FREQ=SOMETIMES" }),
        json!({ "title": "a\u{7}b" }),
    ] {
        let patch = Record {
            fields: wrong.as_object().unwrap().clone(),
            ..Record::new("event", &id)
        };
        assert!(
            rig.from_device(Change::Patch(patch)).await.is_err(),
            "{wrong}"
        );
    }
    assert_eq!(rig.records("event"), before);
}

/// A device sends records and uses no action, so these rules hold there too.
#[tokio::test]
async fn nobody_speaks_for_somebody_else() {
    let rig = calendar().await;
    let id = add(&rig, weekly()).await;
    act(
        &rig,
        "invite",
        Some(&id),
        json!({ "guests": ["pat@example.org", "lee"] }),
    )
    .await;
    let before = |kind: &str| rig.records(kind);
    let (events, letters) = (before("event"), before("letter"));

    // Dana has Write, and is not Sam.
    let letter = Record {
        id: "forged".into(),
        ..letters[0].clone()
    };
    let changed = letters[0].clone().with("to", vec!["mallory@example.net"]);
    let theirs = Record {
        id: "forged".into(),
        ..events[0].clone()
    };
    let said = Record::new("answer", "forged")
        .with("event", id.as_str())
        .with("user", "lee")
        .with("answer", "yes");
    let taken = Record::new("event", &id).with("by", "lee");
    for wrong in [
        Change::Put(letter),
        Change::Put(changed),
        Change::Put(theirs),
        Change::Put(said),
        Change::Patch(taken),
        Change::Put(Record::new("feed", "feed").with("every", 6)),
    ] {
        let told = format!("{wrong:?}");
        assert!(rig.from_device_of("dana", wrong).await.is_err(), "{told}");
    }
    assert_eq!((before("event"), before("letter")), (events, letters));
    assert!(before("feed").is_empty() && before("answer").is_empty());

    // What is one's own still works, and so does splitting what Sam made.
    let own = Record::new("answer", "dana")
        .with("event", id.as_str())
        .with("user", "dana")
        .with("answer", "yes");
    rig.from_device_of("dana", Change::Put(own)).await.unwrap();
    let later = json!({ "key": "20270105", "which": "later", "start": "2027-01-06T10:00" });
    rig.act_as("dana", Level::Write, "move", Some(&id), later)
        .await
        .unwrap();
    assert!(before("event").iter().all(|e| e.text("by") == "sam"));

    // Only an Admin decides what it follows, also when that is there already.
    let follow = json!({ "address": "https://example.com/x.ics" });
    let other = calendar().await;
    other
        .act_as("sam", Level::Admin, "subscribe", None, follow)
        .await
        .unwrap();
    let gone = Change::Remove {
        kind: "feed".into(),
        id: "feed".into(),
    };
    let often = Change::Patch(Record::new("feed", "feed").with("every", 1));
    for wrong in [gone, often] {
        let e = other.from_device_of("dana", wrong).await.unwrap_err();
        assert!(
            matches!(
                e,
                Error::NoAccess {
                    needs: Level::Admin
                }
            ),
            "{e}"
        );
    }
}

fn answer(status: u16, body: &str) -> Answer {
    Answer {
        status,
        headers: vec![("etag".into(), format!("\"{}\"", body.len()))],
        body: Body::of(body.to_owned()),
    }
}

fn feed(events: &[(&str, &str, &str)]) -> String {
    let one = |(uid, start, title): &(&str, &str, &str)| {
        format!(
            "BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:{start}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\n"
        )
    };
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{}END:VCALENDAR\r\n",
        events.iter().map(one).collect::<String>()
    )
}

#[tokio::test]
async fn follows_another_calendar() {
    let rig = calendar().await;
    let secret = "https://example.com/private-k3y/holidays.ics";
    act(
        &rig,
        "remind_all",
        None,
        json!({ "before": [], "days": [] }),
    )
    .await;
    rig.act(
        Level::Admin,
        "subscribe",
        None,
        json!({ "address": secret }),
    )
    .await
    .unwrap();
    rig.will_answer(answer(
        200,
        &feed(&[
            ("a", "20261225T100000Z", "Brunch"),
            ("b", "20261226T100000Z", "Walk"),
        ]),
    ));
    rig.run("fetch").await.unwrap();
    assert!(rig.asked()[0].contains(secret));
    let ids: Vec<_> = rig.records("event").iter().map(|r| r.id.clone()).collect();
    assert_eq!(ids.len(), 2);

    // The same again changes nothing, and one that moved stays the same event.
    let said = rig.activity().len();
    rig.will_answer(answer(
        200,
        &feed(&[
            ("a", "20261225T100000Z", "Brunch"),
            ("b", "20261226T100000Z", "Walk"),
        ]),
    ));
    rig.run("fetch").await.unwrap();
    assert_eq!(rig.activity().len(), said);
    rig.will_answer(answer(200, &feed(&[("a", "20261225T120000Z", "Brunch")])));
    rig.run("fetch").await.unwrap();
    assert_eq!(
        seen(&rig, "2026-12-24", "2026-12-28").await,
        ["2026-12-25T12:00 Brunch"]
    );
    assert_eq!(rig.records("event")[0].id, ids[0]);

    // Nobody changes it here, but everybody can want a reminder.
    let refused = rig
        .act(
            Level::Admin,
            "change",
            Some(&ids[0]),
            json!({ "title": "Mine" }),
        )
        .await;
    assert!(
        matches!(refused, Err(Error::BadInput { .. })),
        "{refused:?}"
    );
    assert!(rig.act(Level::Admin, "add", None, weekly()).await.is_err());
    act(&rig, "remind", Some(&ids[0]), json!({ "before": [5] })).await;

    // A page with an error on it does not empty the calendar.
    for _ in 0..3 {
        rig.will_answer(answer(200, "<html>Sorry</html>"));
        rig.run("fetch").await.unwrap();
    }
    let cx = rig.cx("sam", Level::Read);
    let driver = Calendars::default();
    let Health::Stuck { why, .. } = driver.health(&cx).await.unwrap() else {
        panic!("says it is fine")
    };
    assert!(
        why.contains("has no calendar in it") && !why.contains("k3y"),
        "{why}"
    );
    assert_eq!(rig.records("event").len(), 1);
    rig.will_answer(answer(304, ""));
    rig.run("fetch").await.unwrap();
    assert_eq!(driver.health(&cx).await.unwrap(), Health::Fine);
    rig.act(Level::Admin, "unsubscribe", None, Value::Null)
        .await
        .unwrap();
    act(&rig, "change", Some(&ids[0]), json!({ "title": "Mine" })).await;
}

#[tokio::test]
async fn many_years_from_another_program() {
    let rig = calendar().await;
    let mut text = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    for i in 0..2000 {
        let day = jiff::civil::date(2015, 1, 1)
            .checked_add(jiff::Span::new().days(i * 2))
            .unwrap()
            .strftime("%Y%m%d")
            .to_string();
        text += &format!(
            "BEGIN:VEVENT\r\nUID:{i}@old\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:{day}T100000Z\r\nDTEND:{day}T110000Z\r\nSUMMARY:Event {i}\r\nEND:VEVENT\r\n"
        );
    }
    text += "BEGIN:VEVENT\r\nUID:bad\r\nSUMMARY:No start\r\nEND:VEVENT\r\nBEGIN:VTODO\r\nUID:t\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    let reply = drop_in(&rig, "sam", text.clone()).await.unwrap();
    assert_eq!(
        (
            reply["count"].as_i64(),
            reply["left_out"].as_array().unwrap().len()
        ),
        (Some(2000), 2),
        "{}",
        reply["left_out"]
    );
    assert_eq!(rig.activity().last().unwrap(), "took in 2000 events");
    // Again adds nothing.
    let again = drop_in(&rig, "sam", text).await.unwrap();
    assert_eq!(
        (again["count"].as_i64(), rig.records("event").len()),
        (Some(0), 2000)
    );
    // Half a file is not taken for the whole.
    assert!(
        drop_in(
            &rig,
            "sam",
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:x\r\nDTSTART:20261224\r\n"
        )
        .await
        .is_err()
    );
}
