//! Calls: who may be in one, who hears of it, and what is left when it is over.

use crate::live::{heard, watch};
use crate::stage::Stage;
use nbk_core::{Accounts, Caller, Error, Event, Level, Seat};
use nbk_driver::{Value, json};
use std::time::Duration;

fn screen(at: &str, name: &str) -> Value {
    json!({ "ref": at, "screen": name, "sound": true })
}

/// Who is in the calls somebody can see.
async fn calls(stage: &Stage, who: &Caller) -> Vec<String> {
    let all = stage.ok(who, "calls", json!({})).await;
    let names = |call: &Value| {
        let who = call["who"].as_array().unwrap().iter();
        let names: Vec<_> = who.map(|p| p["user"]["name"].as_str().unwrap()).collect();
        names.join(", ")
    };
    all.as_array().unwrap().iter().map(names).collect()
}

/// What drivers were told about calls that are over.
async fn over(stage: &Stage, at: &str) -> Vec<Value> {
    let query = json!({ "ref": at, "query": { "kind": "thing", "limit": 100 } });
    let all = stage.ok(&stage.dana, "query", query).await;
    let all = all["items"].as_array().unwrap().iter();
    let title = |it: &Value| serde_json::from_str(it["fields"]["title"].as_str().unwrap());
    all.map(|it| title(it).unwrap()).collect()
}

/// Whether a screen is in a call, as whoever passes it on asks before every packet.
fn is_in(stage: &Stage, joined: &Value, screen: &str) -> bool {
    let at: nbk_core::Ref = joined["call"]["ref"].as_str().unwrap().parse().unwrap();
    stage.tree.is_in_call(&Seat {
        node: at.node,
        call: joined["call"]["id"].as_str().unwrap().into(),
        screen: screen.into(),
    })
}

