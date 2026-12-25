//! `nbk sync` against `nbk serve`: the real program on both ends, and two folders
//! that stand for two computers.

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

const PASSWORD: &str = "a long sentence";

fn nbk() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.env("NBK_ALLOW_ROOT", "1");
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    command
}

fn lines(child: &mut Child) -> Receiver<String> {
    let out = BufReader::new(child.stdout.take().expect("piped"));
    let (to, said) = channel();
    std::thread::spawn(move || {
        for line in out.lines().map_while(Result::ok) {
            let _ = to.send(line);
        }
    });
    said
}

/// A server with Sam in it.
struct Server {
    child: Child,
    address: String,
    key: String,
    handle: String,
    _folder: tempfile::TempDir,
}

impl Server {
    fn start() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut command = nbk();
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam Reed"]);
        command.arg("--folder").arg(folder.path().join("data"));
        let mut child = command.spawn().expect("nbk starts");
        let said = lines(&mut child);
        let hear = |start: &str| loop {
            let line = said.recv_timeout(Duration::from_secs(120));
            let line = line.unwrap_or_else(|_| panic!("it never said {start:?}"));
            if let Some(rest) = line.strip_prefix(start) {
                return rest.to_owned();
            }
        };
        let address = hear("node.black is at ");
        let code = hear(&format!("{address}/invite/"));
        let mut server = Self {
            child,
            address,
            key: String::new(),
            handle: String::new(),
            _folder: folder,
        };
        let accept = json!({ "code": code, "password": PASSWORD, "app": "A test" });
        let got = server.ok("/auth/accept", accept);
        server.key = got["key"].as_str().unwrap().to_owned();
        server.handle = got["user"]["handle"].as_str().unwrap().to_owned();
        server
    }

    #[track_caller]
    fn ok(&self, path: &str, body: Value) -> Value {
        let mut ask = ureq::post(format!("{}{path}", self.address));
        if !self.key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {}", self.key));
        }
        let mut got = ask.send_json(&body).expect("an answer");
        got.body_mut().read_json().expect("JSON")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One computer, with a folder that somebody works in.
struct Computer {
    name: &'static str,
    folder: PathBuf,
    state: PathBuf,
    runs: Option<Child>,
    _disk: tempfile::TempDir,
}

impl Computer {
    fn new(name: &'static str) -> Self {
        let disk = tempfile::tempdir().unwrap();
        let folder = disk.path().canonicalize().unwrap().join("Work");
        std::fs::create_dir(&folder).unwrap();
        Self {
            name,
            state: disk.path().join("state"),
            folder,
            runs: None,
            _disk: disk,
        }
    }

    fn command(&self, server: &Server) -> Command {
        let mut command = nbk();
        command.arg("sync").arg(&self.folder);
        command.arg(format!("{}/Work", server.address));
        command.args(["--user", &server.handle, "--computer", self.name]);
        command.arg("--state").arg(&self.state);
        command.env("NBK_PASSWORD", PASSWORD);
        command
    }

    /// Runs until both sides are the same.
    fn once(&self, server: &Server) -> Output {
        let done = self.command(server).arg("--once").output().unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{}: {said}", self.name);
        done
    }

    fn start(&mut self, server: &Server) {
        let mut child = self.command(server).spawn().unwrap();
        // Somebody has to read it, or it stands still at some point.
        let _ = lines(&mut child);
        self.runs = Some(child);
    }

    /// Without a moment to clean up.
    fn kill(&mut self) {
        if let Some(mut child) = self.runs.take() {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let path = self.folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    /// Every file in the folder, byte for byte.
    fn all(&self) -> BTreeMap<String, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut left = vec![self.folder.clone()];
        while let Some(folder) = left.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.ends_with(".node.black") {
                    continue;
                }
                if path.is_dir() {
                    left.push(path);
                    continue;
                }
                // It can be gone again by now.
                if let Ok(bytes) = std::fs::read(&path) {
                    let name = path.strip_prefix(&self.folder).unwrap();
                    out.insert(name.display().to_string(), bytes);
                }
            }
        }
        out
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.kill();
    }
}

#[track_caller]
fn wait_until(what: &str, mut is: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is() {
        assert!(began.elapsed() < Duration::from_secs(180), "never: {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn is_on_disk(folder: &Path, text: &str) -> bool {
    std::fs::read_dir(folder).unwrap().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            return is_on_disk(&path, text);
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        bytes.windows(text.len()).any(|at| at == text.as_bytes())
    })
}

