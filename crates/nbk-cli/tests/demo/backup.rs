//! Backups of a busy organization. All of Tidewater is there, with every kind of
//! node, and people go on working while one backup after the other is made: they
//! write, upload, push, throw away, delete for good and take back. Then the server
//! is killed, and each state is restored onto an empty place and looked at from
//! end to end.
//!
//! What a server confirmed before a backup was asked for has to be in it. And
//! nothing in it may lead to something that is not.

use crate::git::Copy;
use crate::{Demo, whole};
use nbk_store::{Storage, Store};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// How many states are made while people work.
const STATES: usize = 4;

/// Something that was confirmed, and how to find it in a store.
#[derive(Clone, Debug)]
enum Sure {
    /// A file with this text.
    File(String, String),
    /// A record in a node, with this in one of its fields.
    Record(String, &'static str, String),
    /// A commit that a branch of a repository leads to.
    Commit(String),
    /// Something that was deleted for good. It must not come back.
    Gone(String),
}

impl Sure {
    fn commit(&self) -> Option<&str> {
        match self {
            Self::Commit(commit) => Some(commit),
            _ => None,
        }
    }
}

fn nbk(args: &[&str], paths: &[&Path], folder: &Path) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.args(args).args(paths).arg("--folder").arg(folder);
    command.env("NBK_ALLOW_ROOT", "1").stdin(Stdio::null());
    let out = command.output().expect("nbk starts");
    let said = [&out.stdout[..], &out.stderr].concat();
    let said = String::from_utf8_lossy(&said).into_owned();
    assert!(out.status.success(), "{args:?}: {said}");
    said
}

fn id(answer: &Value) -> String {
    let entry = answer.get("entry").unwrap_or(answer);
    let at = entry["ref"].as_str().expect("a ref");
    at.trim_start_matches("node:").to_owned()
}

/// Somebody who works until they are told to stop. `n` goes up each time.
struct Work<'a> {
    address: String,
    key: String,
    sure: &'a Mutex<Vec<Sure>>,
}

