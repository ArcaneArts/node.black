//! The real `nbk serve`, used by the real Git and by a calendar app, each with
//! a name and a key.

mod caldav;
mod git;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Server {
    child: Child,
    address: String,
    /// Everything on disk: the organization, and what the tests make.
    folder: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Somebody who is signed in, or an app of theirs.
#[derive(Clone)]
struct Person {
    address: String,
    /// The name of their folder.
    handle: String,
    id: String,
    key: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent()
}

impl Person {
    /// Does an operation the way every app does.
    #[track_caller]
    fn ok(&self, op: &str, input: Value) -> Value {
        let ask = agent().post(format!("{}/v1/{op}", self.address));
        let ask = ask.header("authorization", format!("Bearer {}", self.key));
        let mut got = ask.send_json(&input).expect("an answer");
        let status = got.status();
        let said: Value = got.body_mut().read_json().expect("JSON");
        assert_eq!(status, 200, "{op} {input}: {said}");
        said
    }

    /// Makes something, and gives its ref.
    #[track_caller]
    fn make(&self, folder: &str, name: &str, kind: &str) -> String {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = self.ok("create", new);
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    /// Makes a key for one app, as people do on the page of their account.
    #[track_caller]
    fn app(&self, name: &str, level: &str) -> Self {
        self.connect(json!({ "name": name, "kind": "key", "level": level }))
    }

    #[track_caller]
    fn connect(&self, new: Value) -> Self {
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
    command.args(["--person", "Sam Reed", "--folder"]);
    command.arg(folder.path().join("organization"));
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
    let sam = accept(&address, &code);
    let server = Server {
        child,
        address,
        folder,
    };
    (server, sam)
}

fn accept(address: &str, code: &str) -> Person {
    let accept = json!({ "code": code, "password": "a long sentence", "app": "A test" });
    let sent = agent().post(format!("{address}/auth/accept"));
    let mut got = sent.send_json(&accept).expect("an answer");
    let got: Value = got.body_mut().read_json().expect("JSON");
    let text = |value: &Value| value.as_str().unwrap_or_else(|| panic!("{got}")).to_owned();
    Person {
        address: address.to_owned(),
        handle: text(&got["user"]["handle"]),
        id: text(&got["user"]["id"]),
        key: text(&got["key"]),
    }
}

/// Invites somebody, who comes at once.
fn person(sam: &Person, name: &str) -> Person {
    let made = sam.ok("add_user", json!({ "name": name }));
    let code = sam.ok("invite", json!({ "user": made["id"] }))["code"].clone();
    accept(&sam.address, code.as_str().unwrap())
}
