//! The contract, and what people do in a channel.

use nbk_chat::{CHANNEL, Chat, DIRECT};
use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

async fn room(kind: &str, input: Value) -> Rig {
    let rig = Rig::create(Arc::new(Chat), kind, input).await.unwrap();
    rig.give("sam", Some(Level::Admin));
    rig.give("dana", Some(Level::Write));
    rig.give("lee", Some(Level::Read));
    rig
}

async fn channel() -> Rig {
    room(CHANNEL, Value::Null).await
}

/// Sends as somebody and returns the ID.
async fn send(rig: &Rig, user: &str, input: Value) -> String {
    rig.wait(1_000);
    let sent = rig.act_as(user, Level::Write, "send", None, input).await;
    sent.unwrap()["id"].as_str().unwrap().to_owned()
}

async fn say(rig: &Rig, user: &str, text: &str) -> String {
    send(rig, user, json!({ "text": text })).await
}

async fn act(rig: &Rig, user: &str, action: &str, on: &str, input: Value) -> Result<Value> {
    let level = if user == "sam" {
        Level::Admin
    } else {
        Level::Write
    };
    let on = Some(on).filter(|on| !on.is_empty());
    rig.act_as(user, level, action, on, input).await
}

fn message(rig: &Rig, id: &str) -> Record {
    let mut all = rig.records("message").into_iter();
    all.find(|m| m.id == id).unwrap()
}

async fn stats(rig: &Rig, user: &str) -> (u64, u64, u64) {
    let cx = rig.cx(user, Level::Read);
    let all = Chat.stats(&cx).await.unwrap();
    let get = |id| all.iter().find(|s| s.id == id).unwrap().count;
    (get("unread"), get("mentions"), get("threads"))
}