impl Work<'_> {
    fn ok(&self, op: &str, body: Value) -> Value {
        let config = ureq::Agent::config_builder().http_status_as_error(false);
        let config = config.timeout_global(Some(Duration::from_secs(120)));
        let ask = config.build().new_agent();
        // Not by the name `localhost`, which is tried with IPv6 first. Nobody listens
        // there, and once in thousands of times the system takes that very port for this
        // side. Then it talks to itself.
        let address = self.address.replace("localhost", "127.0.0.1");
        let ask = ask.post(format!("{address}/v1/{op}"));
        let ask = ask.header("authorization", format!("Bearer {}", self.key));
        let mut got = ask.send_json(&body).expect("an answer");
        let said: Value = got.body_mut().read_json().expect("JSON");
        assert_eq!(got.status().as_u16(), 200, "{op} {body}: {said}");
        said
    }

    fn is_sure(&self, sure: Sure) {
        self.sure.lock().unwrap().push(sure);
    }

    /// Files come, change, go to the trash and back, and go for good.
    fn files(&self, n: usize) {
        let text = |more: &str| format!("File {n}, {more}. ").repeat(n % 40 + 1);
        let new = json!({ "in": "/launch", "name": format!("busy {n}.md"), "text": text("new") });
        let file = id(&self.ok("create", new));
        let at = format!("node:{file}");
        self.ok("write", json!({ "ref": at, "text": text("changed") }));
        match n % 4 {
            0 => {
                self.ok("trash", json!({ "ref": at }));
                let last = self.ok("history", json!({ "ref": at, "limit": 1 }));
                let last = &last["items"][0]["change"];
                let undone = self.ok("undo", json!({ "changes": [last] }));
                assert_eq!(undone["skipped"], json!([]), "{undone}");
                self.is_sure(Sure::File(file, text("changed")));
            }
            1 => {
                self.ok("trash", json!({ "ref": at }));
                self.ok("delete", json!({ "ref": at }));
                self.is_sure(Sure::Gone(file));
            }
            _ => self.is_sure(Sure::File(file, text("changed"))),
        }
    }

    /// Messages, some with a file in them that is nowhere else.
    fn messages(&self, n: usize, talk: &str) {
        let text = format!("Message {n} of a busy day");
        let mut input = json!({ "text": text });
        if n.is_multiple_of(2) {
            let bytes = format!("What is in {n}. ").repeat(300);
            let address = self.address.replace("localhost", "127.0.0.1");
            let agent = ureq::post(format!("{address}/v1/upload"));
            let sent = agent.header("authorization", format!("Bearer {}", self.key));
            let mut got = sent.send(bytes.as_bytes()).expect("it is taken");
            let blob: Value = got.body_mut().read_json().expect("JSON");
            input["blobs"] = json!([blob["id"]]);
            input["attached"] = json!([{ "name": format!("{n}.txt") }]);
        }
        let call = json!({ "ref": format!("node:{talk}"), "action": "send", "input": input });
        self.ok("call", call);
        self.is_sure(Sure::Record(talk.to_owned(), "message", text));
    }

    /// Events and rows, each in a node with a file of its own.
    fn records(&self, n: usize) {
        let title = format!("Busy {n}");
        let event = json!({ "title": title, "start": "2027-06-01T09:00", "zone": "UTC" });
        let name = format!("dates {n}");
        let new = json!({ "in": "/launch", "name": name, "kind": "calendar" });
        let dates = id(&self.ok("create", new));
        let at = format!("node:{dates}");
        self.ok(
            "call",
            json!({ "ref": at, "action": "add", "input": event }),
        );
        self.is_sure(Sure::Record(dates, "event", title.clone()));
        let row = json!({ "ref": "/launch/tasks", "action": "add", "input": { "title": title } });
        self.ok("call", row);
    }

    /// Commits, each pushed right away.
    fn code(&self, n: usize, copy: &Copy, branch: &str) {
        let commit = copy.commit(&format!("{branch}/{n}.txt"), &format!("{n}\n"), "Busy");
        let to = format!("HEAD:refs/heads/{branch}-{}", n % 3);
        copy.ok(&["push", "--quiet", "--force", "origin", &to]);
        self.is_sure(Sure::Commit(commit));
    }
}

fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    let mut git = Command::new("git");
    git.args(["-c", "safe.directory=*"])
        .arg("--git-dir")
        .arg(folder);
    git.args(args).env("GIT_CONFIG_NOSYSTEM", "1");
    git.env("GIT_CONFIG_GLOBAL", "/dev/null")
        .stdin(Stdio::null());
    let out = git.output().expect("Git is installed");
    let said = [&out.stdout[..], &out.stderr].concat();
    let said = String::from_utf8_lossy(&said).into_owned();
    if out.status.success() {
        Ok(said)
    } else {
        Err(said)
    }
}

/// Which of these commits a repository has.
fn which_are_there(folder: &Path, commits: &[&str]) -> HashSet<String> {
    let mut git = Command::new("git");
    git.args(["-c", "safe.directory=*", "--git-dir"])
        .arg(folder);
    git.args(["cat-file", "--batch-check=%(objectname) %(objecttype)"]);
    git.env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    git.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = git.spawn().expect("Git is installed");
    let (mut asks, all) = (
        child.stdin.take().expect("piped"),
        commits.join("\n") + "\n",
    );
    let asking = std::thread::spawn(move || asks.write_all(all.as_bytes()));
    let out = child.wait_with_output().expect("it ends");
    asking.join().unwrap().expect("it listens");
    let said = String::from_utf8(out.stdout).expect("text");
    let there = said.lines().filter_map(|line| line.strip_suffix(" commit"));
    there.map(str::to_owned).collect()
}

