//! Mail from one end to the other: the real program, a real mail server on this
//! computer, and the program killed at the worst moments.

use nbk_mail_testserver::{Abilities, Faults, Server as MailServer};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SAM: &str = "sam@tidewater.example";
const DANA: &str = "dana@tidewater.example";
const PASSWORD: &str = "one two buckle";

/// A running program.
struct Nbk {
    child: Child,
    address: String,
    code: Option<String>,
}

impl Nbk {
    fn start(folder: &Path) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
        command.args(["--person", "Sam Reed", "--folder"]);
        command.arg(folder).stdin(Stdio::null());
        let mut log = std::fs::OpenOptions::new();
        let log = log.create(true).append(true).open(folder.join("log"));
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(log.unwrap())
            .spawn()
            .expect("nbk starts");
        let out = BufReader::new(child.stdout.take().expect("piped"));
        let (to, said) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let mut it = Self {
            child,
            address: String::new(),
            code: None,
        };
        let wait = Duration::from_secs(60);
        let first = said.recv_timeout(wait).expect("it says where it is");
        it.address = first["node.black is at ".len()..].to_owned();
        while let Ok(line) = said.recv_timeout(Duration::from_millis(500)) {
            if let Some((_, code)) = line.split_once("/invite/") {
                it.code = Some(code.to_owned());
            }
        }
        it
    }

    /// Without a moment to clean up.
    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Nbk {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Sam, whoever answers right now.
struct Sam {
    nbk: Option<Nbk>,
    key: String,
}

impl Sam {
    fn post(&self, path: &str, body: &Value) -> Result<Value, Value> {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .new_agent();
        let address = &self.nbk.as_ref().unwrap().address;
        let mut ask = agent.post(format!("{address}{path}"));
        if !self.key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {}", self.key));
        }
        let mut got = ask.send_json(body).expect("an answer");
        let status = got.status().as_u16();
        let body = got.body_mut().read_json().expect("JSON");
        if status == 200 { Ok(body) } else { Err(body) }
    }

    #[track_caller]
    fn ok(&self, op: &str, body: Value) -> Value {
        let got = self.post(&format!("/v1/{op}"), &body);
        got.unwrap_or_else(|e| panic!("{op} {body}: {e}"))
    }

    #[track_caller]
    fn call(&self, action: &str, on: Option<&str>, input: Value) -> Value {
        let ask = json!({ "ref": "/mail", "action": action, "on": on, "input": input });
        self.ok("call", ask)
    }

    fn records(&self, kind: &str) -> Vec<Value> {
        let query = json!({ "ref": "/mail", "query": { "kind": kind, "limit": 100 } });
        let found = self.ok("query", query);
        found["items"].as_array().unwrap().clone()
    }

    fn subjects(&self, folder: &str) -> Vec<String> {
        let within = |m: &Value| m["fields"]["folders"] == json!([folder]);
        let all = self.records("message").into_iter().filter(within);
        let subject = |m: Value| m["fields"]["subject"].as_str().unwrap().to_owned();
        let mut all: Vec<_> = all.map(subject).collect();
        all.sort();
        all
    }

    /// Kills the program, does something meanwhile, and starts it again.
    fn killed(&mut self, folder: &Path, meanwhile: impl FnOnce()) {
        self.nbk.take().unwrap().kill();
        meanwhile();
        self.nbk = Some(Nbk::start(folder));
    }
}

