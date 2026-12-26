//! Attempts of one person in a text to harm another, by somebody who wrote none
//! of it. Everybody is told the name of everybody's editor, so it is no secret.

// Only part of it is needed here.
#[allow(dead_code)]
mod editor;

use editor::Editor;
use nbk_live::{Change, File, Files, Live, Pace, Save, Seat, Trouble, Who};
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct One(Mutex<(String, i64)>);

impl Files for One {
    fn read(&self, node: &str) -> Result<File, Trouble> {
        // A disk that takes its time.
        if node == "slow" {
            std::thread::sleep(Duration::from_millis(500));
        }
        let (text, revision) = self.0.lock().unwrap().clone();
        Ok(File {
            bytes: text.into(),
            revision,
            by: "somebody".into(),
        })
    }
    fn write(&self, _: &str, save: &Save) -> Result<i64, Trouble> {
        let mut file = self.0.lock().unwrap();
        if file.1 != save.base {
            return Err(Trouble::Stale);
        }
        *file = (String::from_utf8(save.bytes.clone()).unwrap(), file.1 + 1);
        Ok(file.1)
    }
}

struct Stage {
    live: Live,
    file: Arc<One>,
    _folder: tempfile::TempDir,
}

fn stage() -> Stage {
    let folder = tempfile::tempdir().unwrap();
    let file = Arc::new(One(Mutex::new(("one".into(), 1))));
    let pace = Pace {
        quiet: Duration::from_millis(20),
        most: Duration::from_millis(60),
        linger: Duration::from_secs(20),
    };
    Stage {
        live: Live::open(folder.path(), file.clone(), pace).unwrap(),
        file,
        _folder: folder,
    }
}

impl Stage {
    fn join(&self, user: &str, can_write: bool, join: Value) -> (Seat, Receiver<Value>) {
        self.join_at("page", user, can_write, join)
    }

    fn join_at(
        &self,
        node: &str,
        user: &str,
        can_write: bool,
        join: Value,
    ) -> (Seat, Receiver<Value>) {
        let (send, hears) = channel();
        let reply = Box::new(move |text: &Arc<str>| {
            let _ = send.send(serde_json::from_str(text).unwrap());
        });
        let who = Who {
            apart: false,
            id: user.into(),
            name: user.into(),
        };
        let join = serde_json::from_value(join).unwrap();
        (self.live.join(node, join, who, can_write, reply), hears)
    }
}

fn hear(hears: &Receiver<Value>, kind: &str) -> Value {
    loop {
        let wait = hears.recv_timeout(Duration::from_secs(60));
        let said = wait.unwrap_or_else(|_| panic!("no {kind} came"));
        if said["type"] == kind {
            return said;
        }
    }
}

/// Eve may only read. That is no way to throw Dana out while they write.
#[test]
fn a_reader_does_not_throw_a_writer_out() {
    let stage = stage();
    let (_dana, dana_hears) = stage.join("dana", true, json!({ "client": "a" }));
    hear(&dana_hears, "welcome");
    let (_eve, eve_hears) = stage.join("eve", false, json!({ "client": "b" }));
    let here = hear(&eve_hears, "welcome")["here"].clone();
    let known = here[0]["client"].clone();
    let (_again, again_hears) = stage.join("eve", false, json!({ "client": known }));
    hear(&again_hears, "welcome");
    let closed = dana_hears.try_iter().find(|said| said["type"] == "closed");
    assert_eq!(closed, None, "Eve threw Dana out");
}

/// Dana's connection is gone for a moment, with a word that is not sent yet. Eve
/// may write as well, and writes something under the name of Dana's editor.
#[test]
fn nobody_else_answers_for_what_one_typed() {
    let stage = stage();
    let mut dana = Editor {
        client: "a".into(),
        ..Editor::default()
    };
    let (seat, hears) = stage.join("dana", true, json!({ "client": "a" }));
    dana.hear(&hear(&hears, "welcome"));
    drop(seat);
    dana.ready = false;
    dana.mine.push(Change::between("one", "one from Dana"));

    let (eve, eve_hears) = stage.join("eve", true, json!({ "client": "a" }));
    let version = hear(&eve_hears, "welcome")["version"].clone();
    let change = Change::between("one", "Eve, one");
    let push = json!({ "type": "push", "version": version, "changes": [change] });
    eve.ask(&push.to_string()).unwrap();
    hear(&eve_hears, "updates");
    drop(eve);

    // It comes back the way a page does that was loaded again a while later.
    let (seat, hears) = stage.join("dana", true, json!({ "client": "a" }));
    dana.hear(&hear(&hears, "welcome"));
    if let Some(push) = dana.next() {
        seat.ask(&push.to_string()).unwrap();
        hear(&hears, "updates");
    }
    stage.live.settle("page");
    let text = stage.file.0.lock().unwrap().0.clone();
    assert!(text.contains("from Dana"), "the file has only {text:?}");
}

