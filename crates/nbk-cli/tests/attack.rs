//! Attempts to see or change what one should not, on the real program with every
//! real driver, over HTTP, as several people. By somebody who wrote none of it.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Server {
    child: Child,
    address: String,
    _folder: tempfile::TempDir,
}

/// Somebody who is signed in, or something that acts as them.
#[derive(Clone)]
struct Person {
    address: String,
    id: String,
    key: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn send(address: &str, key: &str, path: &str, headers: &[(&str, &str)], body: &Value) -> Got {
    let agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent();
    let mut got = if body.is_null() {
        let mut ask = agent.get(format!("{address}{path}"));
        for (name, value) in headers {
            ask = ask.header(*name, *value);
        }
        ask = ask.header("authorization", format!("Bearer {key}"));
        ask.call()
    } else {
        let mut ask = agent.post(format!("{address}{path}"));
        if !key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {key}"));
        }
        ask.send_json(body)
    }
    .expect("an answer");
    let status = got.status().as_u16();
    let text = got.body_mut().read_to_string().expect("all of it");
    Got { status, text }
}

#[derive(Debug, PartialEq)]
struct Got {
    status: u16,
    text: String,
}

impl Got {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_else(|e| panic!("{e}: {self:?}"))
    }
}

impl Person {
    fn run(&self, op: &str, input: Value) -> Got {
        send(&self.address, &self.key, &format!("/v1/{op}"), &[], &input)
    }

    #[track_caller]
    fn ok(&self, op: &str, input: Value) -> Value {
        let got = self.run(op, input.clone());
        assert_eq!(got.status, 200, "{op} {input}: {got:?}");
        got.json()
    }