#[track_caller]
fn until(what: &str, seconds: u64, mut is: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is() {
        let time = start.elapsed();
        assert!(
            time < Duration::from_secs(seconds),
            "{what}: not in {time:?}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    since.as_millis() as i64
}

fn letter(n: u32, subject: &str) -> Vec<u8> {
    let text = format!(
        "From: Dana <{DANA}>\r\nTo: Sam <{SAM}>\r\nSubject: {subject}\r\n\
         Message-ID: <{n}@tidewater.example>\r\nDate: Thu, 24 Dec 2026 10:00:0{n} +0000\r\n\r\n\
         Text number {n}.\r\n"
    );
    text.into_bytes()
}

#[test]
fn mail_works_from_one_end_to_the_other() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (folder, post) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let open = |imap, smtp| {
        let name = "mail.tidewater.example";
        let server = MailServer::open(post.path(), name, Abilities::default(), imap, smtp);
        runtime.block_on(server).unwrap()
    };
    let mut server = open(0, 0);
    let (imap, smtp) = (server.imap, server.smtp);
    server.add(SAM, PASSWORD);
    server.add(DANA, "two");
    let put = |server: &MailServer, n: u32, subject: &str| {
        server.put(SAM, "INBOX", now() / 1000, &[], letter(n, subject));
    };
    put(&server, 1, "The roof");
    put(&server, 2, "The crane");

    let mut nbk = Nbk::start(folder.path());
    let code = nbk.code.take().expect("a code");
    let mut sam = Sam {
        nbk: Some(nbk),
        key: String::new(),
    };
    let accept = json!({ "code": code, "password": "a long sentence", "app": "A test" });
    let accepted = sam.post("/auth/accept", &accept).unwrap();
    sam.key = accepted["key"].as_str().unwrap().to_owned();
    sam.ok(
        "create",
        json!({ "in": "/", "name": "mail", "kind": "inbox" }),
    );
    let connect = |password: &str| {
        json!({ "ref": "/mail", "action": "connect", "input": {
            "address": SAM, "password": password, "name": "Sam Reed",
            "imap_host": "127.0.0.1", "imap_port": imap, "imap_tls": "never",
            "smtp_host": "127.0.0.1", "smtp_port": smtp, "smtp_tls": "never",
        } })
    };

    // A server at home has to be allowed first.
    let no = sam.post("/v1/call", &connect(PASSWORD)).unwrap_err();
    assert_eq!(no["field"], "imap_host", "{no}");
    assert!(
        no["why"].as_str().unwrap().contains("private network"),
        "{no}"
    );
    let servers = json!([format!("127.0.0.1:{imap}"), format!("127.0.0.1:{smtp}")]);
    sam.ok("allow_servers", json!({ "servers": servers }));
    let no = sam.post("/v1/call", &connect("wrong horse")).unwrap_err();
    assert_eq!(no["field"], "password", "{no}");
    assert!(!no.to_string().contains("wrong horse"), "{no}");
    sam.ok("call", connect(PASSWORD));

    // Receiving: what was there, what comes, and what came while it was off.
    until("the first mail", 40, || {
        sam.subjects("inbox") == ["The crane", "The roof"]
    });
    put(&server, 3, "The jetty");
    until("new mail", 40, || sam.subjects("inbox").len() == 3);
    sam.killed(folder.path(), || put(&server, 4, "While you were out"));
    until("mail from in between", 40, || {
        sam.subjects("inbox").len() == 4
    });
    // Every text is here too, and not only the headers.
    until("the texts", 40, || {
        let all = sam.records("message");
        all.iter().all(|m| m["fields"]["raw"].is_string())
    });

    // Answering, with a change of mind.
    let mut roof = sam.records("message").into_iter();
    let roof = roof.find(|m| m["fields"]["subject"] == "The roof");
    let roof = roof.unwrap()["id"].as_str().unwrap().to_owned();
    sam.call("choose", None, json!({ "undo": 3 }));
    let input = json!({ "how": "reply", "text": "Tomorrow at ten." });
    let draft = sam.call("answer", Some(&roof), input)["reply"]["id"].clone();
    let draft = draft.as_str().unwrap().to_owned();
    let sent = sam.call("send_draft", Some(&draft), json!({}));
    assert_eq!(sam.records("outgoing").len(), 1);
    sam.ok("undo", json!({ "changes": [sent["change"]] }));
    assert_eq!(sam.records("outgoing").len(), 0);
    assert_eq!(sam.records("draft").len(), 1, "the draft is back");
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(server.received().len(), 0, "it was taken back");
    sam.call("send_draft", Some(&draft), json!({}));
    until("the answer", 30, || server.received().len() == 1);
    let got = server.received()[0].clone();
    assert_eq!(got.to, [DANA]);
    assert!(
        got.text.contains("In-Reply-To: <1@tidewater.example>"),
        "{}",
        got.text
    );
    assert!(got.text.contains("Tomorrow at ten.") && got.text.contains("> Text number 1."));
    until("the copy", 30, || sam.subjects("sent") == ["Re: The roof"]);

    // Later, over a restart.
    let send = |subject: &str, at: Option<i64>| {
        let mut input = json!({ "to": [DANA], "subject": subject, "text": "Hello" });
        if let Some(at) = at {
            input["at"] = at.into();
        }
        input
    };
    let at = now() + 8000;
    sam.call("send", None, send("Later", Some(at)));
    sam.killed(folder.path(), || {});
    until("the later one", 40, || server.received().len() == 2);
    assert!(now() >= at, "it went out too early");

    // Killed after the server took it, and before it could say so. Whether it
    // arrived cannot be known here, so nothing is sent again by itself.
    server.fault(|f| f.slow_to_say_taken = Duration::from_secs(600));
    sam.call("send", None, send("Halfway", None));
    until("half a sending", 90, || server.received().len() == 3);
    sam.killed(folder.path(), || server.fault(|f| *f = Faults::default()));
    let state = |sam: &Sam| {
        let all = sam.records("outgoing").into_iter();
        let mut all = all.filter(|o| o["fields"]["subject"] == "Halfway");
        all.next().map(|o| o["fields"]["state"].clone())
    };
    until("saying that it is not known", 60, || {
        state(&sam) == Some(json!("unknown"))
    });

    // The mail server is gone. Everything else goes on, and mail says why.
    drop(server);
    until("saying what is wrong", 90, || {
        let status = sam.ok("get_status", json!({ "ref": "/mail" }));
        status["health"]
            .to_string()
            .contains("127.0.0.1 is not answering")
    });
    sam.ok(
        "create",
        json!({ "in": "/", "name": "plan.md", "text": "# Plan" }),
    );
    sam.call("send", None, send("Patient", None));
    std::thread::sleep(Duration::from_secs(6));
    server = open(imap, smtp);
    let waiting = |sam: &Sam| {
        let all = sam.records("outgoing").into_iter();
        let mut all = all.filter(|o| o["fields"]["subject"] == "Patient");
        all.next()
    };
    let one = waiting(&sam).expect("it waits");
    assert_eq!(one["fields"]["state"], "waiting", "{one}");
    // Somebody who cannot wait for the next try.
    sam.call("retry", one["id"].as_str(), json!({}));
    let patient = |server: &MailServer| {
        let all = server.received().into_iter();
        all.filter(|m| m.text.contains("Subject: Patient")).count()
    };
    until("the patient one", 40, || patient(&server) == 1);
    put(&server, 5, "Back again");
    until("mail after it came back", 60, || {
        sam.subjects("inbox").contains(&"Back again".to_owned())
    });
    until("that all is well", 30, || {
        let status = sam.ok("get_status", json!({ "ref": "/mail" }));
        status["health"] == "fine"
    });

    // Each one once, whatever happened.
    std::thread::sleep(Duration::from_secs(3));
    let inbox = server.folder(DANA, "INBOX");
    for subject in ["Re: The roof", "Later", "Halfway", "Patient"] {
        let line = format!("Subject: {subject}\r\n");
        let count = inbox.iter().filter(|m| m.text.contains(&line)).count();
        assert_eq!(count, 1, "{subject}");
    }
    // Not a word of the password on disk or in what it said.
    drop(sam);
    assert_nowhere(folder.path(), PASSWORD);
}

#[track_caller]
fn assert_nowhere(folder: &Path, what: &str) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_nowhere(&path, what);
            continue;
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        let found = bytes.windows(what.len()).any(|w| w == what.as_bytes());
        assert!(!found, "it is in {}", path.display());
    }
}