async fn stay(stage: &Stage, who: &Caller, at: &str, name: &str, call: &Value) {
    let mut input = screen(at, name);
    input["id"] = call["call"]["id"].clone();
    stage.ok(who, "join_call", input).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_from_start_to_end() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "write").await;
    // Nobody named the node, and both hear of it as far as they may.
    let mut sams = watch(&stage, &sam, json!({})).await;
    let mut lees = watch(&stage, &lee, json!({})).await;

    let joined = stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    assert_eq!(joined["call"]["rings"], json!(stage.now() + 30_000));
    assert_eq!(joined["relay"], Value::Null);
    stage.wait(10_000);
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    assert_eq!(heard(&mut sams).await, ["call: Dana", "call: Dana, Sam"]);
    assert_eq!(heard(&mut lees).await, [""; 0]);
    assert_eq!(calls(&stage, &sam).await, ["Dana, Sam"]);
    assert_eq!(calls(&stage, &lee).await, [""; 0]);
    // Somebody answered, so it does not ring any more.
    let now = stage.ok(&sam, "calls", json!({})).await;
    assert_eq!(now[0]["rings"], Value::Null);
    // Whoever hears of both knows which is newer.
    assert!(now[0]["turn"].as_i64() > joined["call"]["turn"].as_i64());

    // Saying it again is not news, and turning something on is.
    stay(&stage, &stage.dana, &list, "d1", &joined).await;
    assert_eq!(heard(&mut sams).await, [""; 0]);
    let mut muted = screen(&list, "d1");
    muted["sound"] = json!(false);
    stage.ok(&stage.dana, "join_call", muted).await;
    assert_eq!(heard(&mut sams).await, ["call: Dana, Sam"]);

    stage.wait(5_000);
    let leave = json!({ "ref": list, "screen": "s1" });
    stage.ok(&sam, "leave_call", leave).await;
    stage.wait(1_000);
    let leave = json!({ "ref": list, "screen": "d1" });
    stage.ok(&stage.dana, "leave_call", leave).await;
    assert_eq!(heard(&mut sams).await, ["call: Dana", "call: "]);
    assert_eq!(calls(&stage, &stage.dana).await, [""; 0]);

    // Its driver hears of it once.
    stage.tree.tend_once().await.unwrap();
    stage.tree.tend_once().await.unwrap();
    let left = over(&stage, &list).await;
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0]["id"], joined["call"]["id"]);
    let time = |i: usize| left[0]["people"][i]["time"].as_i64().unwrap();
    assert_eq!((time(0), time(1)), (16_000, 5_000));
    let long = |field: &str| left[0][field].as_i64().unwrap();
    assert_eq!(long("ended") - long("started"), 16_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn losing_access_ends_a_call_for_them_and_nobody_else() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.make("/", "work", "folder").await;
    let list = stage.make("/work", "list", "list").await;
    stage.share("/work", "sam", "read").await;
    let call = stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    let mut danas = watch(&stage, &stage.dana, json!({ "on": [list] })).await;
    let mut sams = watch(&stage, &sam, json!({ "on": [list] })).await;

    let tell = |from: &str, to: &str| json!({ "ref": list, "screen": from, "to": to, "values": { "x": 1 } });
    stage.ok(&sam, "signal_call", tell("s1", "d1")).await;
    assert_eq!(heard(&mut danas).await, ["call"]);

    assert!(is_in(&stage, &call, "s1") && is_in(&stage, &call, "d1"));
    assert!(!is_in(&stage, &call, "s2"));
    let unshare = json!({ "ref": "/work", "user": "sam" });
    stage.ok(&stage.dana, "unshare", unshare).await;
    // Right away, for everything they say themselves.
    let no = |answer| matches!(answer, Err(Error::NoAccess { needs: Level::Read }));
    assert!(no(stage.run(&sam, "signal_call", tell("s1", "d1")).await));
    let mut again = screen(&list, "s1");
    again["id"] = call["call"]["id"].clone();
    assert!(no(stage.run(&sam, "join_call", again).await));
    stage.ok(&stage.dana, "signal_call", tell("d1", "s1")).await;
    // And at the next look, a second later, for everybody else.
    stage.tree.tend_once().await.unwrap();
    assert!(!is_in(&stage, &call, "s1") && is_in(&stage, &call, "d1"));
    assert!(heard(&mut danas).await.contains(&"call: Dana".to_owned()));
    let sams = heard(&mut sams).await;
    assert!(!sams.iter().any(|it| it.starts_with("call")), "{sams:?}");
    assert_eq!(calls(&stage, &stage.dana).await, ["Dana"]);
    assert!(
        stage
            .run(&stage.dana, "signal_call", tell("d1", "s1"))
            .await
            .is_err()
    );

    // Somebody whose account is turned off, and a node that goes to the trash.
    stage.share("/work", "sam", "read").await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    let off = json!({ "user": "sam", "on": false });
    stage.ok(&stage.dana, "turn_avatar", off).await;
    stage.tree.tend_once().await.unwrap();
    assert_eq!(calls(&stage, &stage.dana).await, ["Dana"]);
    stage.ok(&stage.dana, "trash", json!({ "ref": list })).await;
    stage.tree.tend_once().await.unwrap();
    assert_eq!(calls(&stage, &stage.dana).await, [""; 0]);
    assert!(!is_in(&stage, &call, "d1"));
}