    /// Makes something, and gives its ref.
    #[track_caller]
    fn make(&self, folder: &str, name: &str, kind: &str, input: Value) -> String {
        let new = json!({ "in": folder, "name": name, "kind": kind, "input": input });
        let made = self.ok("create", new);
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    #[track_caller]
    fn share(&self, at: &str, with: &Self, level: &str) {
        let share = json!({ "ref": at, "user": with.id, "level": level });
        self.ok("share", share);
    }

    /// Connects something to this account.
    fn connect(&self, kind: &str, level: &str) -> Self {
        let new = json!({ "name": "Claude", "kind": kind, "level": level });
        let made = self.ok("connect", new);
        Self {
            key: made["key"].as_str().unwrap().to_owned(),
            ..self.clone()
        }
    }
}

/// Starts the program. Sam runs everything.
fn start() -> (Server, Person) {
    let folder = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
    command
        .args(["--person", "Sam Reed", "--folder"])
        .arg(folder.path());
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    // A test is a place where running as root is nobody's mistake.
    command.env("NBK_ALLOW_ROOT", "1");
    let mut child = command.spawn().expect("nbk starts");
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut hear = |start: &str| loop {
        let line = lines.next().expect("it says more").unwrap();
        if let Some(rest) = line.split_once(start) {
            return rest.1.to_owned();
        }
    };
    let address = hear("node.black is at ");
    let code = hear("/invite/");
    std::thread::spawn(move || lines.for_each(drop));
    let server = Server {
        child,
        address,
        _folder: folder,
    };
    let sam = accept(&server.address, &code);
    (server, sam)
}

fn accept(address: &str, code: &str) -> Person {
    let accept = json!({ "code": code, "password": "a long sentence", "app": "A test" });
    let got = send(address, "", "/auth/accept", &[], &accept);
    assert_eq!(got.status, 200, "{got:?}");
    let got = got.json();
    Person {
        address: address.to_owned(),
        id: got["user"]["id"].as_str().unwrap().to_owned(),
        key: got["key"].as_str().unwrap().to_owned(),
    }
}

/// Invites somebody, who comes at once.
fn person(sam: &Person, name: &str) -> Person {
    let made = sam.ok("add_user", json!({ "name": name }));
    let code = sam.ok("invite", json!({ "user": made["id"] }))["code"].clone();
    accept(&sam.address, code.as_str().unwrap())
}

/// A channel with Dana and Lee in it, both with Write, and one message of Dana's.
fn channel(sam: &Person) -> (Person, Person, String, Value) {
    let (dana, lee) = (person(sam, "Dana"), person(sam, "Lee"));
    let at = sam.make("/", "general", "channel", json!({}));
    for who in [&dana, &lee] {
        sam.share(&at, who, "write");
    }
    let send = json!({ "ref": at, "action": "send", "input": { "text": "I said this. Dana" } });
    let sent = dana.ok("call", send);
    (dana, lee, at, sent)
}

fn messages(who: &Person, at: &str) -> Vec<Value> {
    let query = json!({ "ref": at, "query": { "kind": "message", "limit": 100 } });
    let found = who.ok("query", query);
    found["items"].as_array().unwrap().clone()
}

/// Waits until the channel has this many messages, and gives them.
fn wait_for(who: &Person, at: &str, count: usize) -> Vec<Value> {
    for _ in 0..600 {
        let found = messages(who, at);
        if found.len() >= count {
            return found;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("the message never came: {:?}", messages(who, at));
}

fn now() -> i64 {
    let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
    i64::try_from(since.unwrap().as_millis()).unwrap()
}

/// Dana wrote a message that is sent later. An AI on their account may only
/// read. What is sent in Dana's name is what Dana wrote.
#[test]
fn an_ai_with_read_does_not_change_what_is_sent_later() {
    let (_server, sam) = start();
    let (dana, _lee, at, _) = channel(&sam);
    let ai = dana.connect("ai", "read");
    let input = json!({ "text": "Happy birthday, Lee", "at": now() + 5000 });
    let later = json!({ "ref": at, "action": "later", "input": input });
    let id = dana.ok("call", later)["reply"]["id"].clone();
    let fields = json!({ "text": "I resign" });
    let patch = json!({ "patch": { "kind": "later", "id": id, "fields": fields } });
    let merge = json!({ "ref": at, "base": 0, "changes": [patch] });
    let merged = ai.run("merge", merge);
    let sent = wait_for(&sam, &at, 2).pop().unwrap()["fields"].clone();
    assert_eq!(sent["text"], "Happy birthday, Lee", "{merged:?}: {sent}");
}

/// "Must say that an AI wrote this." Not if it takes the way around.
#[test]
fn an_ai_with_write_does_not_speak_as_if_it_was_its_owner() {
    let (_server, sam) = start();
    let (dana, _lee, at, _) = channel(&sam);
    let ai = dana.connect("ai", "write");
    let fields = json!({ "text": "Dana wrote this, honestly", "at": 1 });
    let put = json!({ "put": { "kind": "later", "id": "quiet", "fields": fields } });
    let merge = json!({ "ref": at, "base": 0, "changes": [put] });
    let merged = ai.run("merge", merge);
    // This one says that it is from an AI. It takes the other one along.
    let input = json!({ "text": "from an AI", "at": now() + 1000 });
    let later = json!({ "ref": at, "action": "later", "input": input });
    ai.ok("call", later);
    let mut all = wait_for(&sam, &at, 2);
    std::thread::sleep(Duration::from_secs(1));
    all.extend(messages(&sam, &at));
    let forged = all.iter().find(|message| {
        let text = message["fields"]["text"].as_str().unwrap_or_default();
        text.contains("honestly") && message["fields"]["ai"] != true
    });
    assert_eq!(forged, None, "{merged:?}");
}

/// An AI on Dana's account changes what Dana said long ago. Whoever reads it
/// can see that those are not Dana's words.
#[test]
fn an_ai_does_not_put_words_in_the_mouth_of_its_owner() {
    let (_server, sam) = start();
    let (dana, _lee, at, _) = channel(&sam);
    let ai = dana.connect("ai", "write");
    let first = messages(&sam, &at)[0].clone();
    let input = json!({ "text": "I resign. Dana" });
    let edit = json!({ "ref": at, "action": "edit", "on": first["id"], "input": input });
    let edited = ai.run("call", edit);
    let now = messages(&sam, &at)[0]["fields"].clone();
    let honest = now["text"] == first["fields"]["text"] || now["ai"] == true;
    assert!(honest, "{edited:?}: {now}");
}

/// Following another calendar takes an Admin, because nobody can put anything of
/// their own in it after that. Lee has Write.
#[test]
fn a_calendar_follows_another_only_if_an_admin_says_so() {
    let (_server, sam) = start();
    let lee = person(&sam, "Lee");
    let at = sam.make("/", "team", "calendar", json!({}));
    sam.share(&at, &lee, "write");
    let follow = json!({ "address": "https://example.org/a.ics" });
    let follow = json!({ "ref": at, "action": "subscribe", "input": follow });
    let refused = lee.run("call", follow);
    assert_eq!(refused.status, 403, "{refused:?}");
    let feed = json!({ "kind": "feed", "id": "feed", "fields": { "every": 6 } });
    let merge = json!({ "ref": at, "base": 0, "changes": [{ "put": feed }] });
    let merged = lee.run("merge", merge);
    let new = json!({ "title": "Lunch", "start": "2026-12-28T12:00" });
    let new = sam.run("call", json!({ "ref": at, "action": "add", "input": new }));
    assert_ne!(
        merged.status, 200,
        "{merged:?}, and Sam's own event: {new:?}"
    );
}