#[test]
fn two_computers_and_a_server_have_the_same() {
    let server = Server::start();
    let (mut mac, mut pc) = (Computer::new("Sam's Mac"), Computer::new("Sam's PC"));
    mac.write("plan.md", "one");
    mac.write("docs/empty.txt", "");
    // Larger than what goes up in one piece.
    let film: Vec<u8> = (0..11 << 20).map(|i: u32| (i * 7 % 253) as u8).collect();
    mac.write("docs/film.mp4", &film);
    let said = mac.once(&server);
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(said.contains("in step"), "{said}");
    let read = ureq::get(format!("{}/v1/read", server.address))
        .query("ref", "/Work/docs/film.mp4")
        .header("authorization", format!("Bearer {}", server.key));
    let mut there = Vec::new();
    let mut body = read.call().unwrap().into_body().into_reader();
    body.read_to_end(&mut there).unwrap();
    assert!(there == film, "every byte is on the server");

    pc.once(&server);
    assert!(pc.all() == mac.all(), "the PC has the same");
    assert!(!is_on_disk(&mac.state, PASSWORD), "it keeps no password");

    // Both run, and what is done on one side shows up on the other.
    mac.start(&server);
    pc.start(&server);
    mac.write("plan.md", "two");
    pc.write("from the PC.txt", "hello");
    wait_until("both are the same again", || {
        let all = mac.all();
        all == pc.all() && all.len() == 4 && all["plan.md"] == b"two"
    });
    std::fs::rename(mac.folder.join("docs"), mac.folder.join("papers")).unwrap();
    wait_until("the move arrived", || {
        pc.folder.join("papers/film.mp4").exists()
    });

    // Both end without a warning, and somebody goes on working on both.
    mac.kill();
    pc.kill();
    mac.write("plan.md", "three, on the Mac");
    pc.write("plan.md", "three, on the PC");
    std::fs::remove_file(pc.folder.join("from the PC.txt")).unwrap();
    mac.once(&server);
    pc.once(&server);
    mac.once(&server);
    let all = mac.all();
    assert_eq!(all, pc.all());
    let plans: Vec<_> = all
        .iter()
        .filter(|(name, _)| name.contains("plan"))
        .collect();
    assert_eq!(plans.len(), 2, "both versions are there: {plans:?}");
    assert!(!all.contains_key("from the PC.txt"), "{:?}", all.keys());
}

#[test]
fn a_computer_that_is_cut_off_stops_and_leaves_your_files() {
    let server = Server::start();
    let mut mac = Computer::new("Sam's Mac");
    mac.write("plan.md", "one");
    mac.once(&server);
    mac.start(&server);
    let mine = server.ok("/v1/connections", json!({}));
    let mine = mine.as_array().unwrap().iter();
    let mut mine = mine.filter(|one| one["name"] == "Sam's Mac");
    let id = mine.next().expect("it is in the list")["id"].clone();
    server.ok("/v1/set_connection", json!({ "id": id, "on": false }));
    let mut child = mac.runs.take().unwrap();
    wait_until("it stopped", || child.try_wait().unwrap().is_some());
    let mut said = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut said)
        .unwrap();
    assert!(said.contains("cut off"), "{said}");
    assert_eq!(mac.all()["plan.md"], b"one", "the folder is Sam's own");
    // The next time it signs in again, and goes on.
    mac.write("plan.md", "two");
    mac.once(&server);
    let read = server.ok("/v1/read", json!({ "ref": "/Work/plan.md" }));
    assert_eq!(read["text"], "two");
}

#[test]
fn it_says_what_is_wrong() {
    let server = Server::start();
    let mac = Computer::new("Sam's Mac");
    let fails = |change: &dyn Fn(&mut Command)| {
        let mut command = mac.command(&server);
        change(command.arg("--once"));
        let done = command.output().unwrap();
        assert!(!done.status.success());
        String::from_utf8_lossy(&done.stderr).into_owned()
    };
    let wrong = fails(&|command| {
        command.env("NBK_PASSWORD", "something else");
    });
    assert!(wrong.contains("signing in"), "{wrong}");
    let nobody = fails(&|command| {
        command.env_remove("NBK_PASSWORD");
    });
    assert!(nobody.contains("NBK_PASSWORD"), "{nobody}");
    std::fs::create_dir(mac.folder.join(".git")).unwrap();
    let git = fails(&|_| {});
    assert!(git.contains("Git"), "{git}");
}
