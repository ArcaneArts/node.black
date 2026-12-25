//! Attempts to see or change what one should not, on the real program with every
//! real driver, over HTTP, as several people. By somebody who wrote none of it.

#[path = "attack/links.rs"]
mod links;
#[path = "attack/live.rs"]
mod live;
#[path = "attack/mcp.rs"]
mod mcp;
#[path = "attack/phone.rs"]
mod phone;
#[path = "attack/texts.rs"]
mod texts;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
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

/// Keeps its connections. One for each request would use up every port there is.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    let agent = ureq::Agent::config_builder().http_status_as_error(false);
    let agent = agent.timeout_global(Some(Duration::from_secs(120)));
    let agent = agent
        .max_idle_connections(64)
        .allow_non_standard_methods(true);
    agent.max_idle_connections_per_host(16).build().new_agent()
});

fn send(address: &str, key: &str, path: &str, headers: &[(&str, &str)], body: &Value) -> Got {
    let agent = &*AGENT;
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

    fn get(&self, path: &str, headers: &[(&str, &str)]) -> Got {
        send(&self.address, &self.key, path, headers, &Value::Null)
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

    fn home(&self) -> String {
        format!("node:{}", self.id)
    }
}

/// Starts the program. Sam runs everything.
fn start() -> (Server, Person) {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path().to_owned();
    start_in(folder, &at)
}

fn start_in(folder: tempfile::TempDir, at: &std::path::Path) -> (Server, Person) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
    command.args(["--person", "Sam Reed", "--folder"]).arg(at);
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

/// Eight people do the same things at the same moment, each with their own words.
/// Nobody ever gets an answer that was for somebody else.
#[test]
fn answers_go_to_whoever_asked() {
    let (_server, sam) = start();
    let people: Vec<_> = (0..8)
        .map(|n| person(&sam, &format!("Person{n}")))
        .collect();
    let all: Vec<_> = people
        .iter()
        .enumerate()
        .map(|(n, me)| {
            let (me, next) = (me.clone(), people[(n + 1) % people.len()].clone());
            std::thread::spawn(move || {
                // Long enough to be sent in pieces.
                let word = format!("the words of person {n}. ");
                let text = word.repeat(20_000);
                let new = json!({ "in": me.home(), "name": "mine.txt", "text": text });
                let at = me.ok("create", new)["entry"]["ref"].clone();
                let at = at.as_str().unwrap().to_owned();
                for round in 0..25 {
                    let mine = me.ok("me", json!({}));
                    assert_eq!(mine["user"]["id"], me.id.as_str());
                    let read = me.get(&format!("/v1/read?ref={at}"), &[]);
                    assert_eq!((read.status, read.text.len()), (200, text.len()));
                    assert!(read.text == text, "person {n}, round {round}");
                    let list = me.ok("list", json!({ "ref": me.home() }));
                    assert_eq!(list["items"].as_array().unwrap().len(), 1, "{list}");
                    let other = me.run("list", json!({ "ref": next.home() }));
                    assert_eq!(other.status, 403, "{other:?}");
                }
            })
        })
        .collect();
    for one in all {
        one.join().unwrap();
    }
}

/// "Whoever runs the server could read it as well." Somebody else with an account
/// on the same computer does not run it.
#[cfg(unix)]
#[test]
fn nobody_else_on_the_computer_reads_what_is_kept() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path().join("new/data");
    let (_server, sam) = start_in(folder, &at);
    let new = json!({ "in": sam.home(), "name": "diary.txt", "text": "Dear diary" });
    sam.ok("create", new);
    let mode = std::fs::metadata(&at).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0, "anybody can look into it: {mode:o}");
}

