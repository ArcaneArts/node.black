//! Messages from another service: they carry a name, and never speak for
//! somebody here.

use nbk_chat::{CHANNEL, Chat};
use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;

async fn channel() -> Rig {
    let rig = Rig::create(Arc::new(Chat), CHANNEL, Value::Null)
        .await
        .unwrap();
    rig.give("sam", Some(Level::Admin));
    rig.give("dana", Some(Level::Write));
    rig.give("lee", Some(Level::Read));
    rig
}

fn old(n: i64, text: &str) -> Value {
    json!({ "id": format!("old{n:05}"), "name": "Kim Park", "at": n * 1000, "text": text })
}

async fn bring(rig: &Rig, user: &str, messages: Value) -> Result<Value> {
    let input = json!({ "service": "Slack", "messages": messages });
    rig.act_as(user, Level::Write, "bring_in", None, input)
        .await
}

fn message(rig: &Rig, id: &str) -> Record {
    let mut all = rig.records("message").into_iter();
    all.find(|m| m.id == id).unwrap()
}

async fn unread(rig: &Rig, user: &str) -> Vec<u64> {
    let all = Chat.stats(&rig.cx(user, Level::Read)).await.unwrap();
    all.iter().map(|stat| stat.count).collect()
}

fn why<T: std::fmt::Debug>(done: Result<T>) -> String {
    done.unwrap_err().to_string()
}

#[tokio::test]
async fn they_come_with_a_name_and_a_time() {
    let rig = channel().await;
    let mut reply = old(2, "Yes, @everyone");
    reply["thread"] = "old00001".into();
    let mut also = old(3, "Really");
    (also["thread"], also["also"]) = ("old00001".into(), true.into());
    let done = bring(
        &rig,
        "dana",
        json!([old(1, "Lunch?"), reply, also, old(4, "Bye")]),
    )
    .await;
    assert_eq!(done, Ok(json!({ "added": 4, "there": 0, "n": 4 })));

    let first = message(&rig, "old00001");
    assert_eq!(first.text("from"), "dana");
    assert_eq!(
        first.fields["brought"],
        json!({ "name": "Kim Park", "service": "Slack" })
    );
    assert_eq!(
        (first.number("at"), first.number("n")),
        (Some(1000), Some(1))
    );
    assert_eq!(
        (first.number("replies"), first.number("last_n")),
        (Some(2), Some(3))
    );
    // Whoever brought it in was not in that thread.
    assert!(!first.fields.contains_key("people"));
    let reply = message(&rig, "old00002");
    assert_eq!(
        (reply.number("line"), reply.text("spot")),
        (None, "old00001/000000000002")
    );
    // The others there were called, and nobody here.
    assert!(!reply.fields.contains_key("calls"));
    assert_eq!(message(&rig, "old00003").number("line"), Some(3));

    // Nobody is told, and nothing is new.
    for user in ["sam", "dana", "lee"] {
        assert!(rig.told(user).is_empty(), "{user} was told");
        assert_eq!(unread(&rig, user).await, [0, 0, 0], "{user}");
    }
    assert_eq!(
        rig.activity().last().unwrap(),
        "brought in 4 messages from Slack"
    );
}

/// An import that was cut off sends its last messages again.
#[tokio::test]
async fn the_same_ones_again_change_nothing() {
    let rig = channel().await;
    bring(&rig, "dana", json!([old(1, "a"), old(2, "b")]))
        .await
        .unwrap();
    let again = bring(&rig, "dana", json!([old(1, "a"), old(2, "b"), old(3, "c")])).await;
    assert_eq!(again, Ok(json!({ "added": 1, "there": 2, "n": 3 })));
    assert_eq!(rig.records("message").len(), 3);
    let lines = rig.activity().len();
    let again = bring(&rig, "dana", json!([old(3, "c")])).await;
    assert_eq!(again, Ok(json!({ "added": 0, "there": 1, "n": 3 })));
    assert_eq!(rig.activity().len(), lines);
    // Twice in one go counts once.
    bring(&rig, "dana", json!([old(4, "d"), old(4, "e")]))
        .await
        .unwrap();
    assert_eq!(message(&rig, "old00004").text("text"), "d");
    // Somebody else's import is another one.
    assert!(why(bring(&rig, "sam", json!([old(1, "a")])).await).contains("another message"));
}

