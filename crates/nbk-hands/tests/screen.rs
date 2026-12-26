//! A picture of a screen and using it, with the operations that an AI has. The screen
//! is made up, so that nobody's is seen.
#![cfg(unix)]
#![allow(dead_code, reason = "each file of tests uses a part of the stage")]

mod stage;

use nbk_core::{Caller, Core as _, Error};
use nbk_driver::{Value, json};
use nbk_link::screen::Button;
use nbk_worker::desktop::Act;
use stage::{Computer, Stage, soon};
use std::time::{Duration, Instant};

/// Sam and a computer that gives them its screen.
async fn ready(settings: &str) -> (Stage, Caller, Computer) {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("sam", "write").await;
    let settings = format!("[desktop]\nto = [\"sam\"]\n{settings}");
    let computer = stage.computer(&settings).await;
    (stage, sam, computer)
}

fn typing(at: &str, text: &str) -> Value {
    let acts = json!([
        { "do": "press", "keys": "Enter" },
        { "do": "click", "x": 30, "y": 40, "button": "right" },
        { "do": "type", "text": text },
    ]);
    json!({ "ref": at, "acts": acts })
}

/// Holds it for as long as somebody may, with a key down.
fn holding(at: &str) -> Value {
    let wait = json!({ "do": "wait", "milliseconds": 10_000 });
    json!({ "ref": at, "acts": [{ "do": "type", "text": "x" }, wait, wait, wait] })
}

