//! A server and computers for it, each a program of its own.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const NBK: &str = env!("CARGO_BIN_EXE_nbk");
/// How long anything may take here. The machine that runs this is busy.
const PATIENCE: Duration = Duration::from_secs(60);

/// Waits until something is so.
#[track_caller]
pub fn soon(fine: impl Fn() -> bool) {
    let since = Instant::now();
    while !fine() {
        assert!(since.elapsed() < PATIENCE, "it never happened");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A program, and every line it says.
struct Running {
    child: Child,
    said: Mutex<Receiver<String>>,
}

impl Running {
    fn new(command: &mut Command) -> Self {
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().expect("nbk starts");
        let (to, said) = channel();
        let out = child.stdout.take().expect("piped");
        let err = child.stderr.take().expect("piped");
        let hear = |from: Box<dyn std::io::Read + Send>| {
            let to = to.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(from).lines().map_while(Result::ok) {
                    let _ = to.send(line);
                }
            });
        };
        hear(Box::new(out));
        hear(Box::new(err));
        Self {
            child,
            said: Mutex::new(said),
        }
    }

    /// The next line with this in it.
    #[track_caller]
    fn hear(&self, what: &str) -> String {
        let said = self.said.lock().unwrap();
        let mut all = Vec::new();
        loop {
            match said.recv_timeout(PATIENCE) {
                Ok(line) if line.contains(what) => return line,
                Ok(line) => all.push(line),
                Err(_) => panic!("it never said {what:?}. It said: {all:#?}"),
            }
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // The hard way, as when somebody pulls the plug.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A server with one person, Sam, who runs it.
pub struct House {
    _server: Running,
    pub address: String,
    pub key: String,
    _folder: tempfile::TempDir,
}

impl House {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut command = Command::new(NBK);
        command
            .args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"])
            .args(["--person", "Sam Reed", "--folder"])
            .arg(folder.path())
            .env("NBK_ALLOW_ROOT", "1");
        let server = Running::new(&mut command);
        let start = "node.black is at ";
        let address = server.hear(start)[start.len()..].to_owned();
        let code = server.hear("/invite/");
        let code = code.rsplit('/').next().unwrap();
        let mut house = Self {
            _server: server,
            address,
            key: String::new(),
            _folder: folder,
        };
        let accept = json!({ "code": code, "password": "a long sentence", "app": "A test" });
        let let_in = house.post("/auth/accept", &accept);
        house.key = let_in["key"].as_str().expect("a key").to_owned();
        house
    }

    #[track_caller]
    fn post(&self, path: &str, body: &Value) -> Value {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(PATIENCE))
            .build()
            .new_agent();
        let mut ask = agent.post(format!("{}{path}", self.address));
        if !self.key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {}", self.key));
        }
        let mut got = ask.send_json(body).expect("an answer");
        let status = got.status().as_u16();
        let answer: Value = got.body_mut().read_json().expect("JSON");
        assert_eq!(status, 200, "{path} {body}: {answer}");
        answer
    }

    /// Does an operation that has to work.
    #[track_caller]
    pub fn ok(&self, op: &str, input: &Value) -> Value {
        self.post(&format!("/v1/{op}"), input)
    }

    /// Makes a computer. Gives its ref, and a code for it.
    pub fn computer(&self, name: &str) -> (String, String) {
        let new = json!({ "in": "/", "name": name, "kind": "computer" });
        let at = self.ok("create", &new)["entry"]["ref"].clone();
        let code = self.ok("join_code", &json!({ "ref": at }))["code"].clone();
        let text = |it: Value| it.as_str().unwrap().to_owned();
        (text(at), text(code))
    }

    /// Waits until the program of a computer is as it should be.
    #[track_caller]
    pub fn soon(&self, at: &str, fine: impl Fn(&Value) -> bool) {
        let since = Instant::now();
        loop {
            let now = self.ok("programs", &json!({ "ref": at }))[0].clone();
            if fine(&now) {
                return;
            }
            assert!(since.elapsed() < PATIENCE, "it stays like this: {now}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// `nbk worker`, in a folder of its own.
pub struct Computer(Running);

fn worker(folder: &Path) -> Command {
    let mut command = Command::new(NBK);
    command.arg("worker").arg("--folder").arg(folder);
    command
}

impl Computer {
    pub fn join(house: &House, folder: &Path, code: &str) -> Self {
        let mut command = worker(folder);
        let it = Self(Running::new(command.args(["join", &house.address, code])));
        it.hear("Connected to Tidewater");
        it
    }

    /// The same for one that does not get in. Gives what it says.
    pub fn try_join(house: &House, folder: &Path, code: &str) -> String {
        let mut command = worker(folder);
        let done = command.args(["join", &house.address, code]).output();
        let done = done.unwrap();
        assert!(!done.status.success());
        String::from_utf8(done.stderr).unwrap()
    }

    pub fn run(folder: &Path) -> Self {
        let it = Self(Running::new(worker(folder).arg("run")));
        it.hear("Connected to Tidewater");
        it
    }

    #[track_caller]
    pub fn hear(&self, what: &str) -> String {
        self.0.hear(what)
    }
}
