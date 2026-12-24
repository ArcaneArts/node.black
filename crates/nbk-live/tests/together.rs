//! Several editors in one text, with everything that goes wrong in real life:
//! connections that drop, an AI that rewrites the file, a server that dies at any
//! moment. Whatever happens, every word that was typed is in the file exactly
//! once, and everybody sees the same.
//!
//! The editors here follow the same steps as the one in the browser, and the
//! server is a real process that is really killed.

use nbk_live::{Change, Update, length};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// Random numbers, the same ones every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % sides as u64) as usize
    }
}

struct Server {
    child: Child,
    to: ChildStdin,
    from: Receiver<Value>,
}

impl Server {
    fn start(folder: &Path) -> Self {
        // Next to the test itself, in the folder for examples.
        let here = std::env::current_exe().unwrap();
        let example = here
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples/try");
        let mut child = Command::new(example)
            .arg(folder)
            .envs([("QUIET", "15"), ("MOST", "60"), ("LINGER", "40")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("cargo test builds the example `try`");
        let to = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (send, from) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                // A line that was cut off when the server died says nothing.
                let Ok(value) = serde_json::from_str(&line) else {
                    break;
                };
                if send.send(value).is_err() {
                    break;
                }
            }
        });
        Self { child, to, from }
    }
    fn say(&mut self, value: &Value) {
        // It may just have died, which is the point.
        let _ = writeln!(self.to, "{value}").and_then(|()| self.to.flush());
    }
    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

/// One editor.
struct Editor {
    client: String,
    /// Its connection, or none while it is away.
    connection: Option<String>,
    session: Option<String>,
    version: u64,
    /// The text everybody has at this version.
    known: String,
    /// What was typed since.
    mine: Vec<Change>,
    waiting: bool,
    /// How many of its changes were confirmed.
    confirmed: u64,
    ready: bool,
}

impl Editor {
    fn text(&self) -> String {
        let text = self.known.clone();
        self.mine
            .iter()
            .fold(text, |text, change| change.apply(&text).unwrap())
    }

    /// Somebody else's change, or one of its own coming back.
    fn take(&mut self, update: &Update) {
        self.version += 1;
        self.known = update.change.apply(&self.known).unwrap();
        if update.client == self.client && !self.mine.is_empty() {
            self.mine.remove(0);
            self.confirmed += 1;
            return;
        }
        self.move_over(update.change.clone());
    }

    fn move_over(&mut self, mut other: Change) {
        for change in &mut self.mine {
            let next = change.over(&other, false).unwrap();
            other = other.over(change, true).unwrap();
            *change = next;
        }
    }

    fn hear(&mut self, say: &Value) {
        let updates = || serde_json::from_value::<Vec<Update>>(say["updates"].clone()).unwrap();
        match say["type"].as_str().unwrap() {
            "welcome" => {
                self.session = say["session"].as_str().map(str::to_owned);
                if let Some(text) = say["text"].as_str() {
                    // Some of its changes may have arrived without an answer.
                    let accepted = say["accepted"].as_u64().unwrap();
                    while self.confirmed < accepted {
                        let change = self.mine.remove(0);
                        self.known = change.apply(&self.known).unwrap();
                        self.confirmed += 1;
                    }
                    self.move_over(Change::between(&self.known, text));
                    text.clone_into(&mut self.known);
                    self.version = say["version"].as_u64().unwrap();
                } else {
                    updates().iter().for_each(|update| self.take(update));
                    assert_eq!(self.version, say["version"].as_u64().unwrap());
                }
                (self.waiting, self.ready) = (false, true);
            }
            "updates" => {
                assert_eq!(
                    say["version"].as_u64().unwrap(),
                    self.version,
                    "{} missed something",
                    self.client
                );
                let updates = updates();
                if updates.iter().any(|update| update.client == self.client) {
                    self.waiting = false;
                }
                updates.iter().for_each(|update| self.take(update));
            }
            "closed" => {
                self.connection = None;
                self.ready = false;
            }
            "saved" | "here" => {}
            other => panic!("{other}: {say}"),
        }
    }

