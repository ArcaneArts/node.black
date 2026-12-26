//! Joining, coming back, and opening something at a computer.

use crate::working::{self, Computer, House};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

#[test]
fn a_computer_joins_comes_back_and_is_cut_off() {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let folder = tempfile::tempdir().unwrap();
    let computer = Computer::join(&house, folder.path(), &code);
    house.soon(&at, |it| it["here"] == true);

    // What it is, and what it gives, came with it.
    let record = json!({ "ref": format!("{at}#about/it") });
    let about = || house.ok("get_record", &record)["record"]["fields"].clone();
    working::soon(|| about()["gives"]["to"]["terminal"] == json!(["sam-reed"]));
    assert_eq!(about()["system"], std::env::consts::OS);

    // Killed in the middle, it is gone, and it needs no code to come back.
    drop(computer);
    house.soon(&at, |it| it["here"] == false && it["joined"] == true);
    let computer = Computer::run(folder.path());
    house.soon(&at, |it| it["here"] == true);

    // Somebody else with the same code is late.
    let other = tempfile::tempdir().unwrap();
    let late = Computer::try_join(&house, other.path(), &code);
    assert!(late.contains("does not work"), "{late}");
    // The same folder twice is one too many.
    let twice = Computer::try_join(&house, folder.path(), &code);
    assert!(twice.contains("running already"), "{twice}");

    house.ok("cut_off", &json!({ "ref": at }));
    house.soon(&at, |it| it["here"] == false && it["joined"] == false);
    computer.hear("nobody knows this program here any more");
}

/// What somebody hears who opens something at a computer, up to the end.
fn open(house: &House, key: &str, wants: &Value) -> Vec<String> {
    let address = house.address.replace("http://", "ws://") + "/v1/program";
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let mut ask = address.into_client_request().unwrap();
        let bearer = format!("Bearer {key}").parse().unwrap();
        ask.headers_mut().insert("authorization", bearer);
        let Ok((mut line, _)) = connect_async(ask).await else {
            return vec!["not let in".into()];
        };
        let wants = Message::text(wants.to_string());
        line.send(wants).await.unwrap();
        let mut heard = Vec::new();
        while let Some(Ok(message)) = line.next().await {
            if let Message::Text(text) = message {
                heard.push(text.to_string());
            }
        }
        heard
    })
}

#[test]
fn a_person_opens_something_and_the_computer_answers() {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let folder = tempfile::tempdir().unwrap();
    let wants = json!({ "ref": at, "what": "desktop", "ask": {} });

    // Nobody is there yet.
    let heard = open(&house, &house.key, &wants);
    assert!(heard[0].contains("unavailable"), "{heard:?}");
    let computer = Computer::join(&house, folder.path(), &code);
    house.soon(&at, |it| it["here"] == true);
    // Closed on the computer, and it says so itself.
    let settings = folder.path().join("settings.toml");
    // Whole or not at all, or it reads an empty one first and has heard of nothing.
    let new = folder.path().join("settings.new");
    std::fs::write(&new, "[desktop]\non = false\nto = [\"*\"]\n").unwrap();
    std::fs::rename(&new, &settings).unwrap();
    computer.hear("different now");
    let heard = open(&house, &house.key, &wants);
    assert!(
        heard[0].contains("switched off on this computer"),
        "{heard:?}"
    );
    // It is written down on both ends.
    let uses = house.ok("uses", &json!({ "ref": at }))["items"].clone();
    let how = uses[0]["how"].as_str().unwrap();
    assert!(how.contains("switched off"), "{uses}");
    let log = std::fs::read_to_string(folder.path().join("log.jsonl")).unwrap();
    assert!(log.contains("refused") && log.contains("sam-reed"), "{log}");

    // Without a key, nobody even gets to ask.
    assert_eq!(open(&house, "wrong", &wants), ["not let in"]);
}
