//! On the real core: its access rules, its personal records, and what it does
//! when several people send at the same moment.

mod stage;

use nbk_chat::Chat;
use nbk_core::Accounts as _;
use nbk_core::{Error, Level};
use nbk_driver::{
    Call, Cx, Driver, Edit, Fields, Manifest, Outcome, Query, Value, async_trait, json,
};
use stage::{NOW, Stage, call, send};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The chat driver, which holds still the first time somebody sends "Late":
/// after it chose a number, until somebody else's message is saved.
#[derive(Default)]
struct Slow {
    holds: AtomicBool,
}

#[async_trait]
impl Driver for Slow {
    fn manifest(&self) -> Manifest {
        Chat.manifest()
    }
    async fn create(&self, cx: &Cx, input: Fields) -> nbk_driver::Result<Outcome> {
        Chat.create(cx, input).await
    }
    async fn act(&self, cx: &Cx, call: &Call) -> nbk_driver::Result<Outcome> {
        let outcome = Chat.act(cx, call).await;
        if call.input["text"] == "Late" && !self.holds.swap(true, Ordering::SeqCst) {
            while cx.count(&Query::of("message", 0)).await? == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        outcome
    }
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> nbk_driver::Result<()> {
        Chat.check(cx, edits).await
    }
    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> nbk_driver::Result<Outcome> {
        let outcome = Chat.run(cx, runner, memo).await;
        if runner == "later" && !self.holds.swap(true, Ordering::SeqCst) {
            while cx.count(&Query::of("message", 0)).await? == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        outcome
    }
}

/// What goes out by itself waits its turn as well. With the same number, whoever
/// has read the other one would never hear of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_for_later_never_gets_a_number_that_is_taken() {
    let slow = Arc::new(Slow::default());
    let stage = Arc::new(Stage::with(slow.clone()).await);
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    let later = json!({ "text": "By itself", "at": NOW });
    let later = call(&at, "later", Value::Null, later);
    stage.ok(&stage.sam, "call", later).await;
    let tree = stage.tree.clone();
    let tending = tokio::spawn(async move { tree.tend().await });
    while !slow.holds.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stage.ok(&stage.dana, "call", send(&at, "Early")).await;
    let all = loop {
        let all = stage.all(&stage.dana, &at, "message").await.unwrap();
        if all.len() > 1 {
            break all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    tending.abort();
    let said: Vec<_> = all
        .iter()
        .map(|m| (m["fields"]["text"].clone(), m["fields"]["n"].clone()))
        .collect();
    let (early, late) = ((json!("Early"), json!(1)), (json!("By itself"), json!(2)));
    assert_eq!(said, [early, late]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn nobody_is_refused_when_everybody_sends_at_once() {
    let stage = Arc::new(Stage::new().await);
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    stage.share(&stage.dana, &at, "lee", "write").await;
    let mut writers = Vec::new();
    for w in 0..6 {
        let (stage, at) = (stage.clone(), at.clone());
        writers.push(tokio::spawn(async move {
            let who = [&stage.dana, &stage.sam, &stage.lee][w % 3].clone();
            let mut refused = Vec::new();
            for i in 0..20 {
                let sent = stage
                    .run(&who, "call", send(&at, &format!("{w}: {i}")))
                    .await;
                refused.extend(sent.err().map(|e| e.to_string()));
            }
            refused
        }));
    }
    let mut refused = Vec::new();
    for writer in writers {
        refused.extend(writer.await.unwrap());
    }
    assert_eq!(refused, Vec::<String>::new());
    let all = stage.all(&stage.dana, &at, "message").await.unwrap();
    let numbers: Vec<_> = all
        .iter()
        .filter_map(|m| m["fields"]["n"].as_i64())
        .collect();
    assert_eq!(numbers, (1..=120).collect::<Vec<_>>());
    // What each of them wrote stays in the order they wrote it.
    for w in 0..6 {
        let texts = all.iter().filter_map(|m| m["fields"]["text"].as_str());
        let mine: Vec<_> = texts.filter(|t| t.starts_with(&format!("{w}: "))).collect();
        let sent: Vec<_> = (0..20).map(|i| format!("{w}: {i}")).collect();
        assert_eq!(mine, sent);
    }
}

/// Somebody else is faster, after a number was chosen and before it was checked.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_comes_second_gets_the_next_number() {
    let slow = Arc::new(Slow::default());
    let stage = Arc::new(Stage::with(slow.clone()).await);
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    let late = tokio::spawn({
        let (stage, at) = (stage.clone(), at.clone());
        async move { stage.run(&stage.sam, "call", send(&at, "Late")).await }
    });
    while !slow.holds.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stage.ok(&stage.dana, "call", send(&at, "Early")).await;
    let late = late.await.unwrap().expect("Late was refused");
    assert_eq!(late["reply"]["n"], 2);
    let all = stage.all(&stage.dana, &at, "message").await.unwrap();
    let said: Vec<_> = all.iter().map(|m| m["fields"]["text"].clone()).collect();
    assert_eq!(said, ["Early", "Late"]);
}

/// Sam names the conversation after the others. For Lee that is Lee's own name.
#[tokio::test(flavor = "multi_thread")]
async fn everybody_sees_a_conversation_under_the_names_of_the_others() {
    let stage = Stage::new().await;
    let new = json!({
        "in": "/avatars/sam", "name": "lee, Dana", "kind": "direct", "input": { "people": ["lee", "dana"] }
    });
    let made = stage.ok(&stage.sam, "create", new).await;
    let at = made["entry"]["ref"].as_str().unwrap().to_owned();
    let dana = stage.ok(&stage.sam, "avatars", json!({})).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["name"] == "Dana")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    stage.share(&stage.sam, &at, "lee", "write").await;
    stage.share(&stage.sam, &at, &dana, "write").await;
    // Nobody is told that something was shared. What is said is the notice.
    let notices = async |who| stage.ok(who, "notices", json!({})).await["items"].clone();
    assert_eq!(notices(&stage.lee).await, json!([]));
    stage
        .ok(&stage.sam, "call", send(&at, "The bell is polished"))
        .await;
    let name = async |who| stage.ok(who, "get", json!({ "ref": at })).await["name"].clone();
    assert_eq!(name(&stage.lee).await, "Dana, sam");
    assert_eq!(name(&stage.dana).await, "lee, sam");
    // Sam finds it by its path.
    assert_eq!(name(&stage.sam).await, "lee, Dana");
    let found = stage.ok(&stage.lee, "find", json!({ "kind": "direct" }));
    assert_eq!(found.await["items"][0]["name"], "Dana, sam");
    let told = &notices(&stage.lee).await[0];
    let said = &told["said"];
    assert_eq!(told["name"], "Dana, sam");
    assert_eq!(told["who"]["user"]["name"], "sam");
    assert_eq!(
        (&said["text"], &said["values"]["text"]),
        (&json!("{text}"), &json!("The bell is polished"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_message_is_closed_to_whoever_runs_the_organization() {
    let stage = Stage::new().await;
    let people = json!({ "people": ["lee"] });
    let at = stage
        .make(&stage.sam, "/avatars/sam", "direct", people)
        .await;
    stage.share(&stage.sam, &at, "lee", "write").await;
    stage
        .ok(&stage.sam, "call", send(&at, "Just between us"))
        .await;
    stage.ok(&stage.lee, "call", send(&at, "Yes")).await;
    assert_eq!(
        stage.all(&stage.lee, &at, "message").await.unwrap().len(),
        2
    );
    let needs = Level::Read;
    let refused = stage.all(&stage.dana, &at, "message").await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    let refused = stage.run(&stage.dana, "call", send(&at, "Hello")).await;
    assert!(refused.is_err(), "{refused:?}");

    // A limited folder would not do: Admins from above still come in.
    let limited = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &limited, "sam", "admin").await;
    let limit = json!({ "ref": limited, "on": true });
    stage.ok(&stage.sam, "limit", limit).await;
    stage
        .ok(&stage.sam, "call", send(&limited, "Not so private"))
        .await;
    assert_eq!(
        stage
            .all(&stage.dana, &limited, "message")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_and_messages_for_later_are_private() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    stage.share(&stage.dana, &at, "lee", "read").await;
    for text in ["One", "Two", "Three"] {
        stage.ok(&stage.sam, "call", send(&at, text)).await;
    }
    let read = call(&at, "read", Value::Null, json!({ "to": 2 }));
    stage.ok(&stage.lee, "call", read).await;
    let unread = [
        stage.unread(&stage.sam, &at).await,
        stage.unread(&stage.lee, &at).await,
        stage.unread(&stage.dana, &at).await,
    ];
    assert_eq!(unread, [0, 1, 3]);
    let later = json!({ "text": "A surprise for Lee", "at": NOW + 60_000 });
    let later = call(&at, "later", Value::Null, later);
    stage.ok(&stage.sam, "call", later).await;
    for kind in ["later", "read"] {
        let seen = stage.all(&stage.dana, &at, kind).await.unwrap();
        assert_eq!(seen, Vec::<Value>::new(), "{kind}");
    }
    assert_eq!(stage.all(&stage.sam, &at, "later").await.unwrap().len(), 1);
}

/// Sam writes something for later and leaves the avatar. Whoever comes to it does the
/// same. Nothing of the first one is said in the name of the second.
#[tokio::test(flavor = "multi_thread")]
async fn what_somebody_wrote_for_later_is_not_sent_for_the_next_one() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    let later = |text: &str| {
        let later = json!({ "text": text, "at": NOW });
        call(&at, "later", Value::Null, later)
    };
    stage.ok(&stage.sam, "call", later("I quit")).await;
    let next = json!({ "name": "Next" });
    stage.ok(&stage.sam, "add_avatar", next).await;
    let to = json!({ "way": "person", "to": "next" });
    stage.ok(&stage.sam, "take_way_in", to).await;
    let other = stage.comes_to("sam").await;
    stage.tend().await;
    stage.ok(&other, "call", later("Good morning")).await;
    stage.tend().await;
    let said = stage.all(&stage.dana, &at, "message").await.unwrap();
    let said: Vec<_> = said.iter().map(|it| &it["fields"]["text"]).collect();
    assert_eq!(said, ["Good morning"]);
    // It is not lost, and says what became of it.
    let left = stage.all(&other, &at, "later").await.unwrap();
    let [left] = left.as_slice() else {
        panic!("{left:?}")
    };
    let why = left["fields"]["why"].as_str().unwrap();
    assert!(why.contains("does not use this avatar any more"), "{left}");
}

/// Two ways in to one avatar are not in each other's way. Each sends its own, once.
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_and_a_person_on_one_avatar_each_send_their_own_later() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    let ai = json!({ "name": "Claude", "kind": "mcp" });
    let ai = stage.ok(&stage.sam, "connect", ai).await["key"].clone();
    let ai = stage.tree.enter(ai.as_str().unwrap(), None).await.unwrap();
    for (who, text) in [(&ai, "By the AI"), (&stage.sam, "By Sam")] {
        let later = json!({ "text": text, "at": NOW });
        let later = call(&at, "later", Value::Null, later);
        stage.ok(who, "call", later).await;
    }
    for _ in 0..3 {
        stage.tend().await;
    }
    let said = stage.all(&stage.dana, &at, "message").await.unwrap();
    let mut said: Vec<_> = said
        .iter()
        .map(|it| it["fields"]["text"].as_str().unwrap())
        .collect();
    said.sort_unstable();
    assert_eq!(said, ["By Sam", "By the AI"]);
    let left = stage.all(&stage.sam, &at, "later").await.unwrap();
    assert_eq!(left, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_follower_reacts_and_does_not_write() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "lee", "read").await;
    let sent = stage
        .ok(&stage.dana, "call", send(&at, "We are open"))
        .await;
    let id = sent["reply"]["id"].clone();
    let react = call(&at, "react", id.clone(), json!({ "emoji": "🎉" }));
    stage.ok(&stage.lee, "call", react).await;
    let needs = Level::Write;
    let refused = stage.run(&stage.lee, "call", send(&at, "Hi")).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    // Not in somebody else's name either, with the changes of a device.
    stage.share(&stage.dana, &at, "lee", "write").await;
    let forged = json!({ "from": stage.dana.user, "at": NOW, "n": 2, "line": 2, "text": "I quit" });
    let put = json!({ "put": { "kind": "message", "id": "forged00", "fields": forged } });
    let merge = json!({ "ref": at, "base": 0, "changes": [put] });
    let needs = Level::Admin;
    let refused = stage.run(&stage.lee, "merge", merge).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
}

/// What somebody said, took back or answered is theirs. Undo is one more way to
/// change it, and it is open to everybody with Write.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_undoes_what_somebody_else_said() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    for user in ["sam", "lee"] {
        stage.share(&stage.dana, &at, user, "write").await;
    }
    let (sam, lee, dana) = (&stage.sam, &stage.lee, &stage.dana);
    let does = async |who, action, on: &Value, input| {
        stage
            .ok(who, "call", call(&at, action, on.clone(), input))
            .await
    };
    let undo = async |who, changes: &[&Value]| {
        let done = stage.ok(who, "undo", json!({ "changes": changes })).await;
        done["changes"].as_array().unwrap().len()
    };
    let texts = async || -> Vec<String> {
        let all = stage.all(dana, &at, "message").await.unwrap();
        let text = |one: &Value| one["fields"]["text"].as_str().unwrap().to_owned();
        all.iter().map(text).collect()
    };
    let none = Value::Null;

    let sent = does(sam, "send", &none, json!({ "text": "Give me a raise" })).await;
    let id = sent["reply"]["id"].clone();
    let edited = does(sam, "edit", &id, json!({ "text": "Never mind" })).await;
    assert_eq!(undo(lee, &[&edited["change"]]).await, 0);
    assert_eq!(texts().await, ["Never mind"]);
    let deleted = does(sam, "delete", &id, json!({})).await;
    assert_eq!(undo(lee, &[&deleted["change"]]).await, 0);
    assert_eq!(texts().await, [""]);

    // Nor that it was sent, nor hidden behind something of their own.
    let sent = does(sam, "send", &none, json!({ "text": "Soup at noon" })).await;
    assert_eq!(undo(lee, &[&sent["change"]]).await, 0);
    let own = does(lee, "send", &none, json!({ "text": "Me too" })).await;
    let both = [&own["change"], &deleted["change"], &sent["change"]];
    undo(lee, &both).await;
    assert_eq!(texts().await[..2], ["", "Soup at noon"]);

    // Whoever said it can, and so can an Admin.
    let soup = sent["reply"]["id"].clone();
    let edited = does(sam, "edit", &soup, json!({ "text": "Soup at one" })).await;
    assert_eq!(undo(sam, &[&edited["change"]]).await, 1);
    assert_eq!(texts().await[1], "Soup at noon");
    assert_eq!(undo(dana, &[&deleted["change"]]).await, 1);
    assert_eq!(texts().await[0], "Never mind");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_stays_once_the_poll_is_over() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    let poll = json!({ "question": "Fish or soup?", "options": ["Fish", "Soup"] });
    let poll = call(&at, "poll", Value::Null, poll);
    let poll = stage.ok(&stage.dana, "call", poll).await["reply"]["id"].clone();
    let vote = |picks: Value| call(&at, "vote", poll.clone(), json!({ "picks": picks }));
    let first = stage.ok(&stage.sam, "call", vote(json!([0]))).await;
    let second = stage.ok(&stage.sam, "call", vote(json!([1]))).await;
    let close = call(&at, "close", poll.clone(), json!({}));
    stage.ok(&stage.dana, "call", close).await;
    for made in [second, first] {
        let undo = json!({ "changes": [made["change"]] });
        let undone = stage.ok(&stage.sam, "undo", undo).await;
        assert_eq!(undone["changes"], json!([]));
    }
    let votes = stage.all(&stage.dana, &at, "vote").await.unwrap();
    assert_eq!(votes[0]["fields"]["picks"], json!([1]));
}

async fn in_call(stage: &Stage, who: &nbk_core::Caller, at: &str, op: &str) {
    let screen = who.user.to_string();
    let input = json!({ "ref": at, "screen": screen });
    stage.ok(who, op, input).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_leaves_one_line_and_counts_as_read() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "read").await;
    stage
        .ok(&stage.dana, "call", send(&at, "Shall we talk?"))
        .await;
    for who in [&stage.dana, &stage.sam] {
        in_call(&stage, who, &at, "join_call").await;
    }
    for who in [&stage.dana, &stage.sam] {
        in_call(&stage, who, &at, "leave_call").await;
    }
    stage.tend().await;
    stage.tend().await;
    let all = stage.all(&stage.sam, &at, "message").await.unwrap();
    assert_eq!(all.len(), 2, "{all:?}");
    let line = &all[1]["fields"];
    assert_eq!((&line["n"], &line["line"]), (&json!(2), &json!(2)));
    assert_eq!(line["from"], json!(stage.dana.user));
    let people = line["call"]["people"].as_array().unwrap().iter();
    let people: Vec<_> = people.map(|one| one["user"].clone()).collect();
    assert_eq!(people, [json!(stage.dana.user), json!(stage.sam.user)]);
    assert_eq!(stage.unread(&stage.sam, &at).await, 1);

    // Nobody can say so themselves, or change what it says.
    let made_up = json!({ "from": stage.dana.user, "at": NOW, "n": 3, "line": 3, "text": "", "call": { "started": 0 } });
    let put = json!([{ "put": { "kind": "message", "id": "madeupcall", "fields": made_up } }]);
    let rev = stage.ok(&stage.dana, "get", json!({ "ref": at })).await["inside"].clone();
    let merge = json!({ "ref": at, "base": rev, "changes": put });
    let merged = stage.run(&stage.dana, "merge", merge).await;
    let after = stage.all(&stage.sam, &at, "message").await.unwrap();
    assert_eq!(after.len(), 2, "{merged:?}");
    let id = all[1]["id"].clone();
    let edit = call(&at, "edit", id, json!({ "text": "We never spoke" }));
    assert!(stage.run(&stage.dana, "call", edit).await.is_err());

    // Somebody who waited alone in a channel leaves nothing.
    in_call(&stage, &stage.dana, &at, "join_call").await;
    in_call(&stage, &stage.dana, &at, "leave_call").await;
    stage.tend().await;
    assert_eq!(
        stage.all(&stage.dana, &at, "message").await.unwrap().len(),
        2
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_missed_a_call_is_told() {
    let stage = Stage::new().await;
    let people = json!({ "people": [stage.sam.user, stage.lee.user] });
    let at = stage
        .make(&stage.dana, "/avatars/dana", "direct", people)
        .await;
    for name in ["sam", "lee"] {
        stage.share(&stage.dana, &at, name, "write").await;
    }
    for who in [&stage.dana, &stage.sam] {
        in_call(&stage, who, &at, "join_call").await;
    }
    for who in [&stage.dana, &stage.sam] {
        in_call(&stage, who, &at, "leave_call").await;
    }
    stage.tend().await;
    let told = async |who| {
        let all = stage.ok(who, "notices", json!({})).await;
        let all = all["items"].as_array().unwrap().clone();
        all.into_iter()
            .filter(|one| one["said"]["id"] == "missed")
            .count()
    };
    assert_eq!(told(&stage.lee).await, 1);
    assert_eq!(told(&stage.sam).await, 0);
    assert_eq!(told(&stage.dana).await, 0);
}