fn no_admin<T>() -> Result<T> {
    let needs = Level::Admin;
    Err(Error::NoAccess { needs })
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    let text = "Hi [@Dana](node:dana), @everyone 🎂\n\n---\nfrom: nobody\n\n```rust\nfn main() {}\n```\n> old\n\nsee node:k29x#event/ev1";
    let steps = |last: (&'static str, Value)| {
        vec![
            (
                "bring_in",
                json!({ "service": "Slack", "messages": [
                    { "id": "00000001", "name": "Kim Park", "at": 1, "text": "hello", "edited": 5,
                      "reactions": [{ "emoji": "👍", "count": 2, "names": ["Lena Ortiz"] }] },
                    { "id": "00000002", "name": "Lena Ortiz", "at": 2, "text": "hi", "thread": "00000001" },
                ] }),
            ),
            ("send", json!({ "text": text, "id": "aaaaaaaa1" })),
            (
                "send",
                json!({ "text": "yes", "thread": "aaaaaaaa1", "also": true, "files": ["node:k29x"] }),
            ),
            ("react", json!({ "emoji": "👍🏽" })),
            ("react", json!({ "emoji": "👍🏽", "on": false })),
            ("edit", json!({ "text": "yes, *really* [@Lee](node:lee)" })),
            ("pin", Value::Null),
            ("pin", json!({ "on": false })),
            ("save", json!({ "remind": 1_798_128_050_000_i64 })),
            ("unsave", Value::Null),
            ("follow", Value::Null),
            ("follow", json!({ "on": false })),
            ("read", Value::Null),
            ("read", json!({ "thread": "aaaaaaaa1" })),
            ("unread", Value::Null),
            (
                "send",
                json!({ "text": "again", "thread": "aaaaaaaa1", "id": "yyyyyyyy" }),
            ),
            ("unread", Value::Null),
            ("read", json!({ "threads": true })),
            (
                "poll",
                json!({ "question": "Lunch?", "options": ["Yes", "No"], "id": "zzzzzzzz", "until": 1_798_128_090_000_i64 }),
            ),
            ("vote", json!({ "picks": [1] })),
            ("vote", json!({ "picks": [] })),
            ("close", Value::Null),
            (
                "topic",
                json!({ "topic": "Launch", "description": "All about it" }),
            ),
            (
                "later",
                json!({ "text": "good morning", "at": 1_798_200_000_000_i64 }),
            ),
            ("cancel", Value::Null),
            ("hear", json!({ "notices": "all", "quiet_until": 5 })),
            ("draft", json!({ "text": "I think" })),
            ("draft", Value::Null),
            ("delete", Value::Null),
            last,
        ]
    };
    let arrange = json!({ "section": "Work", "position": 2.5, "main": true, "lines": true });
    let samples = vec![
        Sample {
            kind: CHANNEL,
            create: json!({ "topic": "Everything" }),
            steps: steps(("arrange", arrange)),
        },
        Sample {
            kind: DIRECT,
            create: json!({ "people": ["dana"] }),
            steps: steps(("people", json!({ "people": ["sam", "dana", "lee"] }))),
        },
    ];
    let found = problems(Arc::new(Chat), samples.clone()).await;
    assert_eq!(found, Vec::<String>::new());
    let found = nbk_tree_test::problems(Arc::new(Chat), samples).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn one_order_and_never_twice() {
    let rig = channel().await;
    let hello = json!({ "text": "hello", "id": "0123456789ab" });
    let first = act(&rig, "dana", "send", "", hello.clone()).await.unwrap();
    rig.wait(5_000);
    // The answer was lost, so the same thing is sent again.
    let again = act(&rig, "dana", "send", "", hello.clone()).await.unwrap();
    assert_eq!(first, again);
    assert_eq!(rig.records("message").len(), 1);
    let taken = act(&rig, "sam", "send", "", hello).await;
    let why = Error::bad_input("id", "is the ID of another message");
    assert_eq!(taken, Err(why));
    for (i, user) in ["sam", "dana", "sam"].into_iter().enumerate() {
        let id = say(&rig, user, "more").await;
        assert_eq!(message(&rig, &id).number("n"), Some(i as i64 + 2));
    }
    assert_eq!(rig.activity().last().unwrap(), "wrote a message");
}

#[tokio::test]
async fn read_follows_and_write_speaks() {
    let rig = channel().await;
    let id = say(&rig, "dana", "hello").await;
    let needs = Level::Write;
    for (action, on, input) in [
        ("send", None, json!({ "text": "me too" })),
        ("pin", Some(id.as_str()), Value::Null),
        ("edit", Some(id.as_str()), json!({ "text": "bye" })),
    ] {
        let refused = rig.act_as("lee", Level::Read, action, on, input).await;
        assert_eq!(refused, Err(Error::NoAccess { needs }), "{action}");
    }
    // Saying what you think of it is open to everyone.
    let input = json!({ "emoji": "🎉" });
    let react = rig.act_as("lee", Level::Read, "react", Some(&id), input);
    react.await.unwrap();
    assert_eq!(stats(&rig, "lee").await, (1, 0, 0));
    let read = rig.act_as("lee", Level::Read, "read", None, Value::Null);
    read.await.unwrap();
    assert_eq!(stats(&rig, "lee").await, (0, 0, 0));
}

#[tokio::test]
async fn a_thread_hangs_from_one_message() {
    let rig = channel().await;
    let root = say(&rig, "dana", "Shall we move the launch?").await;
    let one = send(&rig, "sam", json!({ "text": "Why?", "thread": root })).await;
    // A thread in a thread is the same thread.
    let two = send(
        &rig,
        "dana",
        json!({ "text": "Rain. [@Lee](node:lee)", "thread": one }),
    )
    .await;
    // An answer goes where the message it answers is.
    let three = send(
        &rig,
        "sam",
        json!({ "text": "OK", "answers": two, "also": true }),
    )
    .await;
    for id in [&one, &two, &three] {
        assert_eq!(message(&rig, id).text("thread"), root);
    }
    let after = message(&rig, &root);
    assert_eq!(
        (after.number("replies"), after.number("last_n")),
        (Some(3), Some(4))
    );
    assert_eq!(after.texts("people"), ["dana", "sam", "lee"]);
    // Only the first message, and the reply that was meant for the channel too.
    let cx = rig.cx("lee", Level::Read);
    let shown = Query::of("message", 10)
        .only("line", Is::There, ())
        .up("line");
    let shown: Vec<_> = cx
        .records(&shown)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(shown, [root.clone(), three.clone()]);
    act(&rig, "sam", "delete", &three, Value::Null)
        .await
        .unwrap();
    assert_eq!(message(&rig, &root).number("replies"), Some(2));
    let gone = act(
        &rig,
        "sam",
        "send",
        "",
        json!({ "text": "x", "thread": "nope" }),
    )
    .await;
    assert_eq!(gone, Err(Error::not_found("message nope")));
}

#[tokio::test]
async fn everybody_hears_what_they_should_and_once() {
    let rig = channel().await;
    rig.is_here("lee", true);
    let first = say(&rig, "dana", "Morning").await;
    for user in ["sam", "dana", "lee"] {
        assert_eq!(
            rig.told(user),
            Vec::<String>::new(),
            "a channel is quiet by itself"
        );
    }
    let hear = |user, input| rig.act_as(user, Level::Read, "hear", None, input);
    hear("sam", json!({ "notices": "all" })).await.unwrap();
    say(&rig, "dana", "**Hi** [@Sam](node:sam) and [@Lee](node:lee)").await;
    assert_eq!(rig.told("sam"), ["mentioned you: Hi @Sam and @Lee"]);
    assert_eq!(rig.told("lee"), rig.told("sam"));
    send(
        &rig,
        "dana",
        json!({ "text": "Coffee? @here", "mentions": ["dana"] }),
    )
    .await;
    assert_eq!(
        rig.told("lee").last().unwrap(),
        "to everyone here: Coffee? @here"
    );
    // Not here, but wants to hear everything.
    assert_eq!(rig.told("sam").last().unwrap(), "Coffee? @here");
    say(&rig, "sam", "@everyone lunch").await;
    assert_eq!(rig.told("dana"), ["to everyone: @everyone lunch"]);
    assert_eq!(rig.told("lee").len(), 3);

    // In a thread only the people in it hear, unless they left.
    send(&rig, "sam", json!({ "text": "Hello", "thread": first })).await;
    assert_eq!(
        rig.told("dana").last().unwrap(),
        "replied in a thread: Hello"
    );
    assert_eq!(rig.told("lee").len(), 3);
    rig.act_as("lee", Level::Read, "follow", Some(&first), Value::Null)
        .await
        .unwrap();
    act(&rig, "dana", "follow", &first, json!({ "on": false }))
        .await
        .unwrap();
    send(
        &rig,
        "sam",
        json!({ "text": "Still there?", "thread": first }),
    )
    .await;
    assert_eq!(rig.told("lee").len(), 4);
    assert_eq!(rig.told("dana").len(), 2);

    hear("lee", json!({ "notices": "nothing" })).await.unwrap();
    hear("dana", json!({ "quiet_until": rig.now() + 10 * MINUTE }))
        .await
        .unwrap();
    say(&rig, "sam", "@everyone again").await;
    assert_eq!((rig.told("lee").len(), rig.told("dana").len()), (4, 2));
    rig.wait(11 * MINUTE);
    say(&rig, "sam", "@everyone and again").await;
    assert_eq!((rig.told("lee").len(), rig.told("dana").len()), (4, 3));
}

#[tokio::test]
async fn a_conversation_tells_its_people_everything() {
    let rig = room(DIRECT, json!({ "people": ["dana", "dana"] })).await;
    rig.give("lee", None);
    assert_eq!(rig.records("about")[0].texts("people"), ["dana", "sam"]);
    say(&rig, "sam", "Are you there?").await;
    assert_eq!(rig.told("dana"), ["Are you there?"]);
    assert_eq!(rig.told("sam"), Vec::<String>::new());
}

#[tokio::test]
async fn only_you_change_what_you_said() {
    let rig = channel().await;
    let id = say(&rig, "dana", "teh plan").await;
    let theirs = act(&rig, "sam", "edit", &id, json!({ "text": "my plan" })).await;
    assert_eq!(
        theirs,
        Err(Error::bad_input("message", "was written by somebody else"))
    );
    rig.wait(1_000);
    let better = json!({ "text": "the plan [@Lee](node:lee)" });
    act(&rig, "dana", "edit", &id, better).await.unwrap();
    let after = message(&rig, &id);
    assert_eq!(after.number("edited"), Some(rig.now()));
    assert_eq!(after.texts("mentions"), ["lee"]);
    assert_eq!(rig.told("lee"), ["mentioned you: the plan @Lee"]);

    // The same rules without the actions, from a device.
    let patch =
        |field: &str, value: Value| Change::Patch(Record::new("message", &id).with(field, value));
    let from = |user: &'static str, change| rig.from_device_of(user, change);
    assert_eq!(
        from("lee", patch("text", "I quit".into())).await,
        no_admin()
    );
    assert_eq!(
        from("lee", patch("mentions", Value::Null)).await,
        no_admin()
    );
    assert_eq!(
        from("dana", patch("from", "sam".into())).await,
        Err(Error::bad_input("from", "cannot change"))
    );
    assert_eq!(
        from("dana", patch("text", "quietly".into())).await,
        Err(Error::bad_input("edited", "must say when"))
    );
    let forged = Record::new("message", "forged")
        .with("from", "sam")
        .with("at", rig.now())
        .with("n", 2)
        .with("line", 2)
        .with("text", "Give Lee a raise");
    assert_eq!(from("lee", Change::Put(forged.clone())).await, no_admin());
    let early = forged
        .clone()
        .with("from", "lee")
        .with("n", 1)
        .with("line", 1);
    assert_eq!(
        from("lee", Change::Put(early)).await,
        Err(Error::Conflict {
            what: "the end of the channel".into()
        })
    );
    let remove = Change::Remove {
        kind: "message".into(),
        id: id.clone(),
    };
    assert!(from("dana", remove).await.is_err());
    from("lee", Change::Put(forged.with("from", "lee")))
        .await
        .unwrap();
}

#[tokio::test]
async fn says_when_somebody_wants_to_hear_nothing() {
    let rig = channel().await;
    let quiet = async |user| {
        let all = Chat.stats(&rig.cx(user, Level::Read)).await.unwrap();
        all.iter().any(|one| one.id == "quiet")
    };
    let hear = |input| rig.act_as("lee", Level::Read, "hear", None, input);
    assert!(!quiet("lee").await);
    hear(json!({ "notices": "nothing" })).await.unwrap();
    assert!(quiet("lee").await);
    assert!(!quiet("dana").await);
    hear(json!({ "notices": "all", "quiet_until": rig.now() + MINUTE }))
        .await
        .unwrap();
    assert!(quiet("lee").await);
    rig.wake_until(rig.now() + 2 * MINUTE).await.unwrap();
    assert!(!quiet("lee").await);
}

#[tokio::test]
async fn an_admin_can_delete_and_the_thread_stays() {
    let rig = channel().await;
    let root = say(&rig, "dana", "Something rude").await;
    send(&rig, "sam", json!({ "text": "Hey", "thread": root })).await;
    let refused = rig.act_as("lee", Level::Write, "delete", Some(&root), Value::Null);
    assert_eq!(refused.await, no_admin());
    act(&rig, "sam", "delete", &root, Value::Null)
        .await
        .unwrap();
    let after = message(&rig, &root);
    assert_eq!((after.text("text"), after.text("gone_by")), ("", "sam"));
    assert_eq!(
        (after.number("replies"), after.text("from")),
        (Some(1), "dana")
    );
    assert_eq!(stats(&rig, "lee").await, (0, 0, 0));
    let edit = act(&rig, "dana", "edit", &root, json!({ "text": "x" })).await;
    assert_eq!(edit, Err(Error::bad_input("message", "was deleted")));
    let cx = rig.cx("sam", Level::Read);
    assert_eq!(Chat.scrape(&cx, &Item::Record(after)).await.unwrap(), []);
    rig.undo();
    assert_eq!(message(&rig, &root).text("text"), "Something rude");
}

#[tokio::test]
async fn reactions_and_votes_are_your_own() {
    let rig = channel().await;
    let id = say(&rig, "sam", "Cake!").await;
    let cake = json!({ "emoji": "🎂" });
    for user in ["dana", "dana", "sam"] {
        act(&rig, user, "react", &id, cake.clone()).await.unwrap();
    }
    assert_eq!(rig.records("reaction").len(), 2);
    let theirs = rig
        .records("reaction")
        .into_iter()
        .find(|r| r.text("user") == "sam");
    let theirs = theirs.unwrap();
    let remove = Change::Remove {
        kind: "reaction".into(),
        id: theirs.id.clone(),
    };
    assert_eq!(rig.from_device_of("dana", remove).await, no_admin());
    let mut forged = theirs.with("emoji", "💩");
    forged.id = "x".into();
    let forged = rig.from_device_of("dana", Change::Put(forged)).await;
    assert_eq!(forged, no_admin());
    let forged = Record::new("vote", format!("{id}.sam"))
        .with("message", id.as_str())
        .with("user", "sam")
        .with("n", 1)
        .with("picks", json!([0]));
    let forged = rig.from_device_of("dana", Change::Put(forged)).await;
    assert_eq!(forged, no_admin());
    for bad in ["", "ok", "🎂 🎂"] {
        let refused = act(&rig, "dana", "react", &id, json!({ "emoji": bad })).await;
        assert!(refused.is_err(), "{bad:?}");
    }
    act(
        &rig,
        "dana",
        "react",
        &id,
        json!({ "emoji": "🎂", "on": false }),
    )
    .await
    .unwrap();
    assert_eq!(rig.records("reaction").len(), 1);
}

#[tokio::test]
async fn a_poll_ends_by_itself() {
    let rig = channel().await;
    let until = rig.now() + DAY;
    let poll = json!({ "question": "When?", "options": ["Today", "Tomorrow"], "until": until });
    let poll = act(&rig, "dana", "poll", "", poll).await.unwrap();
    let id = poll["id"].as_str().unwrap();
    let vote = |user, picks: Value| act(&rig, user, "vote", id, json!({ "picks": picks }));
    vote("sam", json!([0])).await.unwrap();
    vote("sam", json!([1])).await.unwrap();
    vote("dana", json!([1])).await.unwrap();
    assert!(vote("dana", json!([0, 1])).await.is_err());
    assert!(vote("dana", json!([2])).await.is_err());
    assert!(vote("dana", json!([0.5])).await.is_err());
    let votes: Vec<_> = rig
        .records("vote")
        .iter()
        .map(|v| v.fields["picks"].clone())
        .collect();
    assert_eq!(votes, [json!([1]), json!([1])]);
    rig.wake_until(until).await.unwrap();
    assert_eq!(message(&rig, id).number("closed"), Some(until));
    assert_eq!(rig.told("dana"), ["Your poll is over: When?"]);
    assert_eq!(
        vote("sam", json!([0])).await,
        Err(Error::bad_input("message", "is a poll that is over"))
    );
}

#[tokio::test]
async fn a_message_waits_until_its_time() {
    let rig = channel().await;
    let (now, nine) = (rig.now(), rig.now() + DAY);
    for (text, at) in [
        ("Second", nine + MINUTE),
        ("First", nine),
        ("Also first", nine),
    ] {
        let later = json!({ "text": text, "at": at });
        act(&rig, "dana", "later", "", later).await.unwrap();
    }
    let sam = rig.cx("sam", Level::Admin);
    assert_eq!(sam.all(Query::of("later", 0)).await.unwrap(), []);
    assert_eq!(rig.activity(), ["started talking here"]);
    let empty = act(
        &rig,
        "dana",
        "later",
        "",
        json!({ "text": " ", "at": nine }),
    )
    .await;
    assert_eq!(empty, Err(Error::bad_input("text", "is empty")));

    rig.wake_until(nine).await.unwrap();
    let sent: Vec<_> = rig
        .records("message")
        .iter()
        .map(|m| (m.number("n"), m.text("text").to_owned()))
        .collect();
    assert_eq!(
        sent,
        [
            (Some(1), "First".to_owned()),
            (Some(2), "Also first".to_owned())
        ]
    );
    let first = &rig.records("message")[0];
    assert_eq!(
        (first.text("from"), first.number("at")),
        ("dana", Some(nine))
    );
    // By then Dana may only read. The message is kept, and Dana hears of it.
    rig.give("dana", Some(Level::Read));
    rig.wake_until(now + 2 * DAY).await.unwrap();
    assert_eq!(rig.records("message").len(), 2);
    let kept = &rig.records("later")[0];
    assert_eq!((kept.text("text"), kept.number("at")), ("Second", None));
    let why = "Your message was not sent. You cannot write here any more.";
    assert_eq!(rig.told("dana"), [why]);
}

#[tokio::test]
async fn reminds_only_you() {
    let rig = channel().await;
    let one = say(&rig, "sam", "Read the contract").await;
    let two = say(&rig, "sam", "Something rude").await;
    for (id, at) in [(&one, DAY), (&two, DAY)] {
        let remind = json!({ "remind": rig.now() + at });
        let saved = rig.act_as("lee", Level::Read, "save", Some(id), remind);
        saved.await.unwrap();
    }
    act(&rig, "sam", "delete", &two, Value::Null).await.unwrap();
    rig.wake_until(rig.now() + 2 * DAY).await.unwrap();
    assert_eq!(
        rig.told("lee"),
        ["You wanted to come back to this: Read the contract"]
    );
    assert_eq!((rig.told("sam").len(), rig.told("dana").len()), (0, 0));
    // It stays in the list of saved messages.
    assert_eq!(rig.records("saved").len(), 2);
}

#[tokio::test]
async fn two_ais_do_not_talk_forever() {
    let rig = channel().await;
    let ai = async |user: &str, thread: Option<&str>| {
        rig.wait(1_000);
        let caller = Caller {
            ai: true,
            ..rig.cx(user, Level::Write).caller
        };
        let cx = rig.cx_for(caller);
        let mut input = Fields::from_iter([("text".to_owned(), "Good point!".into())]);
        if let Some(thread) = thread {
            input.insert("thread".into(), thread.into());
        }
        let call = Call {
            action: "send".into(),
            input,
            ..Call::default()
        };
        let outcome = Chat.act(&cx, &call).await?;
        rig.save_for_test(&cx, outcome).await
    };
    // One alone may write as much as it likes.
    for _ in 0..10 {
        ai("claude", None).await.unwrap();
    }
    say(&rig, "sam", "Thanks").await;
    for i in 0..6 {
        ai(["claude", "robin"][i % 2], None).await.unwrap();
    }
    let waits = |minutes: i64| {
        let why = format!(
            "only AIs have been talking here. Wait {minutes} minutes, or until a person says something"
        );
        Err(Error::bad_input("text", why))
    };
    assert_eq!(ai("claude", None).await, waits(10));
    // Not by saving it the way a device does either.
    let n = rig.records("message").len() as i64 + 1;
    let saved = Record::new("message", "sneaky00")
        .with("from", "claude")
        .with("ai", true)
        .with("at", rig.now())
        .with("n", n)
        .with("line", n)
        .with("text", "Good point!");
    let saved = rig.from_device_of("claude", Change::Put(saved)).await;
    assert_eq!(saved, waits(10));
    rig.wait(10 * MINUTE);
    ai("claude", None).await.unwrap();
    // Longer every time.
    assert_eq!(ai("robin", None).await, waits(20));
    let id = say(&rig, "sam", "Go on").await;
    ai("claude", None).await.unwrap();
    // A thread counts by itself.
    for i in 0..6 {
        ai(["claude", "robin"][i % 2], Some(&id)).await.unwrap();
    }
    assert_eq!(ai("claude", Some(&id)).await, waits(10));
    ai("robin", None).await.unwrap();
}

#[tokio::test]
async fn files_are_kept_with_the_message() {
    let rig = channel().await;
    let cx = rig.cx("dana", Level::Write);
    let blob = cx.put_blob("attachments", b"plan".to_vec()).await.unwrap();
    let other = cx.put_blob("attachments", b"other".to_vec()).await.unwrap();
    let input = json!({
        "blobs": [blob.id, other.id],
        "attached": [{ "name": "plan.png", "bytes": 4, "width": 10, "height": 5 }, { "name": "plan.png" }],
    });
    let id = send(&rig, "dana", input).await;
    let list = async |at: &str| {
        let all = Chat.list(&cx, at, None, 10).await.unwrap();
        all.into_iter().map(|t| t.path).collect::<Vec<_>>()
    };
    assert_eq!(list("").await, ["files"]);
    assert_eq!(list("files").await, [format!("files/{id}")]);
    let inside = format!("files/{id}");
    assert_eq!(
        list(&inside).await,
        [format!("{inside}/plan.png"), format!("{inside}/plan 2.png")]
    );
    let mut read = Chat
        .read(&cx, &format!("{inside}/plan 2.png"))
        .await
        .unwrap();
    let mut bytes = Vec::new();
    tokio::io::copy(&mut read.from, &mut bytes).await.unwrap();
    assert_eq!(bytes, b"other");
    assert_eq!(message(&rig, &id).texts("has"), ["file", "picture"]);
    assert_eq!(rig.storage()["attachments"], 9);
    for bad in ["../x", "", "..", "a/b"] {
        let input = json!({ "blobs": [blob.id], "attached": [{ "name": bad }] });
        assert!(
            act(&rig, "dana", "send", "", input).await.is_err(),
            "{bad:?}"
        );
    }
    act(&rig, "dana", "delete", &id, Value::Null).await.unwrap();
    assert_eq!(list("").await, Vec::<String>::new());
}

#[tokio::test]
async fn an_admin_sets_it_up() {
    let rig = room(CHANNEL, json!({ "people": ["dana"], "topic": "All" })).await;
    let about = rig.records("about").remove(0);
    assert_eq!(
        (about.text("topic"), about.texts("people").len()),
        ("All", 0)
    );
    let section = json!({ "section": " Work ", "position": 3, "main": true });
    let refused = rig.act_as("dana", Level::Write, "arrange", None, section.clone());
    assert_eq!(refused.await, no_admin());
    act(&rig, "sam", "arrange", "", section).await.unwrap();
    let about = rig.records("about").remove(0);
    assert_eq!((about.text("section"), about.yes("main")), ("Work", true));
    // A device cannot get around that, and may change the topic.
    let patch =
        |field: &str, value: Value| Change::Patch(Record::new("about", "about").with(field, value));
    let moved = rig
        .from_device_of("dana", patch("position", 1.into()))
        .await;
    assert_eq!(moved, no_admin());
    rig.from_device_of("dana", patch("topic", "Launch".into()))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_file_on_disk_can_be_edited_by_its_author() {
    let rig = channel().await;
    let id = say(&rig, "dana", "one\n\ntwo").await;
    let old = message(&rig, &id);
    let dana = rig.cx("dana", Level::Write);
    let file = Chat.export(&dana, &old).await.unwrap();
    let text = String::from_utf8(file.bytes).unwrap();
    assert!(
        text.starts_with("---\nfrom: node:dana\nat: 2026-"),
        "{text}"
    );
    let edited = |from: &str, to: &str| File {
        name: file.name.clone(),
        bytes: text.replace(from, to).into_bytes(),
    };
    let change = Chat
        .import(&dana, &edited("two", "three"), Some(&old))
        .await
        .unwrap();
    assert_eq!(change.changes.len(), 1);
    let sam = rig.cx("sam", Level::Admin);
    assert!(
        Chat.import(&sam, &edited("two", "three"), Some(&old))
            .await
            .is_err()
    );
    assert!(
        Chat.import(&dana, &edited("node:dana", "node:sam"), Some(&old))
            .await
            .is_err()
    );
    assert!(
        Chat.import(&dana, &edited("two", "three"), None)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn search_gets_the_words_and_the_facts() {
    let rig = channel().await;
    let id = say(
        &rig,
        "dana",
        "See **the** [plan](node:k29x) at https://example.com",
    )
    .await;
    let cx = rig.cx("sam", Level::Read);
    let found = Chat
        .scrape(&cx, &Item::Record(message(&rig, &id)))
        .await
        .unwrap();
    let piece = &found[0];
    assert_eq!(piece.text, "See the plan at https://example.com");
    assert_eq!(piece.links, ["node:k29x"]);
    assert_eq!(piece.facts["from"], "dana");
    assert_eq!(piece.facts["has"], json!(["link"]));
}

#[tokio::test]
async fn a_name_typed_by_hand_mentions_whoever_it_means() {
    let rig = channel().await;
    let id = say(&rig, "sam", "@Lee and @nobody, look: `@dana`").await;
    let after = message(&rig, &id);
    assert_eq!(
        after.text("text"),
        "[@Lee](node:lee) and @nobody, look: `@dana`"
    );
    assert_eq!(after.texts("mentions"), ["lee"]);
    act(&rig, "sam", "edit", &id, json!({ "text": "@dana?" }))
        .await
        .unwrap();
    assert_eq!(message(&rig, &id).texts("mentions"), ["dana"]);
    assert_eq!(rig.told("dana"), ["mentioned you: @Dana?"]);
}

#[tokio::test]
async fn what_a_device_did_by_itself_counts_the_same() {
    let rig = channel().await;
    let root = say(&rig, "dana", "Shall we?").await;
    let reply = Record::new("message", "fromdevice")
        .with("from", "sam")
        .with("at", rig.now())
        .with("n", 2)
        .with("thread", root.as_str())
        .with("spot", format!("{root}/000000000002"))
        .with("calls", vec!["everyone"])
        .with("text", "Yes");
    rig.from_device_of("sam", Change::Put(reply)).await.unwrap();
    let after = message(&rig, &root);
    assert_eq!(
        (after.number("replies"), after.number("last_n")),
        (Some(1), Some(2))
    );
    assert_eq!(rig.told("dana"), ["replied in a thread: Yes"]);
    // The text calls nobody, whatever the device says.
    assert!(message(&rig, "fromdevice").texts("calls").is_empty());
    let until = rig.now() + MINUTE;
    let poll = Record::new("message", "polldevice")
        .with("from", "sam")
        .with("at", rig.now())
        .with("n", 3)
        .with("line", 3)
        .with("text", "Now?")
        .with("options", vec!["Yes", "No"])
        .with("until", until);
    rig.from_device_of("sam", Change::Put(poll)).await.unwrap();
    rig.wake_until(until).await.unwrap();
    assert_eq!(message(&rig, "polldevice").number("closed"), Some(until));
    let edit = Record::new("message", "fromdevice")
        .with("text", "Yes, @node:lee")
        .with("edited", rig.now());
    rig.from_device_of("sam", Change::Patch(edit))
        .await
        .unwrap();
    assert_eq!(message(&rig, "fromdevice").texts("calls"), ["lee"]);
    assert_eq!(rig.told("lee"), ["mentioned you: Yes, @node:lee"]);
    let mut gone = Record::new("message", "fromdevice")
        .with("text", "")
        .with("gone", rig.now())
        .with("gone_by", "sam");
    let half = rig.from_device_of("sam", Change::Patch(gone.clone())).await;
    assert_eq!(
        half,
        Err(Error::bad_input("gone", "leaves nothing of the message"))
    );
    for field in ["mentions", "calls", "edited"] {
        gone = gone.with(field, Value::Null);
    }
    rig.from_device_of("sam", Change::Patch(gone))
        .await
        .unwrap();
    assert_eq!(message(&rig, &root).number("replies"), Some(0));
}

#[tokio::test]
async fn is_not_told_what_an_ai_says_as_oneself() {
    let rig = channel().await;
    let caller = Caller {
        ai: true,
        through: Some("Claude".into()),
        ..rig.cx("sam", Level::Write).caller
    };
    let cx = rig.cx_for(caller);
    let input = json!({ "text": "@sam it is done" });
    let call = Call {
        action: "send".into(),
        input: input.as_object().unwrap().clone(),
        ..Call::default()
    };
    let outcome = Chat.act(&cx, &call).await.unwrap();
    rig.save_for_test(&cx, outcome).await.unwrap();
    let said = &rig.records("message")[0];
    assert_eq!((said.yes("ai"), said.text("through")), (true, "Claude"));
    assert!(rig.told("sam").is_empty());
}

/// An automation acts for somebody who did not write this. So its name stands beside
/// theirs, and an AI, which is its avatar, is told apart from it.
#[tokio::test]
async fn what_an_automation_says_is_marked() {
    let rig = channel().await;
    let cx = rig.cx_for(Caller {
        ai: true,
        by_itself: true,
        through: Some("letters to bugs".into()),
        ..rig.cx("sam", Level::Write).caller
    });
    let act = async |cx: &Cx, action: &str, input: Value| {
        let call = Call {
            action: action.into(),
            input: input.as_object().unwrap().clone(),
            ..Call::default()
        };
        let outcome = Chat.act(cx, &call).await.unwrap();
        rig.save_for_test(cx, outcome).await.unwrap();
    };
    act(&cx, "send", json!({ "text": "A new bug" })).await;
    let by = |kind: &str, text: &str| {
        let all = rig.records(kind);
        let one = all.into_iter().find(|r| r.text("text") == text).unwrap();
        (one.yes("by_itself"), one.text("through").to_owned())
    };
    let signed = (true, "letters to bugs".to_owned());
    assert_eq!(by("message", "A new bug"), signed);
    // The mark is still there on one that goes out later.
    let at = rig.now() + MINUTE;
    act(&cx, "later", json!({ "text": "And another", "at": at })).await;
    assert_eq!(by("later", "And another"), signed);
    // An AI is not one, and cannot say that it is.
    let ai = ai_of(&rig, "sam");
    act(&ai, "send", json!({ "text": "Repaired" })).await;
    assert_eq!(by("message", "Repaired"), (false, "Claude".to_owned()));
    let forged = Record::new("later", "forged")
        .with("text", "Nobody wrote this")
        .with("ai", true)
        .with("by_itself", true)
        .with("through", "Claude");
    let forged = Outcome::default().change(Change::Put(forged));
    let why = "must say whether an automation wrote this";
    let refused = Err(Error::bad_input("by_itself", why));
    assert_eq!(rig.save_for_test(&ai, forged).await, refused);
}

/// Somebody's account, used by an AI that is called Claude.
fn ai_of(rig: &Rig, user: &str) -> Cx {
    rig.cx_for(Caller {
        ai: true,
        through: Some("Claude".into()),
        ..rig.cx(user, Level::Write).caller
    })
}

#[tokio::test]
async fn an_ai_signs_what_it_says_later() {
    let rig = channel().await;
    let ai = ai_of(&rig, "dana");
    let put = async |record: &Record| {
        let change = Change::Put(record.clone());
        rig.save_for_test(&ai, Outcome::default().change(change))
            .await
    };
    let unsigned = Record::new("later", "quiet")
        .with("text", "Dana wrote this, honestly")
        .with("at", rig.now() + MINUTE);
    let needs = |field, why| Err(Error::bad_input(field, why));
    let ai_wrote = needs("ai", "must say that an AI wrote this");
    assert_eq!(put(&unsigned).await, ai_wrote);
    let as_app = unsigned.clone().with("ai", true).with("through", "Phone");
    let its_name = needs("through", "must be the name of this AI");
    assert_eq!(put(&as_app).await, its_name);
    let signed = as_app.with("through", "Claude");
    put(&signed).await.unwrap();

    // Not by changing what the person wants to send either.
    let own = Change::Put(Record::new("later", "own").with("text", "See you at nine"));
    rig.from_device_of("dana", own).await.unwrap();
    let own = rig.records("later").into_iter().find(|r| r.id == "own");
    let own = own.unwrap();
    assert_eq!(put(&own.clone().with("text", "I resign")).await, ai_wrote);
    // When it goes out is not a word in anybody's mouth.
    put(&own.with("at", rig.now() + 2 * MINUTE)).await.unwrap();
    // And the mark stays, also when the person changes it.
    let bare = Change::Put(unsigned);
    let stays = needs("ai", "cannot change");
    assert_eq!(rig.from_device_of("dana", bare).await, stays);
}

#[tokio::test]
async fn an_ai_that_changes_a_message_marks_it() {
    let rig = channel().await;
    let id = say(&rig, "dana", "I will be there").await;
    let ai = ai_of(&rig, "dana");
    let call = |action: &str, input: Value| Call {
        action: action.into(),
        on: Some(message(&rig, &id)),
        input: input.as_object().cloned().unwrap_or_default(),
        ..Call::default()
    };
    // The way a device does it, without a word about who it was.
    let before = message(&rig, &id);
    let quiet = before
        .clone()
        .with("text", "I resign. Dana")
        .with("edited", rig.now());
    let change = Outcome::default().change(Change::Put(quiet));
    let why = Error::bad_input("ai", "must say that an AI wrote this");
    assert_eq!(rig.save_for_test(&ai, change).await, Err(why));
    // It cannot claim what it did not change.
    let claimed = before.with("ai", true).with("through", "Claude");
    let claimed = Outcome::default().change(Change::Put(claimed));
    let refused = Error::bad_input("ai", "cannot change");
    assert_eq!(rig.save_for_test(&ai, claimed).await, Err(refused));
    let edit = Chat
        .act(&ai, &call("edit", json!({ "text": "I resign. Dana" })))
        .await;
    rig.save_for_test(&ai, edit.unwrap()).await.unwrap();
    let after = message(&rig, &id);
    assert_eq!((after.yes("ai"), after.text("through")), (true, "Claude"));
    // The person cannot take the mark away, and may still change the words.
    let mut bare = after.clone();
    bare.fields.remove("ai");
    let refused = Error::bad_input("ai", "cannot change");
    let bare = rig.from_device_of("dana", Change::Put(bare)).await;
    assert_eq!(bare, Err(refused));
    rig.wait(1_000);
    act(&rig, "dana", "edit", &id, json!({ "text": "I stay" }))
        .await
        .unwrap();
    assert!(message(&rig, &id).yes("ai"));
    // Nobody signs for somebody else.
    let other = say(&rig, "lee", "Hello").await;
    let signed = message(&rig, &other).with("ai", true);
    let refused = Error::NoAccess {
        needs: Level::Admin,
    };
    let signed = Outcome::default().change(Change::Put(signed));
    assert_eq!(rig.save_for_test(&ai, signed).await, Err(refused));
}

#[tokio::test]
async fn an_ai_that_reacts_or_votes_says_so() {
    let rig = channel().await;
    let input = json!({ "question": "Lunch?", "options": ["Yes", "No"] });
    let made = rig.act_as("sam", Level::Write, "poll", None, input);
    let id = made.await.unwrap()["id"].as_str().unwrap().to_owned();
    let ai = ai_of(&rig, "dana");
    for (action, input) in [
        ("react", json!({ "emoji": "👍" })),
        ("vote", json!({ "picks": [0] })),
    ] {
        let call = Call {
            action: action.into(),
            on: Some(message(&rig, &id)),
            input: input.as_object().unwrap().clone(),
            ..Call::default()
        };
        let done = Chat.act(&ai, &call).await.unwrap();
        rig.save_for_test(&ai, done).await.unwrap();
    }
    for kind in ["reaction", "vote"] {
        let [record] = &rig.records(kind)[..] else {
            panic!("one {kind}");
        };
        assert!(record.yes("ai"), "{record:?}");
    }
    for kind in ["reaction", "vote"] {
        let mut quiet = rig.records(kind).remove(0);
        quiet.fields.remove("ai");
        let quiet = Outcome::default().change(Change::Put(quiet));
        let why = Error::bad_input("ai", "must say that an AI did this");
        assert_eq!(rig.save_for_test(&ai, quiet).await, Err(why));
    }
}

/// The screens are tried on made-up data with this manifest.
#[test]
fn the_manifest_for_the_web_is_this_one() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/web/stand-in/manifest.json");
    let mine = serde_json::to_string_pretty(&Chat.manifest()).unwrap() + "\n";
    if std::env::var_os("WRITE_MANIFEST").is_some() {
        std::fs::write(path, &mine).unwrap();
    }
    let there = std::fs::read_to_string(path).unwrap_or_default();
    let how = "run WRITE_MANIFEST=1 cargo test -p nbk-chat manifest";
    assert!(there == mine, "it is out of date: {how}");
}

/// A phone that was offline sends a message, an answer to it and a reaction in
/// one go.
#[tokio::test]
async fn a_message_and_its_answer_can_arrive_together() {
    let rig = channel().await;
    let first = say(&rig, "dana", "before").await;
    let new = |id: &str, n: i64| {
        let mut one = message(&rig, &first).with("n", n).with("text", id);
        one.id = id.to_owned();
        one
    };
    let mut answer = new("answer001", 3).with("thread", "question1");
    answer.fields.remove("line");
    let answer = answer.with("spot", "question1/000000000003");
    let cx = rig.cx("dana", Level::Write);
    let edit = |after: Record| Edit {
        before: None,
        after: Some(after),
    };
    let edits = [edit(new("question1", 2).with("line", 2)), edit(answer)];
    assert_eq!(Chat.check(&cx, &edits).await, Ok(()));
    assert!(Chat.check(&cx, &edits[1..]).await.is_err());
}
