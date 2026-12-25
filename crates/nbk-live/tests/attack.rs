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
    fn read(&self, _: &str) -> Result<File, Trouble> {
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
        (self.live.join("page", join, who, can_write, reply), hears)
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