/// A browser asks whether its copy is still right by sending the hash. Whoever
/// has the hash and not the access learns nothing from that.
#[test]
fn asking_whether_a_file_changed_tells_nothing() {
    let (_server, sam) = start();
    let eve = person(&sam, "Eve");
    sam.make("/", "closed", "folder", json!({}));
    let new = json!({ "in": "/closed", "name": "plan.txt", "text": "the plan" });
    let made = sam.ok("create", new);
    let at = made["entry"]["ref"].as_str().unwrap();
    let hash = made["entry"]["hash"].as_str().unwrap();
    let path = format!("/v1/read?ref={at}");
    let tag = format!("\"{hash}\"");
    assert_eq!(sam.get(&path, &[("if-none-match", &tag)]).status, 304);
    let plain = eve.get(&path, &[]);
    assert_eq!(plain.status, 403, "{plain:?}");
    for (name, value) in [
        ("if-none-match", tag.as_str()),
        ("if-none-match", "*"),
        ("if-range", tag.as_str()),
        ("range", "bytes=0-0"),
        ("range", "bytes=99999-"),
        ("accept", "text/markdown"),
    ] {
        assert_eq!(eve.get(&path, &[(name, value)]), plain, "{name}: {value}");
    }
}

/// Acting as somebody, in every place where it can be asked for.
#[test]
fn only_somebody_who_runs_everything_acts_as_others() {
    let (_server, sam) = start();
    let (eve, max) = (person(&sam, "Eve"), person(&sam, "Max"));
    sam.share("/users", &max, "admin");
    let new = json!({ "in": eve.home(), "name": "diary.txt", "text": "Dear diary" });
    eve.ok("create", new);
    let ai = sam.connect("ai", "admin");
    let diary = "ref=/users/eve/diary.txt&act_as=eve";
    let read = sam.get(&format!("/v1/read?{diary}"), &[]);
    assert_eq!((read.status, read.text.as_str()), (200, "Dear diary"));
    for (who, name) in [(&max, "Max"), (&ai, "Sam's AI")] {
        let read = who.get(&format!("/v1/read?{diary}"), &[]);
        assert_eq!(read.status, 403, "{name}: {read:?}");
        let me = who.run("me", json!({ "act_as": "eve" }));
        // The same for somebody who is not there.
        let nobody = who.run("me", json!({ "act_as": "nobody" }));
        assert_eq!((me.status, &me), (403, &nobody), "{name}");
    }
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

/// "Nobody can say something in somebody else's name, or change what somebody
/// else said." Lee tries, with everything a member of a channel can send.
#[test]
fn a_member_of_a_channel_speaks_only_for_themselves() {
    let (_server, sam) = start();
    let (dana, lee, at, sent) = channel(&sam);
    let before = messages(&sam, &at);
    let id = before[0]["id"].clone();
    let fields = &before[0]["fields"];
    let patch =
        |fields: Value| json!({ "patch": { "kind": "message", "id": id, "fields": fields } });
    let mut forged = fields.clone();
    forged["n"] = json!(2);
    forged["line"] = json!(2);
    let reaction = json!({ "message": id, "user": dana.id, "emoji": "👍" });
    let merge = |change: Value| json!({ "ref": at, "base": 0, "changes": [change] });
    let mut tries = vec![
        (
            "changing it",
            "merge",
            merge(patch(json!({ "text": "I never said this" }))),
        ),
        (
            "taking it over",
            "merge",
            merge(patch(json!({ "from": lee.id }))),
        ),
        (
            "emptying it",
            "merge",
            merge(patch(json!({ "text": "", "gone": 1 }))),
        ),
        (
            "removing it",
            "merge",
            merge(json!({ "remove": { "kind": "message", "id": id } })),
        ),
        (
            "a message from Dana",
            "merge",
            merge(json!({ "put": { "kind": "message", "id": "forged", "fields": forged } })),
        ),
        (
            "a reaction from Dana",
            "merge",
            merge(json!({ "put": { "kind": "reaction", "id": "x", "fields": reaction } })),
        ),
    ];
    for action in ["edit", "delete", "close"] {
        let call = json!({ "ref": at, "action": action, "on": id, "input": {} });
        tries.push((action, "call", call));
    }
    tries.push((
        "taking it back",
        "undo",
        json!({ "changes": [sent["change"]] }),
    ));
    tries.push((
        "all of Dana's",
        "undo_since",
        json!({ "since": 0, "user": "dana" }),
    ));
    let mut wrong = Vec::new();
    let count = json!({ "ref": at, "query": { "kind": "reaction" } });
    for (what, op, input) in tries {
        let got = lee.run(op, input);
        let now = messages(&sam, &at);
        if now != before {
            wrong.push(format!("{what} worked ({}): {}", got.status, json!(now)));
            break;
        }
        // Undo says what it did not do, and everything else says no.
        if op != "undo" && op != "undo_since" && got.status == 200 {
            wrong.push(format!("{what} was taken: {got:?}"));
        }
        let reactions = sam.ok("tally", count.clone());
        assert_eq!(reactions[0]["count"], 0, "{what}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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

/// Dana and Lee talk to each other. Sam runs everything, and Eve is somebody
/// else. Neither finds a word of it, or that it is there, in any operation.
#[test]
fn a_conversation_is_only_for_the_people_in_it() {
    let (_server, sam) = start();
    let (dana, lee, eve) = (
        person(&sam, "Dana"),
        person(&sam, "Lee"),
        person(&sam, "Eve"),
    );
    let at = dana.make(&dana.home(), "Lee", "direct", json!({ "people": [lee.id] }));
    dana.share(&at, &lee, "write");
    let send = json!({ "ref": at, "action": "send", "input": { "text": "about the zebra" } });
    lee.ok("call", send);
    assert_eq!(messages(&dana, &at).len(), 1);
    let kinds = sam.ok("kinds", json!({}));
    assert!(kinds.to_string().contains("direct"));

    let mut told = Vec::new();
    let about = json!({ "ref": at });
    let numbers: Vec<i64> = (0..200).collect();
    for (who, name) in [(&sam, "Sam"), (&eve, "Eve")] {
        for (op, input) in [
            ("get", about.clone()),
            ("describe", about.clone()),
            ("list", about.clone()),
            ("get_access", about.clone()),
            ("get_status", about.clone()),
            ("history", about.clone()),
            ("here", about.clone()),
            (
                "query",
                json!({ "ref": at, "query": { "kind": "message" } }),
            ),
            ("record_changes", json!({ "ref": at, "after": 0 })),
            ("find", json!({ "kind": "direct" })),
            ("find", json!({ "shape": "messages" })),
            ("shared", json!({})),
            ("activity", json!({})),
            ("changes", json!({ "after": 0 })),
            ("opened_by", json!({ "user": "dana" })),
            ("list_trash", json!({})),
            ("undo", json!({ "changes": numbers, "preview": true })),
            (
                "undo_since",
                json!({ "since": 0, "user": "lee", "preview": true }),
            ),
            ("get_usage", json!({ "ref": "/users" })),
        ] {
            let got = who.run(op, input);
            // Their own mistakes come back in an error, so only answers count.
            let telling = got.text.contains("zebra") || got.text.contains(&at);
            if got.status == 200 && telling {
                told.push(format!(
                    "{name} by {op}: {}",
                    &got.text[..got.text.len().min(300)]
                ));
            }
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// A shared inbox. Everybody who shares it reads the mail, and nobody somebody
/// else's draft.
#[test]
fn a_draft_in_a_shared_inbox_is_its_writers() {
    let (_server, sam) = start();
    let (dana, lee) = (person(&sam, "Dana"), person(&sam, "Lee"));
    let at = sam.make("/", "support", "inbox", json!({}));
    sam.share(&at, &dana, "write");
    sam.share(&at, &lee, "read");
    let mail = "From: Kim <kim@example.org>\r\nTo: support@example.org\r\n\
                Subject: My boat\r\nMessage-ID: <1@example.org>\r\n\
                Date: Thu, 24 Dec 2026 10:00:00 +0000\r\n\r\nIt leaks.\r\n";
    let bring = json!({ "ref": at, "action": "bring_in", "input": { "text": mail } });
    dana.ok("call", bring);
    let input = json!({ "to": ["kim@example.org"], "subject": "Your zebra", "text": "x" });
    let draft = json!({ "ref": at, "action": "save_draft", "input": input });
    lee.ok("call", draft);
    let mut told = Vec::new();
    for (who, name) in [(&sam, "Sam"), (&dana, "Dana")] {
        for (op, input) in [
            ("query", json!({ "ref": at, "query": { "kind": "draft" } })),
            ("tally", json!({ "ref": at, "query": { "kind": "draft" } })),
            ("record_changes", json!({ "ref": at, "after": 0 })),
            ("list", json!({ "ref": at })),
            ("activity", json!({})),
            ("history", json!({ "ref": at })),
            (
                "call",
                json!({ "ref": at, "action": "find", "input": { "text": "zebra" } }),
            ),
        ] {
            let got = who.run(op, input);
            let counts = op == "tally" && got.json()[0]["count"] != 0;
            if got.text.contains("zebra") || counts {
                told.push(format!("{name} by {op}: {}", got.text));
            }
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
    // With Read, Lee sends nothing in the name of support.
    let input = json!({ "to": ["kim@example.org"], "subject": "x", "text": "x" });
    let send = json!({ "ref": at, "action": "send", "input": input });
    assert_eq!(lee.run("call", send).status, 403);
}

/// What only an Admin may do is not undone by somebody with Write. Sam runs the
/// inbox of support, and decides which addresses it writes from.
#[test]
fn undo_with_write_is_no_way_to_be_an_admin() {
    let (_server, sam) = start();
    let lee = person(&sam, "Lee");
    let at = sam.make("/", "support", "inbox", json!({}));
    sam.share(&at, &lee, "write");
    let address =
        |to: &str| json!({ "ref": at, "action": "save_identity", "input": { "address": to } });
    let refused = lee.run("call", address("lee@example.org"));
    assert_eq!(refused.status, 403, "{refused:?}");
    let shown = || {
        let query = json!({ "ref": at, "query": { "kind": "identity" } });
        sam.ok("query", query)["items"].clone()
    };
    let made = sam.ok("call", address("boss@example.org"));
    let id = shown()[0]["id"].clone();
    let gone = json!({ "ref": at, "action": "remove_identity", "on": id, "input": {} });
    let gone = sam.ok("call", gone);
    assert_eq!(shown(), json!([]));
    let mut wrong = Vec::new();
    for (what, change) in [("removing", &gone), ("saving", &made)] {
        let before = shown();
        let undone = lee.run("undo", json!({ "changes": [change["change"]] }));
        if shown() != before {
            wrong.push(format!("Lee took back {what}: {undone:?}"));
        }
        // For the next one it is there again.
        sam.ok("call", address("boss@example.org"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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

/// Dana has a private event in a calendar of the team. The others see that Dana
/// is busy, and not a word more, wherever they look.
#[test]
fn a_private_event_says_busy_and_nothing_else() {
    let (_server, sam) = start();
    let (dana, lee) = (person(&sam, "Dana"), person(&sam, "Lee"));
    let at = sam.make("/", "team", "calendar", json!({}));
    sam.share(&at, &dana, "write");
    sam.share(&at, &lee, "read");
    let act = |action: &str, on: Value, input: Value| {
        let mut call = json!({ "ref": at, "action": action, "input": input });
        if !on.is_null() {
            call["on"] = on;
        }
        dana.ok("call", call)
    };
    let event = json!({
        "title": "zebra lawyer", "start": "2026-12-28T12:00", "end": "PT45M", "private": true,
        "place": "okapi street", "notes": "about the gnu",
    });
    act("add", Value::Null, event);
    let events = json!({ "ref": at, "query": { "kind": "event" } });
    let id = dana.ok("query", events)["items"][0]["id"].clone();
    act(
        "change",
        id.clone(),
        json!({ "title": "zebra judge", "notes": "the gnu won" }),
    );
    act("move", id.clone(), json!({ "start": "2026-12-29T15:00" }));
    let window = json!({ "from": "2026-12-20", "to": "2027-01-10" });
    let look = json!({ "ref": at, "action": "look", "input": window });
    let seen = dana.ok("call", look.clone());
    assert!(seen.to_string().contains("zebra judge"), "{seen}");

    let words = ["zebra", "okapi", "gnu", "lawyer", "judge"];
    let part = |kind: &str, id: &Value| format!("{at}#{kind}/{}", id.as_str().unwrap());
    let numbers: Vec<i64> = (0..100).collect();
    let mut told = Vec::new();
    for (who, name) in [(&sam, "Sam"), (&lee, "Lee")] {
        let mut asks = vec![
            ("call", look.clone()),
            (
                "call",
                json!({ "ref": at, "action": "busy", "input": window }),
            ),
            (
                "call",
                json!({ "ref": at, "action": "open", "on": id, "input": {} }),
            ),
            ("activity", json!({})),
            ("activity", json!({ "under": at })),
            ("history", json!({ "ref": at })),
            ("history", json!({ "ref": part("event", &id) })),
            ("record_changes", json!({ "ref": at, "after": 0 })),
            ("changes", json!({ "after": 0 })),
            ("list", json!({ "ref": at })),
            ("get_status", json!({ "ref": at })),
            ("notices", json!({})),
            ("undo", json!({ "changes": numbers, "preview": true })),
            (
                "undo_since",
                json!({ "since": 0, "user": "dana", "preview": true }),
            ),
            ("get_record", json!({ "ref": part("event", &id) })),
            ("read", json!({ "ref": part("event", &id) })),
            ("read", json!({ "ref": at })),
            ("search", json!({ "text": "zebra" })),
            ("suggest", json!({ "text": "zeb" })),
        ];
        let kinds = [
            "event", "change", "guest", "answer", "mine", "detail", "details", "reminder", "letter",
        ];
        for kind in kinds {
            asks.push(("query", json!({ "ref": at, "query": { "kind": kind } })));
        }
        for (op, input) in asks {
            let got = who.run(op, input.clone());
            // What they ask for themselves can come back in the answer.
            let asked = input.to_string();
            let found = words
                .iter()
                .find(|w| got.text.contains(**w) && !asked.contains(**w));
            if let Some(word) = found {
                told.push(format!("{name} finds {word} by {op} {asked}: {}", got.text));
            }
        }
    }
    assert!(told.is_empty(), "{}", told.join("\n"));
}

/// Dana says something, changes it, deletes it, agrees, and votes. All of that is
/// Dana's. Lee, who may write in the channel too, takes each of it back.
#[test]
fn nobody_takes_back_what_somebody_else_did_with_their_words() {
    let mut wrong = Vec::new();
    for what in ["edit", "delete", "react", "vote"] {
        let (_server, sam) = start();
        let (dana, lee, at, _) = channel(&sam);
        let act = |action: &str, on: &Value, input: Value| {
            let mut call = json!({ "ref": at, "action": action, "input": input });
            if !on.is_null() {
                call["on"] = on.clone();
            }
            dana.ok("call", call)
        };
        let mut id = messages(&dana, &at)[0]["id"].clone();
        let done = match what {
            "edit" => act("edit", &id, json!({ "text": "I take that back. Dana" })),
            "delete" => act("delete", &id, json!({})),
            "react" => act("react", &id, json!({ "emoji": "👍" })),
            _ => {
                let poll = json!({ "question": "Lunch?", "options": ["Yes", "No"] });
                act("poll", &Value::Null, poll);
                id = messages(&dana, &at)[1]["id"].clone();
                act("vote", &id, json!({ "picks": [0] }))
            }
        };
        let all = || {
            let of = |kind: &str| {
                let query = json!({ "ref": at, "query": { "kind": kind, "limit": 100 } });
                sam.ok("query", query)["items"].clone()
            };
            json!([of("message"), of("reaction"), of("vote")])
        };
        let before = all();
        let undone = lee.run("undo", json!({ "changes": [done["change"]] }));
        let now = all();
        if now != before {
            wrong.push(format!("{what}: {undone:?}\n  was {before}\n  now {now}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