    /// Sends what was typed, one batch at a time.
    fn push(&mut self, server: &mut Server) {
        let Some(connection) = self.connection.as_ref().filter(|_| self.ready) else {
            return;
        };
        if !self.waiting && !self.mine.is_empty() {
            let say = json!({ "type": "push", "version": self.version, "changes": self.mine });
            server.say(&json!({ "ask": connection, "say": say }));
            self.waiting = true;
        }
    }
}

struct World {
    folder: PathBuf,
    server: Server,
    editors: Vec<Editor>,
    /// Every word that was typed.
    words: Vec<String>,
    connections: u64,
    dice: Dice,
}

impl World {
    fn new(folder: &Path, seed: u64, many: usize) -> Self {
        std::fs::write(folder.join("page@1"), "# A page\r\n\r\nwith some words\r\n").unwrap();
        let editor = |i| Editor {
            client: format!("editor{i}"),
            connection: None,
            session: None,
            version: 0,
            known: String::new(),
            mine: vec![],
            waiting: false,
            confirmed: 0,
            ready: false,
        };
        Self {
            folder: folder.to_owned(),
            server: Server::start(folder),
            editors: (0..many).map(editor).collect(),
            words: vec![],
            connections: 0,
            dice: Dice(seed),
        }
    }

    fn come(&mut self, i: usize) {
        self.connections += 1;
        let connection = format!("{i}-{}", self.connections);
        let editor = &mut self.editors[i];
        self.server.say(&json!({
            "join": connection, "node": "page", "client": editor.client,
            "session": editor.session, "version": editor.version,
        }));
        editor.connection = Some(connection);
        editor.ready = false;
    }

    fn go(&mut self, i: usize) {
        if let Some(connection) = self.editors[i].connection.take() {
            self.server.say(&json!({ "leave": connection }));
            self.editors[i].ready = false;
        }
    }

    fn hear(&mut self, message: &Value) {
        let to = message["to"].as_str();
        // What is still on its way to a connection that is gone is gone too.
        let editor = self
            .editors
            .iter_mut()
            .find(|one| to.is_some() && one.connection.as_deref() == to);
        if let Some(editor) = editor {
            editor.hear(&message["say"]);
        }
    }

    /// Lets everybody send and hear for a moment.
    fn pass(&mut self, time: Duration) {
        let end = Instant::now() + time;
        loop {
            for editor in &mut self.editors {
                editor.push(&mut self.server);
            }
            let left = end.saturating_duration_since(Instant::now());
            let Ok(message) = self.server.from.recv_timeout(left) else {
                return;
            };
            self.hear(&message);
        }
    }