#[tokio::test]
async fn nobody_speaks_for_somebody_here() {
    let rig = channel().await;
    for text in ["Hi [@Sam](node:sam)", "Hi @node:sam"] {
        let done = bring(&rig, "dana", json!([old(1, text)])).await;
        assert!(why(done).contains("mentions somebody here"), "{text}");
    }
    bring(&rig, "dana", json!([old(1, "I agree")]))
        .await
        .unwrap();
    let id = "old00001";
    // Not even whoever brought it in can change the words.
    for user in ["dana", "sam"] {
        let text = json!({ "text": "I do not agree" });
        let done = rig.act_as(user, Level::Admin, "edit", Some(id), text).await;
        assert!(why(done).contains("stays as it was"), "{user}");
    }
    // Nor a device, in any way.
    let now = message(&rig, id);
    let other = json!({ "name": "Sam", "service": "Slack" });
    let mut without = now.clone();
    without.fields.remove("brought");
    let mut new = now.clone().with("n", 2).with("line", 2);
    new.id = "new00001".into();
    for (what, change) in [
        ("another name", now.clone().with("brought", other.clone())),
        (
            "other words",
            now.clone().with("text", "No").with("edited", 5),
        ),
        ("no name", without),
        ("a new one", new),
    ] {
        let done = rig.from_device_of("dana", Change::Put(change)).await;
        assert!(done.is_err(), "{what} went through");
    }
    let own = rig.act_as(
        "dana",
        Level::Write,
        "send",
        None,
        json!({ "text": "mine", "id": "mine00001" }),
    );
    own.await.unwrap();
    let own = Record::new("message", "mine00001").with("brought", other);
    let done = rig.from_device_of("dana", Change::Patch(own)).await;
    assert!(done.is_err(), "it was added to a message of their own");
    assert_eq!(message(&rig, id), now);
    // It can go, though.
    rig.act_as("dana", Level::Write, "delete", Some(id), Value::Null)
        .await
        .unwrap();
    assert_eq!(message(&rig, id).text("text"), "");
}

#[tokio::test]
async fn people_go_on_talking_below() {
    let rig = channel().await;
    bring(&rig, "dana", json!([old(1, "Lunch?")]))
        .await
        .unwrap();
    // Answering old words tells nobody that they were answered.
    let input = json!({ "text": "Late", "thread": "old00001", "answers": "old00001" });
    rig.act_as("sam", Level::Write, "send", None, input)
        .await
        .unwrap();
    let told = rig.told("dana");
    assert!(
        told.iter().all(|told| !told.contains("answered")),
        "{told:?}"
    );
    assert_eq!(message(&rig, "old00001").texts("people"), ["sam"]);
    // The rest of an import still arrives.
    let done = bring(&rig, "dana", json!([old(2, "Older")])).await;
    assert_eq!(done.unwrap()["added"], 1);
}

#[tokio::test]
async fn old_words_do_not_go_below_new_ones() {
    let rig = channel().await;
    let hello = json!({ "text": "Hello" });
    rig.act_as("sam", Level::Write, "send", None, hello)
        .await
        .unwrap();
    let done = bring(&rig, "dana", json!([old(1, "Older")])).await;
    assert!(why(done).contains("a channel of their own"));
}

#[tokio::test]
async fn what_makes_no_sense_is_refused() {
    let rig = channel().await;
    let with = |field: &str, value: Value| {
        let mut one = old(1, "a");
        one[field] = value;
        json!([one])
    };
    for (messages, says) in [
        (json!([]), "1 to 500"),
        (Value::Null, "messages"),
        (with("id", "UP".into()), "8 to 40"),
        (with("name", "".into()), "needs a name"),
        (with("name", "a\nb".into()), "needs a name"),
        (with("name", "x".repeat(101).into()), "longer than 100"),
        (with("text", "".into()), "is empty"),
        (with("text", "x".repeat(20_001).into()), "longer than"),
        (with("at", (i64::MAX).into()), "has passed"),
        (with("at", Value::Null), "has passed"),
        (with("thread", "nowhere1".into()), "is not there"),
        (
            with("reactions", json!([{ "emoji": "👍", "count": 0 }])),
            "wrong count",
        ),
        (
            with("reactions", json!([{ "emoji": "", "count": 1 }])),
            "needs a name",
        ),
    ] {
        let done = why(bring(&rig, "dana", messages.clone()).await);
        assert!(done.contains(says), "{messages}: {done}");
    }
    assert!(rig.records("message").is_empty());
}