/// Reads everything that a restored store has or mentions. Gives what is wrong.
fn look_at_all_of(folder: &Path, sure: &[Sure]) -> Vec<String> {
    let mut wrong = Vec::new();
    let store = Store::open(folder).expect("it opens");
    // Hears of every blob that is mentioned in any node, and refuses if a node has
    // a file that the tree does not know.
    if let Err(e) = store.clean_up() {
        wrong.push(format!("cleaning up: {e}"));
    }
    let moment = store.moment().unwrap();
    for database in moment.databases().unwrap() {
        let name = &database.name;
        if !database.there && database.expected {
            wrong.push(format!("{name} is missing"));
        } else if let Err(e) = moment.check_database(name) {
            wrong.push(format!("{name}: {e}"));
        }
    }
    let mentioned = moment.mentioned().unwrap();
    assert!(
        mentioned.len() > 100,
        "there is more in Tidewater than that"
    );
    for blob in mentioned {
        let read = moment.read_blob(blob).map_err(|e| e.to_string());
        let read = read.and_then(|mut from| {
            std::io::copy(&mut from.by_ref(), &mut std::io::sink()).map_err(|e| e.to_string())
        });
        if let Err(e) = read {
            wrong.push(format!("contents that something mentions: {e}"));
        }
    }
    let mut repositories = Vec::new();
    for (node, folder) in moment.folders() {
        let kind = store.entry(&node).unwrap().kind;
        if kind == "repository" {
            repositories.push(folder);
        }
    }
    drop(moment);
    assert!(!repositories.is_empty(), "there is code in Tidewater");
    for folder in &repositories {
        // Every branch, tag and object, and whatever those need.
        if let Err(said) = git(folder, &["fsck", "--full", "--no-dangling"]) {
            wrong.push(format!("{}: {said}", folder.display()));
        }
    }
    // Each node is read once, and every repository is asked once.
    let mut said: HashMap<(&str, &str), HashSet<String>> = HashMap::new();
    let commits: Vec<&str> = sure.iter().filter_map(Sure::commit).collect();
    let mut missing: HashSet<&str> = commits.iter().copied().collect();
    for folder in &repositories {
        let there = which_are_there(folder, &commits);
        missing.retain(|commit| !there.contains(*commit));
    }
    wrong.extend(
        missing
            .iter()
            .map(|commit| format!("commit {commit} is not there")),
    );
    for one in sure {
        match one {
            Sure::File(node, text) => {
                let blob = store.contents(node).map(|seen| seen.it);
                let mut now = String::new();
                let read = match &blob {
                    Ok(Some(blob)) => store.read_blob(&blob.id),
                    other => {
                        wrong.push(format!("{one:?}: {other:?}"));
                        continue;
                    }
                };
                let read = read.map(|mut from| from.read_to_string(&mut now));
                if !matches!(read, Ok(Ok(_))) || now != *text {
                    wrong.push(format!("{one:?} has {now:?}"));
                }
                if store.entry(node).unwrap().trashed.is_some() {
                    wrong.push(format!("{one:?} is in the trash"));
                }
            }
            Sure::Record(node, kind, text) => {
                let all = said.entry((node, kind)).or_insert_with(|| {
                    let all = store.records(node, &nbk_driver::Query::of(kind, 99_999));
                    let all = all.map(|seen| seen.it).unwrap_or_default().into_iter();
                    let fields = all.flat_map(|record| record.fields.into_iter());
                    fields
                        .filter_map(|(_, value)| Some(value.as_str()?.to_owned()))
                        .collect()
                });
                if !all.contains(text) {
                    wrong.push(format!("{one:?} is not there"));
                }
            }
            Sure::Commit(_) => {} // Above, all at once.
            Sure::Gone(node) => {
                if store.entry(node).is_ok() {
                    wrong.push(format!("{one:?} is back"));
                }
            }
        }
    }
    wrong
}

