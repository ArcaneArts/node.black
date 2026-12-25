//! Who is told what, and who is not.

use crate::stage::Stage;
use nbk_core::{Accounts, Caller, Core, Error, Event, Level, Said, op};
use nbk_driver::{Value, json};

/// What somebody was told and has not seen, in words, newest first.
async fn told(stage: &Stage, who: &Caller) -> Vec<String> {
    let page = stage.ok(who, "notices", json!({ "unseen": true })).await;
    let all = page["items"].as_array().unwrap().iter();
    all.map(|it| {
        let said: Said = serde_json::from_value(it["said"].clone()).unwrap();
        let text = said.read(|value, _| value.as_str().unwrap_or("?").to_owned());
        match it["times"].as_i64() {
            Some(1) => text,
            times => format!("{text} ({times:?} times)"),
        }
    })
    .collect()
}

struct People {
    stage: Stage,
    sam: Caller,
    lee: Caller,
    ada: Caller,
    out: Caller,
    list: String,
}

/// Sam and Lee can open a list, Ada is its Admin, and one cannot open it.
async fn people() -> People {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let lee = stage.person("Lee").await;
    let ada = stage.person("Ada").await;
    let out = stage.person("Outsider").await;
    stage.make("/", "work", "folder").await;
    let list = stage.make("/work", "list", "list").await;
    for (user, level) in [("sam", "write"), ("lee", "read"), ("ada", "admin")] {
        stage.share(&list, user, level).await;
    }
    for who in [&sam, &lee, &ada, &stage.dana] {
        stage.ok(who, "see_notices", json!({})).await;
    }
    People {
        stage,
        sam,
        lee,
        ada,
        out,
        list,
    }
}

fn tell(list: &str, input: Value) -> Value {
    json!({ "ref": list, "action": "tell", "input": input })
}

const NEW: [&str; 1] = ["A boat is new"];
const QUIET: [&str; 0] = [];

#[tokio::test(flavor = "multi_thread")]
async fn a_notice_reaches_whom_it_is_for() {
    let People {
        stage,
        sam,
        lee,
        ada,
        out,
        list,
    } = people().await;
    let see_all = async || {
        for who in [&sam, &lee, &ada, &out, &stage.dana] {
            stage.ok(who, "see_notices", json!({})).await;
        }
    };
    stage
        .ok(&sam, "call", tell(&list, json!({ "to": "everyone" })))
        .await;
    // Not whoever did it, and nobody who cannot open the list.
    assert_eq!(told(&stage, &sam).await, QUIET);
    assert_eq!(told(&stage, &lee).await, NEW);
    assert_eq!(told(&stage, &ada).await, NEW);
    assert_eq!(told(&stage, &out).await, QUIET);
    see_all().await;
    assert_eq!(told(&stage, &lee).await, QUIET);

    stage
        .ok(&sam, "call", tell(&list, json!({ "to": "admins" })))
        .await;
    assert_eq!(told(&stage, &lee).await, QUIET);
    assert_eq!(told(&stage, &ada).await, NEW);
    see_all().await;

    // What an AI does as Sam is what Sam did.
    let ai = stage.ai(&sam, None).await;
    stage
        .ok(&ai, "call", tell(&list, json!({ "to": "everyone" })))
        .await;
    assert_eq!(told(&stage, &sam).await, QUIET);
    see_all().await;

    // Two about the same thing are one for each person.
    let both = json!({ "to": lee.user, "about": "#thing/x" });
    stage.ok(&sam, "call", tell(&list, both)).await;
    assert_eq!(told(&stage, &lee).await, NEW);
    assert_eq!(told(&stage, &ada).await, NEW);
    let page = stage.ok(&lee, "notices", json!({ "unseen": true })).await;
    assert_eq!(page["items"][0]["ref"], format!("{list}#thing/x"));
    // The driver handed over more than the sentence needs.
    assert!(!page.to_string().contains("secret"), "{page}");
    see_all().await;

    // Only somebody who is there right now.
    let watch = serde_json::from_value::<op::Watch>(json!({})).unwrap();
    let watching = stage.tree.watch(&lee, watch).await.unwrap();
    stage
        .ok(&sam, "call", tell(&list, json!({ "to": "here" })))
        .await;
    assert_eq!(
        (
            told(&stage, &lee).await.len(),
            told(&stage, &ada).await.len()
        ),
        (1, 0)
    );
    drop(watching);
}