/// Sam signs in to another avatar in the middle of it, and the AI of Lee is taken off.
/// Neither the one who was there nor whoever comes to Sam's avatar is in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_ends_with_the_way_in() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    for who in ["sam", "lee"] {
        stage.share(&list, who, "write").await;
    }
    let ai = stage.ai(&lee, None).await;
    let danas = screen(&list, "d1");
    let call = stage.ok(&stage.dana, "join_call", danas).await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    stage.ok(&ai, "join_call", screen(&list, "l1")).await;
    assert_eq!(calls(&stage, &stage.dana).await, ["Dana, Sam, Lee"]);

    let next = json!({ "name": "Next" });
    stage.ok(&sam, "add_avatar", next).await;
    let to = json!({ "way": "person", "to": "next" });
    stage.ok(&sam, "take_way_in", to).await;
    stage.ok(&lee, "take_way_in", json!({ "way": "mcp" })).await;
    let code = json!({ "user": "sam" });
    let code = stage.ok(&stage.dana, "invite", code).await["code"].clone();
    crate::stage::enter(&stage.tree, code.as_str().unwrap()).await;
    stage.tree.tend_once().await.unwrap();
    assert_eq!(calls(&stage, &stage.dana).await, ["Dana"]);
    for screen in ["s1", "l1"] {
        assert!(!is_in(&stage, &call, screen), "{screen}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_one_browser_tells_another_reaches_nobody_else() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    for who in ["sam", "lee"] {
        stage.share(&list, who, "write").await;
    }
    // A script on Sam's avatar can open it as well, and is somebody else here.
    let ai = stage.key(&sam, "write", None).await;
    stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    let on = json!({ "on": [list] });
    // The time zone of a laptop on a train changes, and it is still the same one.
    let on_the_way = Caller {
        zone: Some("Europe/Lisbon".into()),
        ..sam.clone()
    };
    let mut sams = watch(&stage, &on_the_way, on.clone()).await;
    let mut lees = watch(&stage, &lee, on.clone()).await;
    let mut ais = watch(&stage, &ai, on).await;

    let mut tell = json!({ "ref": list, "screen": "d1", "to": "s1", "values": { "sdp": "192.0.2.1", "from": "x" } });
    stage.ok(&stage.dana, "signal_call", tell.clone()).await;
    let next = tokio::time::timeout(Duration::from_secs(5), sams.next());
    let Some(Event::Live { who, values, .. }) = next.await.unwrap() else {
        panic!("Sam heard something else")
    };
    // Who it is from is for the core to say.
    assert_eq!(who.user.unwrap().name, "Dana");
    assert_eq!(values["from"], "d1");
    assert_eq!(values["sdp"], "192.0.2.1");
    assert_eq!(heard(&mut lees).await, [""; 0]);
    assert_eq!(heard(&mut ais).await, [""; 0]);

    // Lee can open it, and is not in the call.
    tell["screen"] = json!("l1");
    assert!(stage.run(&lee, "signal_call", tell.clone()).await.is_err());
    tell["screen"] = json!("d1");
    assert!(stage.run(&lee, "signal_call", tell.clone()).await.is_err());
    tell["values"] = json!({ "x": "x".repeat(70_000) });
    assert!(stage.run(&stage.dana, "signal_call", tell).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn who_may_be_in_a_call() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    let folder = stage.make("/", "folder", "folder").await;
    stage.share(&list, "sam", "read").await;
    stage.share(&list, "lee", "write").await;

    // Read joins, and does not start one. Without access there is nothing.
    let sams = screen(&list, "s1");
    let refused = stage.run(&sam, "join_call", sams.clone()).await;
    assert_eq!(
        refused,
        Err(Error::NoAccess {
            needs: Level::Write
        })
    );
    stage.ok(&lee, "join_call", screen(&list, "l1")).await;
    stage.ok(&sam, "join_call", sams).await;
    // Not every kind has them.
    let there = stage
        .run(&stage.dana, "join_call", screen(&folder, "d1"))
        .await;
    assert!(matches!(there, Err(Error::Unsupported { .. })), "{there:?}");
    // Nobody is in one as somebody else.
    let as_lee = Caller {
        really: Some(stage.dana.user.clone()),
        connection: stage.dana.connection.clone(),
        user: lee.user.clone(),
        zone: None,
        proved: None,
    };
    for op in ["join_call", "leave_call"] {
        let answer = stage.run(&as_lee, op, screen_only(&list, op)).await;
        assert!(matches!(answer, Err(Error::Refused { .. })), "{answer:?}");
    }
    assert_eq!(calls(&stage, &stage.dana).await, ["Lee, Sam"]);

    // Six is the most.
    for name in ["Ann", "Ben", "Cleo", "Dora"] {
        let who = stage.person(name).await;
        stage.share(&list, &name.to_lowercase(), "read").await;
        stage.ok(&who, "join_call", screen(&list, name)).await;
    }
    let full = stage
        .run(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    assert!(matches!(full, Err(Error::Full { .. })), "{full:?}");
}

fn screen_only(at: &str, op: &str) -> Value {
    match op {
        "join_call" => screen(at, "x"),
        _ => json!({ "ref": at }),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_last_screen_counts() {
    let stage = Stage::new().await;
    let list = stage.make("/", "list", "list").await;
    let first = stage
        .ok(&stage.dana, "join_call", screen(&list, "one"))
        .await;
    let second = stage
        .ok(&stage.dana, "join_call", screen(&list, "two"))
        .await;
    assert_eq!(first["call"]["id"], second["call"]["id"]);
    assert_eq!(calls(&stage, &stage.dana).await, ["Dana"]);
    // The first one still says that it is there, and does not take it back.
    let mut late = screen(&list, "one");
    late["id"] = first["call"]["id"].clone();
    let late = stage.run(&stage.dana, "join_call", late).await;
    assert!(matches!(late, Err(Error::Refused { .. })), "{late:?}");
    let leave = json!({ "ref": list, "screen": "one" });
    stage.ok(&stage.dana, "leave_call", leave).await;
    assert_eq!(calls(&stage, &stage.dana).await, ["Dana"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_is_gone_without_a_word_is_out() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "write").await;
    let call = stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    for _ in 0..3 {
        stage.wait(9_000);
        stay(&stage, &stage.dana, &list, "d1", &call).await;
        stage.tree.tend_once().await.unwrap();
    }
    assert_eq!(calls(&stage, &sam).await, ["Dana"]);
    // Alone, a window in the background may be slow to say so.
    stage.wait(61_000);
    stage.tree.tend_once().await.unwrap();
    assert_eq!(calls(&stage, &sam).await, ["Dana"]);
    stage.wait(30_000);
    stage.tree.tend_once().await.unwrap();
    assert_eq!(calls(&stage, &sam).await, [""; 0]);
    assert_eq!(over(&stage, &list).await.len(), 1);
    // Whoever comes back after that hears that it is over, and starts no new one.
    let mut late = screen(&list, "d1");
    late["id"] = call["call"]["id"].clone();
    let late = stage.run(&stage.dana, "join_call", late).await;
    assert!(matches!(late, Err(Error::NotFound { .. })), "{late:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn it_rings_until_somebody_answers_or_says_no() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "write").await;
    stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    let mut danas = watch(&stage, &stage.dana, json!({})).await;
    stage.ok(&sam, "leave_call", json!({ "ref": list })).await;
    let now = stage.ok(&stage.dana, "calls", json!({})).await;
    assert_eq!(now[0]["away"], json!([sam.user]));
    // Whoever begins to listen in the middle of it hears of it at once, and only
    // of what they can open.
    let mut late = watch(&stage, &sam, json!({})).await;
    assert_eq!(heard(&mut late).await, ["call: Dana"]);
    let mut lees = watch(&stage, &lee, json!({})).await;
    assert_eq!(heard(&mut lees).await, [""; 0]);
    // Saying no twice is not news.
    stage.ok(&sam, "leave_call", json!({ "ref": list })).await;
    // The first is from when Dana began to listen.
    assert_eq!(heard(&mut danas).await, ["call: Dana", "call: Dana"]);
    // Changing their mind is fine.
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    let now = stage.ok(&stage.dana, "calls", json!({})).await;
    assert_eq!(now[0]["away"], json!([]));
    for name in ["d1", "s1"] {
        let who = if name == "d1" { &stage.dana } else { &sam };
        let leave = json!({ "ref": list, "screen": name });
        stage.ok(who, "leave_call", leave).await;
    }

    // Nobody answers.
    stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    stage.wait(31_000);
    stage.tree.tend_once().await.unwrap();
    let now = stage.ok(&stage.dana, "calls", json!({})).await;
    assert_eq!(now[0]["rings"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_goes_on_after_the_server_was_started_again() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let list = stage.make("/", "list", "list").await;
    stage.share(&list, "sam", "read").await;
    let call = stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    let started = call["call"]["started"].as_i64().unwrap();
    stage.wait(60_000);
    let stage = stage.again();
    assert_eq!(calls(&stage, &stage.dana).await, [""; 0]);
    let back = |name: &str| {
        let mut back = screen(&list, name);
        back["id"] = call["call"]["id"].clone();
        back["since"] = json!(started);
        back["by"] = json!(stage.dana.user);
        back
    };
    // Sam may not start one, and a call that never was does not go on either.
    for (field, made_up) in [
        ("id", json!("madeup")),
        ("id", json!("0123456789abcdefghjkmnpqrstvwxyz0123")),
        ("since", json!(started - 60_000)),
        ("by", json!(sam.user)),
        ("by", Value::Null),
    ] {
        let mut forged = back("s1");
        forged[field] = made_up;
        let answer = stage.run(&sam, "join_call", forged).await;
        assert!(
            matches!(answer, Err(Error::NotFound { .. })),
            "{field}: {answer:?}"
        );
    }
    assert_eq!(calls(&stage, &stage.dana).await, [""; 0]);
    // Sam comes back first, and could not have started one.
    let again = stage.ok(&sam, "join_call", back("s1")).await;
    assert_eq!(again["call"]["started"], json!(started));
    assert_eq!(again["call"]["rings"], Value::Null);
    // Whoever comes back first did not start it.
    assert_eq!(again["call"]["by"], json!(stage.dana.user));
    stage.ok(&stage.dana, "join_call", back("d1")).await;
    assert_eq!(calls(&stage, &stage.dana).await, ["Sam, Dana"]);
    // Later on nobody can say that there was a call.
    for (who, name) in [(&sam, "s1"), (&stage.dana, "d1")] {
        let leave = json!({ "ref": list, "screen": name });
        stage.ok(who, "leave_call", leave).await;
    }
    stage.wait(130_000);
    let late = stage.run(&stage.dana, "join_call", back("d1")).await;
    assert!(matches!(late, Err(Error::NotFound { .. })), "{late:?}");
}

/// "It goes to that one screen." Everybody who can open the node sees what the
/// screens in a call are called. Lee joins with the name of Dana's. What Sam's
/// browser tells Dana's, with the addresses of Sam in it, is still for Dana, and
/// what Lee's says is not from Dana's screen.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_takes_the_place_of_another_screen() {
    let stage = Stage::new().await;
    let (sam, lee) = (stage.person("Sam").await, stage.person("Lee").await);
    let list = stage.make("/", "list", "list").await;
    for who in ["sam", "lee"] {
        stage.share(&list, who, "read").await;
    }
    stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;
    stage.ok(&sam, "join_call", screen(&list, "s1")).await;
    let taken = stage.run(&lee, "join_call", screen(&list, "d1")).await;
    // Dana's window is opened again, as it is when the network was gone.
    let leave = json!({ "ref": list, "screen": "d1" });
    stage.ok(&stage.dana, "leave_call", leave).await;
    stage
        .ok(&stage.dana, "join_call", screen(&list, "d1"))
        .await;

    let on = json!({ "on": [list] });
    let mut danas = watch(&stage, &stage.dana, on.clone()).await;
    let mut lees = watch(&stage, &lee, on.clone()).await;
    let mut sams = watch(&stage, &sam, on).await;
    let tell = |from: &str, to: &str| json!({ "ref": list, "screen": from, "to": to, "values": { "sdp": "192.0.2.1" } });
    stage.ok(&sam, "signal_call", tell("s1", "d1")).await;
    let _ = stage.run(&lee, "signal_call", tell("d1", "s1")).await;
    let (danas, lees) = (heard(&mut danas).await, heard(&mut lees).await);
    let next = tokio::time::timeout(Duration::from_secs(2), sams.next()).await;
    let forged = match next {
        Ok(Some(Event::Live { who, values, .. })) => {
            format!("{} says it is {}", who.user.unwrap().name, values["from"])
        }
        _ => String::new(),
    };
    assert!(
        taken.is_err() && danas == ["call"] && lees.is_empty() && forged.is_empty(),
        "Lee may be d1: {}. Dana hears {danas:?}, Lee {lees:?}. Sam hears: {forged}",
        taken.is_ok()
    );
}