    fn wait_for(&mut self, key: &str) -> Value {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let message = self.server.from.recv_timeout(left).expect("an answer");
            if message.get(key).is_some() {
                return message;
            }
            self.hear(&message);
        }
    }

    /// Somebody types a word nobody else types, or takes out a few letters that
    /// are not part of one.
    fn write(&mut self, i: usize) {
        let text = self.editors[i].text();
        // Words are in brackets, and nothing is ever put inside those.
        let mut inside = false;
        let mut places = vec![0];
        let mut at = 0;
        for char in text.chars() {
            inside |= char == '<';
            at += char.len_utf16();
            inside &= char != '>';
            if !inside {
                places.push(at);
            }
        }
        let at = places[self.dice.roll(places.len())];
        let whole = length(&text);
        let change = if self.dice.roll(4) == 0 {
            let letters: Vec<u16> = text.encode_utf16().collect();
            let plain = |unit: &&u16| **unit != u16::from(b'<') && **unit < 0xd800;
            let many = letters[at..]
                .iter()
                .take(1 + self.dice.roll(5))
                .take_while(plain)
                .count();
            Change::replace(whole, at, at + many, "")
        } else {
            let word = format!(
                "<{i}.{}{}>",
                self.words.len(),
                ["", "é", "👍", "\n"][self.dice.roll(4)]
            );
            self.words.push(word.clone());
            Change::replace(whole, at, at, &word)
        };
        if !change.is_nothing() {
            self.editors[i].mine.push(change);
        }
    }

    /// An AI reads the file, adds a word and saves it.
    fn rewrite(&mut self) {
        self.server.say(&json!({ "settle": "page" }));
        let text = self.wait_for("file")["text"].as_str().unwrap().to_owned();
        let word = format!("<ai.{}>", self.words.len());
        let text = match self.dice.roll(3) {
            0 => format!("{word}\r\n{text}"),
            1 => text.replacen("\r\n", &format!(" {word}\r\n"), 1),
            _ => text + &word,
        };
        self.server
            .say(&json!({ "write": "page", "text": text, "by": "claude" }));
        // It is refused if somebody typed in that moment, as for any program.
        if text_has(&text, &word) && self.wait_for("wrote")["revision"].is_i64() {
            self.words.push(word);
        }
    }

    fn die(&mut self) {
        let server = Server::start(&self.folder);
        std::mem::replace(&mut self.server, server).kill();
        for editor in &mut self.editors {
            editor.connection = None;
            editor.ready = false;
        }
    }

    /// Everybody comes back, everything arrives, and all is well.
    fn end(mut self) {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            for i in 0..self.editors.len() {
                if self.editors[i].connection.is_none() {
                    self.come(i);
                }
            }
            self.pass(Duration::from_millis(30));
            let version = self.editors[0].version;
            let done = |one: &Editor| one.ready && one.mine.is_empty() && one.version == version;
            if self.editors.iter().all(done) {
                break;
            }
            assert!(Instant::now() < end, "somebody still waits");
        }
        self.server.say(&json!({ "settle": "page" }));
        let file = self.wait_for("file")["text"]
            .as_str()
            .unwrap()
            .replace("\r\n", "\n");
        for editor in &self.editors {
            assert_eq!(editor.text(), file, "{} sees something else", editor.client);
        }
        let mut found: HashMap<&str, usize> = HashMap::new();
        for word in &self.words {
            *found.entry(word).or_default() += file.matches(word.as_str()).count();
        }
        let wrong: Vec<_> = found.iter().filter(|(_, many)| **many != 1).collect();
        assert!(wrong.is_empty(), "{wrong:?} in {file}");
        self.server.say(&json!({ "stop": true }));
        self.wait_for("stopped");
        let left = std::fs::read_dir(self.folder.join("live"))
            .unwrap()
            .flatten();
        let logs = left.filter(|entry| entry.path().extension().is_some_and(|end| end == "log"));
        assert_eq!(logs.count(), 0, "a journal is left");
        self.server.kill();
    }
}

fn text_has(text: &str, word: &str) -> bool {
    text.contains(word)
}

/// `ROUNDS=2000 SEED=9 cargo test -p nbk-live --test together` looks further.
fn from_env(name: &str, usual: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(usual)
}

fn live_through(part: u64, kills: bool) {
    let folder = tempfile::tempdir().unwrap();
    let mut world = World::new(folder.path(), from_env("SEED", 1) * 100 + part, 4);
    for _ in 0..from_env("ROUNDS", 150) {
        let i = world.dice.roll(world.editors.len());
        match world.dice.roll(20) {
            0..=10 => world.write(i),
            11 | 12 => world.go(i),
            13..=15 => {
                if world.editors[i].connection.is_none() {
                    world.come(i);
                }
            }
            16 => world.rewrite(),
            17 if kills => world.die(),
            _ => {
                let time = world.dice.roll(12);
                world.pass(Duration::from_millis(time as u64));
            }
        }
    }
    world.end();
}

#[test]
fn nothing_is_lost_when_people_come_and_go() {
    live_through(1, false);
}

#[test]
fn nothing_is_lost_when_the_server_dies() {
    live_through(2, true);
}

#[test]
fn nor_when_it_dies_at_other_moments() {
    live_through(3, true);
}