#[tokio::test(flavor = "multi_thread")]
async fn people_choose_what_gets_through() {
    let People {
        stage,
        sam,
        lee,
        ada,
        list,
        ..
    } = people().await;
    let silence = |tell: Value| json!({ "ref": list, "tell": tell });
    stage.ok(&lee, "silence", silence(json!("mine"))).await;
    stage.ok(&ada, "silence", silence(json!("nothing"))).await;
    stage
        .ok(&sam, "call", tell(&list, json!({ "to": "everyone" })))
        .await;
    assert_eq!(told(&stage, &lee).await, QUIET);
    for user in [&lee.user, &ada.user] {
        stage
            .ok(&sam, "call", tell(&list, json!({ "to": user })))
            .await;
    }
    assert_eq!(told(&stage, &lee).await, NEW);
    assert_eq!(told(&stage, &ada).await, QUIET);
    let settings = stage.ok(&lee, "get_notice_settings", json!({})).await;
    assert_eq!(settings["nodes"][0]["tell"], "mine");

    // Or in the driver's own way, which only their own records decide.
    stage.ok(&lee, "silence", silence(json!(null))).await;
    stage.ok(&lee, "see_notices", json!({})).await;
    let off = json!({ "ref": list, "action": "read_to", "input": { "at": -1 } });
    stage.ok(&lee, "call", off).await;
    stage
        .ok(&sam, "call", tell(&list, json!({ "to": "everyone" })))
        .await;
    assert_eq!(told(&stage, &lee).await, QUIET);
    let quiet = json!({ "hours": [{ "days": ["friday"], "from": 1320, "to": 420 }] });
    let settings = stage.ok(&lee, "set_quiet", quiet).await;
    assert_eq!(settings["hours"][0]["from"], 1320);
}

/// An invitation is for somebody who cannot open the node. They get what is in
/// it, and nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_reaches_outside_and_opens_nothing() {
    let People {
        stage,
        sam,
        lee,
        out,
        list,
        ..
    } = people().await;
    let plain = tell(&list, json!({ "to": out.user }));
    stage.ok(&sam, "call", plain).await;
    assert_eq!(told(&stage, &out).await, QUIET);
    let invite = tell(&list, json!({ "to": out.user, "outside": true }));
    stage.ok(&sam, "call", invite).await;
    assert_eq!(told(&stage, &out).await, ["you are invited to A boat"]);
    let page = stage.ok(&out, "notices", json!({})).await;
    let notice = &page["items"][0];
    assert_eq!(
        notice["name"],
        json!(null),
        "it told what the list is called"
    );
    let file = stage
        .ok(&out, "read_notice", json!({ "id": notice["id"] }))
        .await;
    assert_eq!(file["text"], "BEGIN:INVITATION");
    let other = stage
        .run(&lee, "read_notice", json!({ "id": notice["id"] }))
        .await;
    assert!(matches!(other, Err(Error::NotFound { .. })), "{other:?}");
    assert_eq!(stage.level(&out, &list).await, None);
}