#[test]
fn every_backup_of_a_busy_organization_is_whole() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("demo");
    let demo = Demo::of(whole(&folder, &[]));
    let [sam, mika, dana] = ["sam", "mika", "dana"].map(|name| demo.sign_in(name));
    let place = home.path().join("copies");
    let talk = json!({ "in": "/launch", "name": "busy talk", "kind": "channel" });
    let talk = id(&demo.ok("/v1/create", &sam, talk));
    let host = demo.address.strip_prefix("http://").unwrap().to_owned();
    let copies = [("sam", &sam), ("mika", &mika)].map(|(who, key)| {
        let from = format!("http://{who}:{key}@{host}/git/booking/boathouse.git");
        Copy::clone(&from, &home.path().join(who), who).expect("they clone it")
    });

    let (sure, stop) = (Mutex::new(Vec::new()), AtomicBool::new(false));
    // How much may happen until the next state is asked for. On a computer that has a lot
    // to do, a backup would otherwise never come to an end of what is new.
    let enough = AtomicUsize::new(0);
    let work = |key: &String| Work {
        address: demo.address.clone(),
        key: key.clone(),
        sure: &sure,
    };
    let mut states: Vec<(String, Vec<Sure>)> = Vec::new();
    std::thread::scope(|scope| {
        let until = |each: Box<dyn Fn(usize) + Send>| {
            let (stop, sure, enough) = (&stop, &sure, &enough);
            scope.spawn(move || {
                // Whoever fails must not leave the others at it for good.
                let ends = Stops(stop);
                let more = |_: &usize| {
                    while !stop.load(Ordering::SeqCst) {
                        if sure.lock().unwrap().len() < enough.load(Ordering::SeqCst) {
                            return true;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    false
                };
                (0..).take_while(more).for_each(each);
                drop(ends);
            });
        };
        let _ends = Stops(&stop);
        let (files, messages, records) = (work(&dana), work(&sam), work(&mika));
        until(Box::new(move |n| files.files(n)));
        let to = talk.clone();
        until(Box::new(move |n| messages.messages(n, &to)));
        until(Box::new(move |n| records.records(n)));
        for (copy, (key, who)) in copies.iter().zip([(&sam, "sam"), (&mika, "mika")]) {
            let work = work(key);
            until(Box::new(move |n| work.code(n, copy, who)));
        }
        for n in 0..STATES {
            // Something of everything happened since the last one.
            let before = sure.lock().unwrap().len();
            enough.store(before + 3000, Ordering::SeqCst);
            while sure.lock().unwrap().len() < before + 12 {
                assert!(!stop.load(Ordering::SeqCst), "somebody could not go on");
                std::thread::sleep(Duration::from_millis(20));
            }
            let known = sure.lock().unwrap().clone();
            let mut said = match n {
                0 => nbk(&["backup", "add"], &[&place], &folder),
                _ => nbk(&["backup", "now"], &[], &folder),
            };
            // A busy computer takes longer than anybody is kept waiting.
            while said.contains("goes on") {
                said = nbk(&["backup", "now"], &[], &folder);
            }
            assert!(said.contains("done,"), "{said}");
            assert!(!said.contains("Something is wrong"), "{said}");
            let mut all: Vec<_> = std::fs::read_dir(place.join("states"))
                .unwrap()
                .map(|one| one.unwrap().file_name().into_string().unwrap())
                .collect();
            all.sort();
            states.push((all.pop().expect("a state"), known));
        }
    });
    // Killed in the middle of whatever it does.
    drop(demo);
    let key = folder.join("key");
    std::thread::scope(|scope| {
        for (n, (state, known)) in states.iter().enumerate() {
            let (into, place, key) = (home.path().join(format!("{n}")), &place, &key);
            scope.spawn(move || {
                let key = key.to_str().unwrap();
                let args = ["restore", "--state", state, "--key-file", key];
                let said = nbk(&args, &[place], &into);
                assert!(!said.contains("Except"), "{state}: {said}");
                assert!(!said.contains("Lost"), "{state}: {said}");
                let wrong = look_at_all_of(&into, known);
                assert_eq!(wrong, [""; 0], "{state}, {} things", known.len());
            });
        }
    });
    let said = nbk(&["backup", "check", "--all"], &[], &folder);
    assert!(said.contains("states are whole"), "{said}");
}

/// Tells everybody to stop, also when something went wrong.
struct Stops<'a>(&'a AtomicBool);

impl Drop for Stops<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
