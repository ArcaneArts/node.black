//! `nbk import` against a running server, like somebody at a terminal.

use crate::Demo;
use nbk_demo::exports;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Stdio};

/// Runs the command with a key, and gives whether it worked and what it said.
fn import(demo: &Demo, key: &str, more: &[&str]) -> (bool, String) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.arg("import").args(more).stdin(Stdio::null());
    command.env("NBK_SERVER", &demo.address).env("NBK_KEY", key);
    // Not the keys of whoever runs this.
    command.env("NBK_LOGINS", "/there/are/no/logins.json");
    let out = command.output().expect("nbk starts");
    let said = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8(said).expect("text"))
}

fn names(demo: &Demo, key: &str, at: &str) -> Vec<String> {
    let all = demo.ok("/v1/list", key, json!({ "ref": at }));
    let all = all["items"].as_array().expect("a list").iter();
    all.map(|one| one["name"].as_str().expect("a name").to_owned())
        .collect()
}

fn write(folder: &Path, name: &str, bytes: &[u8]) -> String {
    let path = folder.join(name);
    std::fs::write(&path, bytes).expect("room for it");
    path.to_str().expect("a path").to_owned()
}

#[test]
fn a_file_becomes_a_folder_from_the_terminal() {
    let above = tempfile::tempdir().unwrap();
    let demo = Demo::start(&above.path().join("demo"), &[]);
    let mika = demo.sign_in("mika");
    let new = json!({ "name": "A script", "kind": "key", "level": "admin" });
    let made = demo.ok("/v1/connect", &mika, new);
    let key = made["key"].as_str().expect("a key").to_owned();
    let slack = write(
        above.path(),
        "Boat show Slack export.zip",
        &exports::slack(),
    );

    // First only what is in it.
    let (good, said) = import(&demo, &key, &[&slack, "/launch", "--look"]);
    assert!(good, "{said}");
    for part in [
        "Slack gave you 3 channels, 2 closed conversations, 19 messages, 5 people, 1 file.",
        "general  8 messages",
        "2 closed: only with --closed",
        "1 file: Slack gives links",
    ] {
        assert!(said.contains(part), "no {part:?} in {said}");
    }
    assert!(!said.contains("money"), "{said}");
    assert!(!names(&demo, &mika, "/launch").contains(&"Boat show Slack".to_owned()));

    // The same command without that goes on with the same file.
    let (good, said) = import(&demo, &key, &[&slack, "/launch"]);
    assert!(good, "{said}");
    assert!(!said.contains("Sending"), "it was sent twice: {said}");
    assert!(
        said.contains("All of it is here:\n  /launch/Boat show Slack"),
        "{said}"
    );
    let made = names(&demo, &mika, "/launch/Boat show Slack");
    assert_eq!(made, ["boat-show", "general", "wood"]);
    let mine = names(&demo, &mika, "/avatars/mika");
    let sent = mine.iter().filter(|name| name.ends_with(".zip"));
    assert_eq!(sent.count(), 1, "{mine:?}");

    // A Takeout in two files, in whatever order. One of them is there from a try
    // that was cut off.
    let parts = exports::GOOGLE.iter().zip(exports::google());
    let parts: Vec<_> = parts
        .map(|(name, bytes)| write(above.path(), name, &bytes))
        .collect();
    let (good, said) = import(&demo, &key, &[&parts[0], "/launch", "--look"]);
    assert!(good && said.contains("6 files"), "{said}");
    let (good, said) = import(&demo, &key, &[&parts[1], &parts[0], "/launch"]);
    assert!(good, "{said}");
    let of = |what: &str| said.lines().filter(|line| line.starts_with(what)).count();
    assert_eq!(of("Sending"), 1, "{said}");
    assert!(
        said.contains("001.zip is in your own folder already"),
        "{said}"
    );
    let photos = "/launch/Google Takeout/Google Photos/Photos from 2024";
    let photos = names(&demo, &mika, photos);
    assert_eq!(photos.len(), 3, "{photos:?}");

    // A board, and what goes wrong.
    let trello = write(above.path(), "board.json", &exports::trello());
    let (good, said) = import(&demo, &key, &[&trello, "/launch", "--name", "Show"]);
    assert!(good, "{said}");
    assert!(names(&demo, &mika, "/launch").contains(&"Show".to_owned()));
    let other = write(above.path(), "notes.zip", b"nothing");
    for (key, more, says) in [
        (
            key.as_str(),
            [other.as_str(), "/launch"],
            "a service we know",
        ),
        (key.as_str(), ["nowhere.zip", "/launch"], "nowhere.zip"),
        ("wrong", [slack.as_str(), "/launch"], "nbk login"),
        ("", [slack.as_str(), "/launch"], "nbk login"),
    ] {
        let (good, said) = import(&demo, key, &more);
        assert!(!good && said.contains(says), "no {says:?} in {said}");
    }
}

/// Whoever starts an import may do no more with it than by hand.
#[test]
fn over_http_it_is_like_everything_else() {
    let above = tempfile::tempdir().unwrap();
    let demo = Demo::start(&above.path().join("demo"), &[]);
    let (dana, jo) = (demo.sign_in("dana"), demo.sign_in("jo"));
    let slack = format!("/avatars/dana/from before/{}", exports::SLACK);
    let ask = json!({ "ref": slack });
    assert_eq!(demo.post("/v1/read_export", &jo, &ask).0, 403);
    let mut seen = demo.ok("/v1/read_export", &dana, ask);
    while seen["state"] == "reading" {
        std::thread::sleep(std::time::Duration::from_millis(100));
        seen = demo.ok("/v1/imports", &dana, json!({ "id": seen["id"] }))[0].clone();
    }
    assert_eq!(seen["state"], "ready", "{seen}");
    let id = json!({ "id": seen["id"] });
    assert_eq!(demo.post("/v1/imports", &jo, &id).0, 404);
    assert_eq!(demo.ok("/v1/imports", &jo, json!({})), json!([]));
    assert_eq!(demo.post("/v1/stop_import", &jo, &id).0, 404);
    let nobody: Value = json!({ "id": seen["id"], "to": "/launch" });
    assert_eq!(demo.post("/v1/run_import", "", &nobody).0, 401);
    // It changes something, so no page of somebody else can make a browser do it.
    let get = ureq::get(format!("{}/v1/run_import", demo.address));
    let get = get.header("authorization", format!("Bearer {dana}")).call();
    assert!(matches!(get, Err(ureq::Error::StatusCode(405))));
}