/// "Ten blocked calls to the same folder are one notice."
#[tokio::test(flavor = "multi_thread")]
async fn an_ai_that_is_refused_asks_once() {
    let stage = Stage::new().await;
    let ada = stage.person("Ada").await;
    let bot = stage.avatar("Bot").await;
    stage.make("/", "legal", "folder").await;
    for n in 0..5 {
        stage.make("/legal", &format!("{n}.txt"), "text").await;
    }
    stage.share("/legal", "ada", "admin").await;
    stage.ok(&ada, "see_notices", json!({})).await;
    stage.ok(&stage.dana, "see_notices", json!({})).await;
    let names = stage.ok(&ada, "list", json!({ "ref": "/legal" })).await;
    for file in names["items"].as_array().unwrap() {
        let no = Err(Error::NoAccess { needs: Level::Read });
        let read = json!({ "ref": file["ref"] });
        assert_eq!(stage.run(&bot, "read", read.clone()).await, no);
        // The other way to get contents, which a download and an AI use.
        let read = serde_json::from_value(read).unwrap();
        let opened = stage.tree.open(&bot, read).await;
        assert_eq!(opened.map(|_| Value::Null), no);
    }
    let expected = ["would like to open this (Some(10) times)"];
    assert_eq!(told(&stage, &ada).await, expected);
    assert_eq!(told(&stage, &stage.dana).await, expected);
    let access = stage
        .ok(&ada, "get_access", json!({ "ref": "/legal" }))
        .await;
    let asked = &access["asked"];
    assert_eq!(
        (&asked[0]["user"]["name"], &asked[0]["times"]),
        (&json!("Bot"), &json!(10))
    );

    // Sharing is the answer.
    let share = json!({ "ref": "/legal", "user": "bot", "level": "read" });
    let access = stage.ok(&ada, "share", share).await;
    assert_eq!(access["asked"], json!([]));
    assert_eq!(told(&stage, &bot).await, ["shared legal with you"]);
    // Nobody asks for Admin on behalf of an AI.
    let share = json!({ "ref": "/legal", "user": "bot", "level": "admin" });
    stage.run(&bot, "share", share).await.unwrap_err();
    stage.ok(&ada, "see_notices", json!({})).await;
    assert_eq!(told(&stage, &ada).await, QUIET);
}

#[tokio::test(flavor = "multi_thread")]
async fn asking_tells_nobody_what_is_there() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "legal", "folder").await;
    let ask = |at: &str| json!({ "ref": at, "level": "write", "message": "for the lease" });
    let there = stage.run(&sam, "ask_access", ask("/legal")).await;
    let not = stage.run(&sam, "ask_access", ask("/nothing")).await;
    assert_eq!(there, not);
    assert_eq!(
        told(&stage, &stage.dana).await,
        ["would like to change this"]
    );
    let refuse = json!({ "ref": "/legal", "user": "sam" });
    let access = stage.ok(&stage.dana, "refuse_access", refuse).await;
    assert_eq!(access["asked"], json!([]));

    // An AI that Sam works with runs into something. Sam decides whether to ask for
    // it, so nobody hears of it. One that has an avatar of its own asks by itself.
    let ai = stage.ai(&sam, None).await;
    let bot = stage.avatar("Bot").await;
    stage.make("/", "open", "folder").await;
    for who in [&sam, &stage.dana] {
        stage.ok(who, "see_notices", json!({})).await;
    }
    stage
        .run(&ai, "list", json!({ "ref": "/open" }))
        .await
        .unwrap_err();
    stage
        .run(&ai, "list", json!({ "ref": "/legal" }))
        .await
        .unwrap_err();
    assert_eq!(told(&stage, &sam).await, QUIET);
    assert_eq!(told(&stage, &stage.dana).await, QUIET);
    stage
        .run(&bot, "list", json!({ "ref": "/open" }))
        .await
        .unwrap_err();
    assert_eq!(told(&stage, &stage.dana).await, ["would like to open this"]);
    let open = json!({ "ref": "/open" });
    let access = stage.ok(&stage.dana, "get_access", open).await;
    assert_eq!(access["asked"][0]["user"]["name"], "Bot");
}

#[tokio::test(flavor = "multi_thread")]
async fn sam_hears_that_dana_acted_as_them() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let watch = serde_json::from_value::<op::Watch>(json!({})).unwrap();
    let mut events = stage.tree.watch(&sam, watch).await.unwrap();
    let (_, key) = stage
        .tree
        .admit(&stage.dana.user, crate::stage::browser())
        .await
        .unwrap();
    for _ in 0..2 {
        stage.tree.enter(&key, Some("sam")).await.unwrap();
    }
    assert_eq!(told(&stage, &sam).await, ["acted as you (Some(2) times)"]);
    let Some(Event::Notice { it }) = events.next().await else {
        panic!("nobody told Sam's screen");
    };
    assert_eq!(it.who.unwrap().user.unwrap().name, "Dana");
    assert_eq!(stage.ok(&sam, "me", json!({})).await["unseen"], 1);
}
