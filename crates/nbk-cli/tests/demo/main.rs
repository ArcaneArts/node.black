//! Starts `nbk demo` like somebody who wants to try it, and signs in with what
//! it prints.

mod automations;
mod backup;
mod day;
mod git;
mod import;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

fn command(folder: &Path, more: &[&str]) -> Command {
    let mut command = whole(folder, more);
    command.arg("--tiny");
    command
}

/// All of Tidewater. Only this one has mail.
fn whole(folder: &Path, more: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.args(["demo", "--listen", "127.0.0.1:0", "--folder"]);
    command.arg(folder).args(more).stdin(Stdio::null());
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // A test is a place where running as root is nobody's mistake.
    command.env("NBK_ALLOW_ROOT", "1");
    command
}

struct Demo {
    child: Child,
    said: Receiver<String>,
    address: String,
    codes: BTreeMap<String, String>,
    key: String,
}

impl Demo {
    fn start(folder: &Path, more: &[&str]) -> Self {
        Self::of(command(folder, more))
    }

    fn of(mut command: Command) -> Self {
        let mut child = command.spawn().expect("nbk starts");
        let out = BufReader::new(child.stdout.take().expect("piped"));
        let (to, said) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let mut demo = Self {
            child,
            said,
            address: String::new(),
            codes: BTreeMap::new(),
            key: String::new(),
        };
        demo.address = demo.hear("Tidewater is at ");
        for person in nbk_demo::PEOPLE {
            let start = format!("  {}/in/", demo.address);
            let line = demo.hear(&start);
            let code = line.split(' ').next().expect("a code").to_owned();
            assert!(code.starts_with(person.handle), "{line}");
            demo.codes.insert(person.handle.into(), code);
        }
        demo.hear("Claude is an avatar");
        demo.key = demo.hear("  ");
        demo
    }

    /// The rest of the next line that starts like this.
    fn hear(&mut self, start: &str) -> String {
        loop {
            // It is filled first, and this computer may be busy.
            match self.said.recv_timeout(Duration::from_secs(300)) {
                Ok(line) if line.starts_with(start) => return line[start.len()..].to_owned(),
                Ok(_) => {}
                Err(_) => {
                    let _ = self.child.kill();
                    let mut why = String::new();
                    let err = self.child.stderr.take();
                    err.map(|mut err| err.read_to_string(&mut why));
                    panic!("it never said {start:?}. It said: {why}");
                }
            }
        }
    }

    fn post(&self, path: &str, key: &str, body: &Value) -> (u16, Value) {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent();
        let mut ask = agent.post(format!("{}{path}", self.address));
        if !key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {key}"));
        }
        let mut got = ask.send_json(body).expect("an answer");
        let status = got.status().as_u16();
        (status, got.body_mut().read_json().expect("JSON"))
    }

    #[track_caller]
    fn ok(&self, path: &str, key: &str, body: Value) -> Value {
        let (status, got) = self.post(path, key, &body);
        assert_eq!(status, 200, "{path} {body}: {got}");
        got
    }

    /// What is in a file, which is sent as it is, or the status.
    fn read(&self, key: &str, at: &str) -> Result<Vec<u8>, u16> {
        let ask = ureq::get(format!("{}/v1/read", self.address)).query("ref", at);
        let ask = ask.header("authorization", format!("Bearer {key}"));
        match ask.call() {
            Ok(mut got) => Ok(got.body_mut().read_to_vec().expect("all of it")),
            Err(ureq::Error::StatusCode(status)) => Err(status),
            Err(e) => panic!("{at}: {e}"),
        }
    }

    fn sign_in(&self, name: &str) -> String {
        let with = json!({ "code": self.codes[name], "app": "A test" });
        let got = self.ok("/auth/code", "", with);
        got["key"].as_str().expect("a key").to_owned()
    }
}

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn said(out: Output) -> String {
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn somebody_signs_in_and_what_they_do_is_kept_until_they_start_over() {
    let above = tempfile::tempdir().unwrap();
    let folder = above.path().join("demo");
    let demo = Demo::start(&folder, &[]);
    let mika = demo.sign_in("mika");
    let me = demo.ok("/v1/me", &mika, json!({}));
    assert_eq!(me["user"]["name"], "Mika");
    let note = json!({ "in": "/launch", "name": "mine.md", "text": "Hello" });
    demo.ok("/v1/create", &mika, note);
    // The avatar is somebody else, with a folder that others cannot open.
    let claude = demo.ok("/v1/me", &demo.key, json!({}));
    let ways = [&claude["user"]["person"], &claude["user"]["mcp"]];
    assert_eq!(ways, [&json!(false), &json!(true)]);
    let legal = json!({ "ref": "/legal" });
    assert_eq!(demo.post("/v1/list", &demo.key, &legal).0, 403);

    // Everything can be found from the first moment.
    let found = demo.ok("/v1/search", &mika, json!({ "text": "Plover" }));
    assert!(!found["items"].as_array().unwrap().is_empty(), "{found}");

    // It cannot be cleared while it runs.
    let refused = said(command(&folder, &["--reset"]).output().unwrap());
    assert!(refused.contains("is running"), "{refused}");
    let key = demo.key.clone();
    drop(demo);

    let demo = Demo::start(&folder, &[]);
    assert_eq!(demo.key, key, "it was made again");
    let mine = "/launch/mine.md";
    let kept = demo.read(&demo.sign_in("dana"), mine);
    assert_eq!(kept.as_deref(), Ok(&b"Hello"[..]));
    drop(demo);

    let demo = Demo::start(&folder, &["--reset"]);
    assert_ne!(demo.key, key, "it was not made again");
    assert_eq!(demo.read(&demo.sign_in("dana"), mine), Err(404));
}

/// They came in with a code of the demo, and not with a passkey. Whatever a passkey
/// needs from that has to be there all the same.
#[test]
fn somebody_of_the_demo_can_add_a_passkey() {
    let above = tempfile::tempdir().unwrap();
    let demo = Demo::start(&above.path().join("demo"), &[]);
    for name in ["dana", "mika", "noor"] {
        let key = demo.sign_in(name);
        let ask = ureq::post(format!("{}/auth/new_passkey", demo.address));
        let ask = ask.header("authorization", format!("Bearer {key}"));
        // Only a page can ask for one.
        let mut got = ask.header("origin", &demo.address).send_json(json!({}));
        let asked: Value = got
            .as_mut()
            .expect("a question")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(asked["ask"]["publicKey"]["user"]["name"], name, "{asked}");
    }
}

#[test]
fn a_folder_with_something_else_in_it_is_not_touched() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("letter.txt"), "mine").unwrap();
    for more in [&[][..], &["--reset"]] {
        let refused = said(command(folder.path(), more).output().unwrap());
        assert!(refused.contains("did not make"), "{refused}");
        let inside = std::fs::read_dir(folder.path()).unwrap();
        assert_eq!(inside.count(), 1);
    }
}