#[tokio::test(flavor = "multi_thread")]
async fn somebody_without_a_screen_sees_one_and_uses_it() {
    let (stage, sam, computer) = ready("").await;
    let see = |screen: usize| json!({ "ref": computer.at, "screen": screen });
    let shot = stage.ok(&sam, "see_screen", see(0)).await;
    assert_eq!(shot["screens"], json!(["Large", "Small"]));
    assert_eq!(
        (&shot["width"], &shot["height"]),
        (&json!(1280), &json!(800))
    );
    // What a PNG begins with, in Base64.
    let is_png = |shot: &Value| shot["picture"].as_str().unwrap().starts_with("iVBORw0KGgo");
    assert!(is_png(&shot));
    let small = stage.ok(&sam, "see_screen", see(1)).await;
    assert_eq!(
        (&small["screen"], &small["width"]),
        (&json!(1), &json!(800))
    );
    let none = stage.run(&sam, "see_screen", see(2)).await;
    assert!(matches!(none, Err(Error::BadInput { .. })), "{none:?}");
    // Nothing was touched by looking.
    assert!(computer.screen.state().acts.is_empty());

    let after = stage
        .ok(&sam, "use_screen", typing(&computer.at, "tide"))
        .await;
    assert!(is_png(&after) && after["picture"] != shot["picture"]);
    {
        let state = computer.screen.state();
        assert_eq!(state.text, "tide");
        let at = state.acts.iter().position(|act| *act == Act::Move(30, 40));
        let press = Act::Button(Button::Right, true);
        assert_eq!(state.acts[at.unwrap() + 1], press);
    }
    soon(async || computer.screen.state().bars.is_empty()).await;

    // One that makes no sense does nothing at all, also not what came before it.
    computer.screen.state().acts.clear();
    for bad in [
        json!([{ "do": "type", "text": "x" }, { "do": "press", "keys": "" }]),
        json!([{ "do": "click", "x": 1, "y": 1, "button": "fourth" }]),
        json!(vec![json!({ "do": "move", "x": 1, "y": 1 }); 101]),
    ] {
        let ask = json!({ "ref": computer.at, "acts": bad });
        let no = stage.run(&sam, "use_screen", ask).await;
        assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
    }
    assert!(computer.screen.state().acts.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_without_access_sees_or_touches_a_screen() {
    let (stage, _, computer) = ready("").await;
    let (lee, kim, noor) = (
        stage.person("Lee").await,
        stage.person("Kim").await,
        stage.person("Noor").await,
    );
    stage.share("lee", "write").await;
    stage.share("kim", "read").await;
    for who in [&lee, &kim, &noor] {
        let see = json!({ "ref": computer.at });
        for (op, ask) in [
            ("see_screen", see),
            ("use_screen", typing(&computer.at, "x")),
        ] {
            let no = stage.run(who, op, ask).await.unwrap_err().to_string();
            assert!(!no.contains("Large") && !no.contains("Small"), "{no}");
        }
    }
    let see = |at: &str| json!({ "ref": at });
    let no = stage.run(&lee, "see_screen", see(&computer.at)).await;
    let no = no.unwrap_err().to_string();
    assert!(no.contains("does not give desktop to lee"), "{no}");
    // Noor hears the same as for a computer that is not there.
    let there = stage.run(&noor, "see_screen", see("/work/workshop")).await;
    let not = stage.run(&noor, "see_screen", see("/work/nothing")).await;
    assert_eq!(there.unwrap_err(), not.unwrap_err());
    let state = computer.screen.state();
    assert!(state.acts.is_empty() && state.bars.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn it_ends_in_the_middle_with_the_access_or_by_somebodys_hand() {
    let (stage, sam, computer) = ready("").await;
    let using = |who: &Caller| {
        let (hands, who) = (stage.hands.clone(), who.clone());
        let ask = nbk_core::Op::parse("use_screen", holding(&computer.at)).unwrap();
        tokio::spawn(async move { hands.run(&who, ask.into()).await })
    };
    let is_on =
        async |on: bool| soon(async || computer.screen.state().bars.len() == usize::from(on)).await;

    let first = using(&sam);
    is_on(true).await;
    let bar = computer.screen.state().bars[0].clone();
    assert!(bar.starts_with("Sam controls this screen"), "{bar}");
    let since = Instant::now();
    stage.unshare("sam").await;
    let no = first.await.unwrap().unwrap_err();
    assert!(since.elapsed() < Duration::from_secs(15), "{no}");
    is_on(false).await;

    // An Admin of the computer ends what somebody does there.
    stage.share("sam", "write").await;
    let second = using(&sam);
    is_on(true).await;
    let programs = stage
        .ok(&stage.dana, "programs", json!({ "ref": computer.at }))
        .await;
    let id = programs[0]["uses"][0]["id"].clone();
    let end = json!({ "ref": computer.at, "id": id });
    stage.ok(&stage.dana, "end_use", end).await;
    let no = second.await.unwrap().unwrap_err().to_string();
    assert!(no.contains("Dana"), "{no}");
    is_on(false).await;

    // And whoever sits there. After that nobody gets it for a while.
    let third = using(&sam);
    is_on(true).await;
    computer.screen.state().ended = true;
    let no = third.await.unwrap().unwrap_err().to_string();
    assert!(no.contains("whoever sits at that computer"), "{no}");
    computer.screen.state().ended = false;
    let see = json!({ "ref": computer.at });
    let no = stage.run(&sam, "see_screen", see).await.unwrap_err();
    assert!(no.to_string().contains("a moment ago"), "{no}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_screen_that_is_only_to_look_at_is_not_used() {
    let (stage, sam, computer) = ready("control = false\n").await;
    stage
        .ok(&sam, "see_screen", json!({ "ref": computer.at }))
        .await;
    let no = stage
        .run(&sam, "use_screen", typing(&computer.at, "x"))
        .await;
    let no = no.unwrap_err().to_string();
    assert!(no.contains("only lets you look"), "{no}");
    assert!(computer.screen.state().acts.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_system_does_not_allow_yet_is_said_and_the_rest_works() {
    let (stage, sam, computer) = ready("").await;
    let why = "Whoever sits there can allow more";
    computer.screen.state().lacks = Some(why.into());
    let shot = stage
        .ok(&sam, "see_screen", json!({ "ref": computer.at }))
        .await;
    assert_eq!(shot["lacks"], why);
    let no = stage
        .run(&sam, "use_screen", typing(&computer.at, "x"))
        .await;
    assert!(no.unwrap_err().to_string().contains(why));
    assert!(computer.screen.state().acts.is_empty());
}