/// Each change is put into the whole text, so many small ones in a large text
/// are hours of work for one message. Whoever reads the file waits for that.
#[test]
fn one_message_is_not_work_for_hours() {
    let stage = stage();
    let large = 1_000_000;
    *stage.file.0.lock().unwrap() = ("x".repeat(large), 1);
    let (eve, hears) = stage.join("eve", true, json!({ "client": "a" }));
    hear(&hears, "welcome");
    let changes: Vec<Value> = (0..50_000).map(|n| json!([large + n, [0, "y"]])).collect();
    let push = json!({ "type": "push", "version": 0, "changes": changes });
    eve.ask(&push.to_string()).unwrap();
    let (done, wait) = channel();
    let live = stage.live.clone();
    std::thread::spawn(move || {
        live.settle("page");
        let _ = done.send(());
    });
    let settled = wait.recv_timeout(Duration::from_secs(20));
    assert_eq!(settled, Ok(()), "somebody who only wants to read waits");
    // They start again from the text, and a change that makes sense is taken.
    hear(&hears, "welcome");
    let push = json!({ "type": "push", "version": 0, "changes": [[large, [0, "y"]]] });
    eve.ask(&push.to_string()).unwrap();
    hear(&hears, "updates");
}

/// Moving one change over everything that somebody missed takes as many steps as
/// both have parts.
#[test]
fn a_change_in_many_parts_does_not_go_over_thousands_of_others() {
    let stage = stage();
    let large = 200_000;
    *stage.file.0.lock().unwrap() = ("x".repeat(large), 1);
    let (dana, dana_hears) = stage.join("dana", true, json!({ "client": "a" }));
    hear(&dana_hears, "welcome");
    for n in 0..400 {
        let changes = [json!([large + n, [0, "y"]])];
        dana.ask(&json!({ "type": "push", "version": n, "changes": changes }).to_string())
            .unwrap();
        hear(&dana_hears, "updates");
    }
    let (eve, hears) = stage.join("eve", true, json!({ "client": "b" }));
    hear(&hears, "welcome");
    let parts: Vec<Value> = (0..large / 2)
        .flat_map(|_| [json!(1), json!([1, "z"])])
        .collect();
    let push = json!({ "type": "push", "version": 0, "changes": [parts] });
    eve.ask(&push.to_string()).unwrap();
    let again = hear(&hears, "welcome");
    assert_eq!(
        again["version"], 400,
        "they start from the text as it is now"
    );
}

/// An editor waits for the answer to what it sent. One that does not could send
/// far more than anybody can work through, and all of it would be kept.
#[test]
fn what_waits_has_an_end() {
    let stage = stage();
    let (eve, hears) = stage.join_at("slow", "eve", true, json!({ "client": "a" }));
    let push = json!({ "type": "push", "version": 0, "changes": [] }).to_string();
    eve.ask(&push).expect("the first one");
    assert!(eve.ask(&push).is_err(), "it waits for the first one");
    let at = json!({ "type": "at", "version": 0, "ranges": [] }).to_string();
    let taken = (0..100_000).take_while(|_| eve.ask(&at).is_ok()).count();
    assert!((100..5000).contains(&taken), "{taken}");
    hear(&hears, "welcome");
    // Once that is done, everything goes on.
    stage.live.settle("slow");
    eve.ask(&push).expect("there is room again");
}

/// What people really do is far from those limits: a word replaced in two
/// thousand places while others typed, and a book that is pasted.
#[test]
fn a_large_change_by_a_person_is_taken() {
    let stage = stage();
    let line = "a word here\n";
    *stage.file.0.lock().unwrap() = (line.repeat(2000), 1);
    let (dana, dana_hears) = stage.join("dana", true, json!({ "client": "a" }));
    hear(&dana_hears, "welcome");
    let (eve, hears) = stage.join("eve", true, json!({ "client": "b" }));
    hear(&hears, "welcome");
    let length = line.len() * 2000;
    for n in 0..300 {
        let changes = [json!([length + n, [0, "."]])];
        let push = json!({ "type": "push", "version": n, "changes": changes });
        dana.ask(&push.to_string()).unwrap();
        hear(&dana_hears, "updates");
    }
    // Made for the text from before all of that.
    let mut places: Vec<Value> = (0..2000)
        .flat_map(|_| [json!(2), json!([4, "sail"]), json!(6)])
        .collect();
    places.push(json!([0, "x".repeat(900_000)]));
    let push = json!({ "type": "push", "version": 0, "changes": [places] });
    eve.ask(&push.to_string()).unwrap();
    // It is taken, and nobody starts again.
    loop {
        let next = hears.recv_timeout(Duration::from_secs(120)).unwrap();
        assert_ne!(next["type"], "welcome");
        let own = |one: &Value| one["by"] == "eve";
        let updates = next["updates"].as_array();
        if updates.is_some_and(|all| all.iter().any(own)) {
            break;
        }
    }
    stage.live.settle("page");
    let text = stage.file.0.lock().unwrap().0.clone();
    assert_eq!(text.matches("a sail here\n").count(), 2000);
    assert_eq!(text.len(), length + 300 + 900_000);
}
