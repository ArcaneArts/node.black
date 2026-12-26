//! A server and computers for it, each a program of its own.

#[path = "../common/mod.rs"]
mod common;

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
    server: Running,
    pub address: String,
    pub key: String,
    folder: tempfile::TempDir,
}

fn serve(folder: &Path, listen: &str) -> Running {
    let mut command = Command::new(NBK);
    command
        .args(["serve", "--listen", listen, "--name", "Tidewater"])
        .args(["--person", "Sam Reed", "--folder"])
        .arg(folder)
        .env("NBK_ALLOW_ROOT", "1");
    Running::new(&mut command)
}

impl House {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let server = serve(folder.path(), "127.0.0.1:0");
        let start = "node.black is at ";
        let address = server.hear(start)[start.len()..].to_owned();
        let code = server.hear("/invite/");
        let code = code.rsplit('/').next().unwrap();
        let mut house = Self {
            server,
            address,
            key: String::new(),
            folder,
        };
        let came = common::let_in(&house.address, code);
        house.key = came["key"].as_str().expect("a key").to_owned();
        house
    }

    #[track_caller]
    fn post(&self, path: &str, body: &Value) -> Value {
        let (status, answer) = self.ask(path, body);
        assert_eq!(status, 200, "{path} {body}: {answer}");
        answer
    }

    fn ask(&self, path: &str, body: &Value) -> (u16, Value) {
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
        (status, got.body_mut().read_json().expect("JSON"))
    }

    /// Does an operation that need not work. Gives what is said about it if not.
    pub fn try_to(&self, op: &str, input: &Value) -> Result<Value, String> {
        match self.ask(&format!("/v1/{op}"), input) {
            (200, answer) => Ok(answer),
            (_, no) => Err(no.to_string()),
        }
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

    /// Ends the server the way somebody would, and starts it again.
    pub fn restart(&mut self) {
        let pid = self.server.child.id().to_string();
        assert!(Command::new("kill").arg(&pid).status().unwrap().success());
        let _ = self.server.child.wait();
        let listen = self.address.rsplit(':').next().unwrap();
        self.server = serve(self.folder.path(), &format!("127.0.0.1:{listen}"));
        self.server.hear("node.black is at ");
    }

    /// Holds the server still, or lets it go on. It does not hang up.
    pub fn freeze(&self, on: bool) {
        let signal = if on { "-STOP" } else { "-CONT" };
        let pid = self.server.child.id().to_string();
        let done = Command::new("kill").args([signal, &pid]).status();
        assert!(done.unwrap().success());
    }

    /// Runs `nbk` as Sam, and gives everything it printed and how it ended.
    pub fn nbk(&self, args: &[&str], env: &[(&str, &str)]) -> (String, i32) {
        let mut command = Command::new(NBK);
        command.args(args).envs(env.iter().copied());
        command
            .env("NBK_SERVER", &self.address)
            .env("NBK_KEY", &self.key);
        let done = command.stdin(Stdio::null()).output().unwrap();
        let said = [done.stdout, done.stderr].concat();
        let said = String::from_utf8_lossy(&said).into_owned();
        (said, done.status.code().unwrap_or(-1))
    }

    /// `nbk` as Sam, for a test that wants more of it than what it prints.
    pub fn command(&self) -> Command {
        let mut command = Command::new(NBK);
        command
            .env("NBK_SERVER", &self.address)
            .env("NBK_KEY", &self.key);
        command
    }

    /// Starts a job, and gives its ID.
    pub fn start(&self, job: Value) -> String {
        self.ok("start_job", &job)["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// Waits until a job is as it should be.
    #[track_caller]
    pub fn job(&self, id: &str, fine: impl Fn(&Value) -> bool) -> Value {
        let since = Instant::now();
        loop {
            let job = self.ok("get_job", &json!({ "id": id }));
            if fine(&job) {
                return job;
            }
            assert!(since.elapsed() < PATIENCE, "it stays like this: {job:#}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// What a job printed.
    pub fn printed(&self, id: &str) -> String {
        let printed = self.ok("job_output", &json!({ "id": id }));
        printed["text"].as_str().unwrap().to_owned()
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

    /// The same for one that ends its jobs after some seconds without the server.
    pub fn join_impatient(house: &House, folder: &Path, code: &str, seconds: &str) -> Self {
        Self::join_with(house, folder, code, ("NBK_WORKER_ALONE", seconds))
    }

    /// The same with something in its environment.
    pub fn join_with(house: &House, folder: &Path, code: &str, env: (&str, &str)) -> Self {
        let mut command = worker(folder);
        command.env(env.0, env.1);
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

    /// Its number, to end it in a way of one's own.
    pub fn pid(&self) -> u32 {
        self.0.child.id()
    }

    /// Whether it can run containers.
    pub fn has_containers(house: &House, at: &str) -> bool {
        let about = json!({ "ref": format!("{at}#about/it") });
        let about = || house.ok("get_record", &about)["record"]["fields"].clone();
        soon(|| about()["system"].is_string());
        about()["containers"]
            .as_str()
            .is_some_and(|it| !it.is_empty())
    }
}
