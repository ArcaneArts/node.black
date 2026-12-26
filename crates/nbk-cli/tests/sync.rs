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
    /// Where it keeps everything, in a folder with the copies of it.
    data: PathBuf,
    home: tempfile::TempDir,
}

impl Server {
    fn start() -> Self {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let mut command = nbk();
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam Reed"]);
        command.arg("--folder").arg(&data);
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
            data,
            home,
        };
        let came = common::let_in(&server.address, &code);
        server.key = came["key"].as_str().expect("a key").to_owned();
        server.codes = came["codes"].as_array().expect("codes").clone().into();
        server
    }

    /// Runs a command about backups to its end.
    #[track_caller]
    fn about_backups(&self, command: &mut Command) -> String {
        let done = command.output().unwrap();
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        let wrong = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{said}{wrong}");
        said
    }

    fn back_up(&self) {
        let place = self.home.path().join("copies");
        let mut command = nbk();
        command.args(["backup", "add"]).arg(place);
        self.about_backups(command.arg("--folder").arg(&self.data));
    }

    /// Its disk is gone. It comes back from the last backup, at the same address.
    fn put_back(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let new = self.home.path().join("data again");
        let mut command = nbk();
        command.arg("restore").arg(self.home.path().join("copies"));
        command.arg("--key-file").arg(self.data.join("key"));
        let said = self.about_backups(command.arg("--folder").arg(&new));
        assert!(said.contains("Everything is as it was"), "{said}");
        std::fs::remove_dir_all(&self.data).unwrap();
        self.data = new;
        let mut command = nbk();
        let port = self.address.trim_start_matches("http://localhost:");
        command.args(["serve", "--listen", &format!("127.0.0.1:{port}")]);
        self.child = command.arg("--folder").arg(&self.data).spawn().unwrap();
        let said = lines(&mut self.child);
        let first = said.recv_timeout(Duration::from_secs(60));
        assert_eq!(first.unwrap(), format!("node.black is at {}", self.address));
    }

    /// The names of everything in a folder and below, as whoever has this key sees it.
    fn names(&self, key: &str, folder: &str) -> Vec<String> {
        let ask = json!({ "ref": folder, "limit": 1000 });
        let mut got = ureq::post(format!("{}/v1/list", self.address))
            .header("authorization", format!("Bearer {key}"))
            .send_json(&ask)
            .expect("an answer");
        let list: Value = got.body_mut().read_json().expect("JSON");
        let mut out = Vec::new();
        for one in list["items"].as_array().unwrap() {
            let name = one["name"].as_str().unwrap();
            out.push(name.to_owned());
            if one["holds_nodes"] == true {
                let inside = self.names(key, &format!("{folder}/{name}"));
                out.extend(inside.into_iter().map(|one| format!("{name}/{one}")));
            }
        }
        out.sort();
        out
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

/// Sam signs in to another avatar, and somebody else to this one. The laptop of Sam is
/// out like a browser of theirs, and gets nothing of what comes after them.
#[test]
fn a_computer_stops_when_its_person_leaves_the_avatar() {
    let server = Server::start();
    let mut mac = Computer::new("Sam's Mac", &server);
    mac.write("plan.md", "one");
    mac.once(&server);
    mac.start(&server);
    // Somebody has to run everything after that.
    let dana = server.ok("/v1/add_avatar", json!({ "name": "Dana" }));
    let invite = json!({ "user": dana["id"] });
    let code = server.ok("/v1/invite", invite)["code"].clone();
    let dana = common::let_in(&server.address, code.as_str().unwrap());
    let share = json!({ "ref": "/", "user": "dana", "level": "admin" });
    server.ok("/v1/share", share);
    server.ok("/v1/add_avatar", json!({ "name": "Next" }));
    let me = server.ok("/v1/me", json!({}))["user"]["id"].clone();
    let to = json!({ "way": "person", "to": "next" });
    server.ok("/v1/take_way_in", to);

    let mut child = mac.runs.take().unwrap();
    wait_until("it stopped", || child.try_wait().unwrap().is_some());
    let mut said = String::new();
    let mut from = child.stderr.take().unwrap();
    from.read_to_string(&mut said).unwrap();
    assert!(said.contains("cut off"), "{said}");

    let danas = Server {
        child: Command::new("true").spawn().unwrap(),
        address: server.address.clone(),
        key: dana["key"].as_str().unwrap().to_owned(),
        codes: Default::default(),
        data: PathBuf::new(),
        home: tempfile::tempdir().unwrap(),
    };
    let code = danas.ok("/v1/invite", json!({ "user": me }))["code"].clone();
    common::let_in(&server.address, code.as_str().unwrap());
    let secret = json!({ "in": "/Work", "name": "secret.md", "text": "not for Sam" });
    danas.ok("/v1/create", secret);
    let again = mac.command(&server).arg("--once").output().unwrap();
    assert!(!again.status.success());
    let said = String::from_utf8_lossy(&again.stderr);
    assert!(said.contains("cut off"), "{said}");
    assert_eq!(mac.all().len(), 1, "{:?}", mac.all());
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

/// What was there when the backup was made, what came after it, and what the server
/// never heard of. All of it is on both computers in the end, and once.
#[test]
fn a_server_from_a_backup_gets_back_what_only_computers_have() {
    let mut server = Server::start();
    let (mut mac, mut pc) = (
        Computer::new("Sam's Mac", &server),
        Computer::new("Sam's PC", &server),
    );
    mac.write("plan.md", "one");
    mac.write("docs/notes.md", "from the start");
    mac.write("docs/gone soon.md", "somebody removes this later");
    mac.once(&server);
    pc.once(&server);
    server.back_up();

    // Everybody goes on, and the server has all of it.
    mac.write("plan.md", "two");
    let film: Vec<u8> = (0..5 << 20).map(|i: u32| (i * 11 % 251) as u8).collect();
    mac.write("trip/day 1/film.mp4", &film);
    mac.write("trip/diary.md", "We went by boat.");
    pc.write("from the PC.txt", "hello");
    mac.once(&server);
    pc.once(&server);
    pc.write("trip/diary.md", "We went by boat, and it rained.");
    pc.once(&server);
    mac.once(&server);
    assert!(mac.all() == pc.all() && mac.all().len() == 6);
    // This is only on one of them when it happens.
    mac.write("never sent.md", "from the Mac");
    pc.write("docs/notes.md", "and more on the PC");
    let (before_mac, before_pc) = (mac.all(), pc.all());
    server.put_back();

    // Both come at the same time, and one of them dies on the way.
    mac.start(&server);
    pc.start(&server);
    std::thread::sleep(Duration::from_millis(1500));
    mac.kill();
    mac.start(&server);
    let copy = "plan (before the restore).md";
    wait_until("both have everything", || {
        let (one, other) = (mac.all(), pc.all());
        one == other && one.len() == 8 && one.contains_key("never sent.md")
    });
    // And it stays like that.
    std::thread::sleep(Duration::from_secs(5));
    mac.runs();
    pc.runs();
    mac.kill();
    pc.kill();
    mac.once(&server);
    pc.once(&server);
    let all = mac.all();
    assert!(all == pc.all());
    let says = |name: &str| String::from_utf8_lossy(&all[name]).into_owned();
    assert_eq!(says("plan.md"), "one", "the server is right about its own");
    assert_eq!(says(copy), "two");
    assert_eq!(says("trip/diary.md"), "We went by boat, and it rained.");
    assert_eq!(says("docs/notes.md"), "and more on the PC");
    assert_eq!(says("from the PC.txt"), "hello");
    assert!(all["trip/day 1/film.mp4"] == film);
    // Nothing that anybody had is anywhere less than once, and nothing twice.
    for (name, bytes) in before_mac.iter().chain(&before_pc) {
        if name != "docs/notes.md" || bytes == b"and more on the PC" {
            assert_eq!(
                all.values().filter(|one| *one == bytes).count(),
                1,
                "{name}"
            );
        }
    }
    assert_eq!(all.len(), 8, "{:?}", all.keys());
    let mut names: Vec<_> = server.names(&server.key, "/Work");
    names.retain(|name| name.contains('.'));
    assert_eq!(names, all.keys().cloned().collect::<Vec<_>>());
}

/// Claude had access when the backup was made, and lost it after that. Then Sam wrote
/// something. Once the server is back, Claude is in again, and must not see that before
/// Sam says so.
#[test]
fn a_server_from_a_backup_shows_nobody_what_they_could_not_see() {
    let mut server = Server::start();
    server.ok("/v1/add_avatar", json!({ "name": "Claude" }));
    let new = json!({ "user": "claude", "name": "a script", "kind": "key", "level": "read", "only": null });
    let claude = server.ok("/v1/connect", new)["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let mac = Computer::new("Sam's Mac", &server);
    mac.write("plan.md", "for both of us");
    mac.once(&server);
    let share = json!({ "ref": "/Work", "user": "claude", "level": "read" });
    server.ok("/v1/share", share);
    mac.once(&server);
    assert_eq!(server.names(&claude, "/Work"), ["plan.md"]);
    server.back_up();

    server.ok("/v1/unshare", json!({ "ref": "/Work", "user": "claude" }));
    mac.once(&server);
    mac.write("about Claude.md", "not for Claude");
    mac.write("plan.md", "without Claude");
    mac.once(&server);
    assert_eq!(server.names(&server.key, "/Work").len(), 2);
    server.put_back();

    let said = mac.once(&server);
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    assert!(
        said.contains("access again") && said.contains("--give-back"),
        "{said}"
    );
    assert_eq!(server.names(&claude, "/Work"), ["plan.md"]);
    let read = server.ok("/v1/read", json!({ "ref": "/Work/plan.md" }));
    assert_eq!(read["text"], "for both of us");
    assert_eq!(
        mac.all()["about Claude.md"],
        b"not for Claude",
        "it is still here"
    );
    assert!(mac.all().values().any(|bytes| bytes == b"without Claude"));

    // Sam closes the folder to Claude once more, and says so.
    server.ok("/v1/unshare", json!({ "ref": "/Work", "user": "claude" }));
    let done = mac
        .command(&server)
        .args(["--once", "--give-back"])
        .output();
    let done = done.unwrap();
    assert!(done.status.success(), "{done:?}");
    let expected = ["about Claude.md", "plan (before the restore).md", "plan.md"];
    assert_eq!(server.names(&server.key, "/Work"), expected);
    assert_eq!(mac.all().len(), 3, "{:?}", mac.all().keys());
    let again = mac.once(&server);
    let again = String::from_utf8_lossy(&again.stdout).into_owned();
    assert!(!again.contains("--give-back"), "{again}");
}
