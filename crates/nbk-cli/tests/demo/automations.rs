//! A mail that goes out over the mail server of the demo becomes a row and a
//! message in a channel, on the real server and by itself.

use super::{Demo, whole};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Scene {
    demo: Demo,
    dana: String,
}

impl Scene {
    fn ok(&self, op: &str, input: Value) -> Value {
        self.demo.ok(&format!("/v1/{op}"), &self.dana, input)
    }

    fn make(&self, folder: &str, name: &str, kind: &str, input: Value) {
        let new = json!({ "in": folder, "name": name, "kind": kind, "input": input });
        self.ok("create", new);
    }

    fn call(&self, at: &str, action: &str, input: Value) -> Value {
        let call = json!({ "ref": at, "action": action, "input": input });
        self.ok("call", call)["reply"].clone()
    }

    fn records(&self, at: &str, kind: &str) -> Vec<Value> {
        let query = json!({ "ref": at, "query": { "kind": kind, "limit": 1000 } });
        let found = self.ok("query", query)["items"].clone();
        found.as_array().expect("records").clone()
    }

    /// Asks until something is there. Mail takes its time, and this computer may
    /// be busy.
    fn wait<T>(&self, what: &str, look: impl Fn() -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = look() {
                return found;
            }
            let runs = || self.records("/work/letters", "run");
            assert!(
                start.elapsed() < Duration::from_secs(180),
                "{what} never came. The runs: {:?}",
                runs()
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

#[test]
fn a_mail_becomes_a_row_and_a_message() {
    let folder = tempfile::tempdir().unwrap();
    let demo = Demo::of(whole(&folder.path().join("demo"), &[]));
    let dana = demo.sign_in("dana");
    let it = Scene { demo, dana };
    it.make("/", "work", "folder", json!({}));
    it.make("/work", "found", "table", json!({ "template": "empty" }));
    it.make("/work", "talk", "channel", json!({}));
    it.make("/work", "letters", "automation", json!({}));
    let has = json!({ "what": "{start.subject}", "is": "has", "value": "rudder" });
    let steps = json!([
        { "id": "row", "does": "call", "at": "/work/found", "action": "add",
          "input": { "title": "{start.subject}" } },
        { "id": "say", "does": "call", "at": "/work/talk", "action": "send",
          "input": { "text": "{start.name} wrote: {row|link}" } },
        { "id": "answer", "does": "call", "at": "/support", "action": "send",
          "input": { "to": "{start.from}", "subject": "Thank you", "text": "We look at it." } },
    ]);
    let start = json!({ "when": "happens", "at": "/support", "what": "added",
                        "record": "message", "only": [has] });
    // It was just made, so there is nothing in it that Dana has not seen.
    let save = json!({ "ref": "/work/letters", "action": "save", "base": 0,
                       "input": { "start": start, "steps": steps, "on": true } });
    assert_eq!(it.ok("call", save)["reply"]["on"], true);

    // The demo is full of letters, and none of them has just arrived.
    let letter = json!({ "to": ["support@tidewater.example"],
                         "subject": "The rudder is loose", "text": "It wobbles." });
    it.call("/users/dana/mail", "send", letter);
    let row = it.wait("the row", || it.records("/work/found", "row").pop());
    assert_eq!(row["fields"]["title"], "The rudder is loose");
    let said = it.wait("the message", || it.records("/work/talk", "message").pop());
    let text = said["fields"]["text"].as_str().unwrap();
    let link = format!("#row/{})", row["id"].as_str().unwrap());
    assert!(
        text.contains("[The rudder is loose](node:") && text.ends_with(&link),
        "{text}"
    );
    assert_eq!(said["fields"]["through"], "letters");

    // Dana may send mail at once. What this writes for Dana waits, like what an AI
    // writes, so that somebody can still say no.
    let answer = it.wait("the answer", || {
        let mut all = it.records("/support", "outgoing").into_iter();
        all.find(|mail| mail["fields"]["subject"] == "Thank you")
    });
    let run = it.wait("the end of the run", || {
        let mut all = it.records("/work/letters", "run").into_iter();
        all.find(|run| run["fields"]["state"] == "done")
    });
    assert_eq!(answer["fields"]["ai"], true, "{answer}");
    let goes = answer["fields"]["at"].as_i64().unwrap();
    let began = run["fields"]["at"].as_i64().unwrap();
    assert!(
        goes >= began + 60_000,
        "it goes out after {} ms",
        goes - began
    );

    // All of it is taken back at once. The answer has not gone out yet, so that one
    // as well.
    let undone = it.ok("undo", json!({ "changes": run["fields"]["changes"] }));
    assert_eq!(undone["skipped"], json!([]), "{undone}");
    assert_eq!(it.records("/work/found", "row").len(), 0);
    let mut left = it.records("/support", "outgoing").into_iter();
    assert!(left.all(|mail| mail["fields"]["subject"] != "Thank you"));
}
