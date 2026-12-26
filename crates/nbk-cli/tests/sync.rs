//! `nbk sync` against `nbk serve`: the real program on both ends, and two folders
//! that stand for two computers.

mod common;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

fn nbk() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.env("NBK_ALLOW_ROOT", "1");
    // They pass files to each other as well, and nobody in the real network of this
    // computer sees any of it.
    command.env("NBK_DIRECT_ALONE", "1");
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
    /// To come in once more with each.
    codes: std::sync::Mutex<Vec<Value>>,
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
            codes: Default::default(),
            _folder: folder,
        };
        let came = common::let_in(&server.address, &code);
        server.key = came["key"].as_str().expect("a key").to_owned();
        server.codes = came["codes"].as_array().expect("codes").clone().into();
        server
    }

    /// What `nbk login` gets for a computer, under its name.
    fn key_for(&self, computer: &str) -> String {
        let code = self.codes.lock().unwrap().pop().expect("one is left");
        let came = common::with_code(&self.address, &code, computer);
        came["key"].as_str().expect("a key").to_owned()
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
    key: String,
    folder: PathBuf,
    state: PathBuf,
    /// Another way to the server than the direct one.
    through: Option<String>,
    runs: Option<Child>,
    _disk: tempfile::TempDir,
}

impl Computer {
    fn new(name: &'static str, server: &Server) -> Self {
        let disk = tempfile::tempdir().unwrap();
        let folder = disk.path().canonicalize().unwrap().join("Work");
        std::fs::create_dir(&folder).unwrap();
        Self {
            name,
            key: server.key_for(name),
            state: disk.path().join("state"),
            folder,
            through: None,
            runs: None,
            _disk: disk,
        }
    }

    fn command(&self, server: &Server) -> Command {
        self.with(server, "/Work")
    }

    fn with(&self, server: &Server, there: &str) -> Command {
        let mut command = nbk();
        command.arg("sync").arg(&self.folder).arg(there);
        let address = self.through.as_ref().unwrap_or(&server.address);
        command.args(["--server", address, "--computer", self.name]);
        command.arg("--state").arg(&self.state);
        command.env("NBK_LOGINS", self.state.with_extension("logins"));
        command.env("NBK_KEY", &self.key);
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

    #[track_caller]
    fn runs(&mut self) -> bool {
        let child = self.runs.as_mut().expect("it was started");
        assert_eq!(child.try_wait().unwrap(), None, "it goes on");
        true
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
    let (mut mac, mut pc) = (
        Computer::new("Sam's Mac", &server),
        Computer::new("Sam's PC", &server),
    );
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
    assert!(
        !is_on_disk(&mac.state, &mac.key),
        "the key is in one place only"
    );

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
    let mut mac = Computer::new("Sam's Mac", &server);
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
    // With a new key it goes on.
    mac.key = server.key_for("Sam's Mac");
    mac.write("later.md", "two");
    mac.once(&server);
    let read = server.ok("/v1/read", json!({ "ref": "/Work/later.md" }));
    assert_eq!(read["text"], "two");
    assert_eq!(
        mac.all().len(),
        2,
        "nothing is there twice: {:?}",
        mac.all()
    );
}

#[test]
fn it_says_what_is_wrong() {
    let server = Server::start();
    let mac = Computer::new("Sam's Mac", &server);
    let fails = |change: &dyn Fn(&mut Command)| {
        let mut command = mac.command(&server);
        change(command.arg("--once"));
        let done = command.output().unwrap();
        assert!(!done.status.success());
        String::from_utf8_lossy(&done.stderr).into_owned()
    };
    let nobody = fails(&|command| {
        command.env_remove("NBK_KEY");
    });
    assert!(nobody.contains("nbk login"), "{nobody}");
    let wrong = fails(&|command| {
        command.env("NBK_KEY", "something else");
    });
    assert!(wrong.contains("signed out"), "{wrong}");
    let git = mac.folder.join(".git");
    std::fs::create_dir(&git).unwrap();
    let said = fails(&|_| {});
    assert!(said.contains("Git"), "{said}");
    std::fs::remove_dir(&git).unwrap();

    // It never goes from one folder on the server to another without being asked.
    mac.write("plan.md", "one");
    mac.once(&server);
    server.ok(
        "/v1/create",
        json!({ "in": "/", "name": "Other", "kind": "folder" }),
    );
    let other = |fine: bool| {
        let done = mac.with(&server, "/Other").arg("--once").output().unwrap();
        assert_eq!(done.status.success(), fine);
        String::from_utf8_lossy(&done.stderr).into_owned()
    };
    let said = other(false);
    assert!(said.contains("in step with Work already"), "{said}");
    let done = mac.command(&server).arg("--forget").output().unwrap();
    assert!(done.status.success(), "{done:?}");
    assert!(!mac.folder.join(".node.black").exists());
    other(true);
    for path in ["/Work/plan.md", "/Other/plan.md"] {
        let read = server.ok("/v1/read", json!({ "ref": path }));
        assert_eq!(read["text"], "one", "{path}");
    }
}

#[test]
fn several_folders_run_at_once_and_one_only_once() {
    let server = Server::start();
    let mut mac = Computer::new("Sam's Mac", &server);
    let mut pictures = Computer::new("Sam's Mac", &server);
    // The same computer and key, with another folder.
    pictures.state = mac.state.clone();
    pictures.key = mac.key.clone();
    let work = json!({ "in": "/", "name": "Work", "kind": "folder" });
    server.ok("/v1/create", work);
    mac.write("plan.md", "one");
    pictures.write("cat.jpg", "a cat");
    mac.start(&server);
    pictures.start(&server);
    let there = |name: &str| {
        let there = server.ok("/v1/list", json!({ "ref": "/Work" }));
        there.to_string().contains(name)
    };
    wait_until("both are there", || mac.runs() && pictures.runs());
    wait_until("the files are on the server", || {
        there("plan.md") && there("cat.jpg")
    });
    wait_until("each has both", || {
        mac.all().len() == 2 && pictures.all().len() == 2
    });
    let again = mac.command(&server).arg("--once").output().unwrap();
    let said = String::from_utf8_lossy(&again.stderr);
    assert!(said.contains("in step already"), "{said}");
}

/// None of them finds the folder on the server, so each makes it. It is one folder in
/// the end, and nobody gives up.
#[test]
fn computers_that_start_at_the_same_moment_share_one_folder() {
    let server = Server::start();
    let names = ["Sam's Mac", "Sam's PC", "Sam's laptop", "Sam's old Mac"];
    let mut all = names.map(|name| Computer::new(name, &server));
    for (n, one) in all.iter().enumerate() {
        one.write(&format!("{n}.md"), format!("from {}", one.name));
        one.write("docs/same.md", "the same");
    }
    for one in &mut all {
        one.start(&server);
    }
    let has_all = |one: &Computer| one.all().len() == names.len() + 1;
    wait_until("everybody has everything", || {
        all.iter_mut().all(Computer::runs) && all.iter().all(has_all)
    });
    for (n, name) in names.iter().enumerate() {
        let file = format!("{n}.md");
        let said = format!("from {name}").into_bytes();
        assert!(all.iter().all(|one| one.all()[&file] == said), "{file}");
    }
    let top = server.ok("/v1/list", json!({ "ref": "/" }));
    let top = top["items"].as_array().unwrap().iter();
    let named = top.filter(|it| it["name"].as_str().unwrap().starts_with("Work"));
    assert_eq!(named.count(), 1);
}

/// The way of one computer to the server, which counts what comes over it.
struct Counted {
    address: String,
    down: Arc<AtomicU64>,
}

impl Counted {
    fn to(server: &Server) -> Self {
        let there = server.address.trim_start_matches("http://").to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let down = Arc::new(AtomicU64::new(0));
        let count = down.clone();
        std::thread::spawn(move || {
            for here in listener.incoming().flatten() {
                let Ok(there) = TcpStream::connect(&there) else {
                    continue;
                };
                let back = (there.try_clone().unwrap(), here.try_clone().unwrap());
                let count = count.clone();
                std::thread::spawn(move || pass(here, there, None));
                std::thread::spawn(move || pass(back.0, back.1, Some(count)));
            }
        });
        Self { address, down }
    }
}

fn pass(mut from: TcpStream, mut to: TcpStream, count: Option<Arc<AtomicU64>>) {
    let mut part = vec![0; 64 << 10];
    while let Ok(read @ 1..) = from.read(&mut part) {
        if let Some(count) = &count {
            count.fetch_add(read as u64, Ordering::Relaxed);
        }
        if to.write_all(&part[..read]).is_err() {
            break;
        }
    }
    let _ = to.shutdown(Shutdown::Both);
    let _ = from.shutdown(Shutdown::Both);
}

/// Three computers in one room. One of them puts a film in, and the other two get it
/// from there and not over the line of the server. Then one is told not to do that.
#[test]
fn a_film_goes_from_one_computer_to_the_next() {
    let server = Server::start();
    let film = |seed: u32| -> Vec<u8> {
        let mut dice = seed;
        let bytes = (0..9 << 20).map(|_| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 24) as u8
        });
        bytes.collect()
    };
    let ways = [(); 3].map(|()| Counted::to(&server));
    let mut all = ["Sam's Mac", "Sam's PC", "Sam's Linux"].map(|name| Computer::new(name, &server));
    for (one, way) in all.iter_mut().zip(&ways) {
        one.through = Some(way.address.clone());
    }
    all[0].write("plan.md", "one");
    all[0].once(&server);
    let mut said = Vec::new();
    for one in &mut all {
        let mut command = one.command(&server);
        if one.name == "Sam's Linux" {
            command.arg("--no-direct");
        }
        let mut child = command.spawn().unwrap();
        said.push(lines(&mut child));
        one.runs = Some(child);
    }
    wait_until("all of them have the plan", || {
        all.iter().all(|one| one.all().contains_key("plan.md"))
    });
    // It says so before it listens to anybody.
    let hear = |said: &Receiver<String>, what: &str| {
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(90) {
            match said.recv_timeout(Duration::from_secs(1)) {
                Ok(line) if line.contains(what) => return true,
                _ => {}
            }
        }
        false
    };
    assert!(hear(&said[0], "This one listens for it at 127.0.0.1:"));
    assert!(hear(&said[1], "This one listens for it at 127.0.0.1:"));
    let came = |i: usize| ways[i].down.load(Ordering::Relaxed);
    let before = [0, 1, 2].map(came);
    let first = film(1);
    all[0].write("film.mp4", &first);
    wait_until("all of them have the film", || {
        all.iter()
            .all(|one| one.all().get("film.mp4") == Some(&first))
    });
    let after = [0, 1, 2].map(|i| came(i) - before[i]);
    let small = 1 << 20;
    assert!(after[0] < small && after[1] < small, "{after:?}");
    assert!(after[2] >= first.len() as u64, "{after:?}");

    // The one in the middle ends, and the last one goes on with the server alone.
    all[0].kill();
    let second = film(2);
    all[2].write("second.mp4", &second);
    wait_until("the PC has the second one", || {
        all[1].all().get("second.mp4") == Some(&second)
    });
    assert!(all[1].runs() && all[2].runs());
}
