//! Starts the real program on an empty folder and uses it like an app does.
//! Everything there is meets here: the store, the tree, every driver, the doors.

mod common;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

#[cfg(unix)]
#[path = "serve/git.rs"]
mod git;

#[cfg(unix)]
#[path = "serve/over_ssh.rs"]
mod over_ssh;

struct Server {
    child: Child,
    said: Receiver<String>,
    address: String,
}

fn command(folder: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
    command
        .args(["--person", "Sam Reed", "--folder"])
        .arg(folder);
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    command.stderr(Stdio::piped());
    // A test is a place where running as root is nobody's mistake.
    command.env("NBK_ALLOW_ROOT", "1");
    command
}

impl Server {
    fn start(folder: &Path) -> Self {
        Self::start_with(folder, &["--no-ssh"])
    }

    fn start_with(folder: &Path, more: &[&str]) -> Self {
        let mut child = command(folder).args(more).spawn().expect("nbk starts");
        let out = BufReader::new(child.stdout.take().expect("piped"));
        let (to, said) = channel();
        std::thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let mut server = Self {
            child,
            said,
            address: String::new(),
        };
        let first = server.hear("node.black is at ");
        server.address = first["node.black is at ".len()..].to_owned();
        server
    }

    /// The next line that starts like this.
    fn hear(&mut self, start: &str) -> String {
        loop {
            match self.said.recv_timeout(Duration::from_secs(60)) {
                Ok(line) if line.starts_with(start) => return line,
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

    /// The code in the link for the first person.
    fn code(&mut self) -> String {
        let start = format!("{}/invite/", self.address);
        self.hear(&start)[start.len()..].to_owned()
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

    /// Sam's key, from the printed link.
    fn let_sam_in(&mut self) -> String {
        let code = self.code();
        let got = common::let_in(&self.address, &code);
        assert_eq!(got["user"]["name"], "Sam Reed");
        got["key"].as_str().expect("a key").to_owned()
    }

    fn read(&self, key: &str, at: &str) -> Vec<u8> {
        let ask = ureq::get(format!("{}/v1/read", self.address)).query("ref", at);
        let ask = ask.header("authorization", format!("Bearer {key}"));
        let mut got = ask.call().expect("an answer");
        got.body_mut().read_to_vec().expect("all of it")
    }

    /// Everything it said that nobody has heard yet, after it has ended.
    fn rest(mut self) -> String {
        let _ = self.child.kill();
        self.child.wait().expect("it ends");
        self.said.iter().collect::<Vec<_>>().join("\n")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn everything_there_is_works_together_and_survives_being_killed() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = Server::start(folder.path());
    let key = server.let_sam_in();
    let me = server.ok("/v1/me", &key, json!({}));
    assert_eq!(
        (&me["level"], &me["top"]["name"]),
        (&json!("admin"), &json!("Tidewater"))
    );

    // One of every kind that somebody can make.
    let kinds = server.ok("/v1/kinds", &key, json!({}));
    let kinds = kinds.as_array().unwrap().iter();
    let kinds: Vec<&str> = kinds
        .flat_map(|driver| driver["kinds"].as_array().unwrap())
        .map(|kind| kind["id"].as_str().unwrap())
        // The second one is a folder on another server, so it needs one.
        .filter(|kind| !["user", "mount"].contains(kind))
        .collect();
    assert!(kinds.len() >= 5, "{kinds:?}");
    for kind in &kinds {
        let mut new = json!({"in": "/", "name": format!("my {kind}"), "kind": kind});
        if *kind == "domain" {
            // What somebody calls it has to be a real name, there or here.
            new["input"] = json!({"name": "example.test"});
        }
        let made = server.ok("/v1/create", &key, new);
        assert_eq!(made["entry"]["kind"], *kind);
    }

    // A file, in a folder.
    let new = json!({"in": "/my folder", "name": "plan.md", "text": "# Plan\n"});
    server.ok("/v1/create", &key, new);
    // A record, through an action of a driver.
    let event = json!({"title": "Launch", "start": "2026-12-28T15:00"});
    let add = json!({"ref": "/my calendar", "action": "add", "input": event});
    server.ok("/v1/call", &key, add);
    // A mail, which `nbk` starts itself again to read.
    let mail = "From: Dana <dana@example.org>\r\nTo: sam@example.org\r\n\
                Subject: The boathouse\r\nMessage-ID: <1@example.org>\r\n\
                Date: Thu, 24 Dec 2026 10:00:00 +0000\r\n\r\nThe roof is done.\r\n";
    let bring = json!({"ref": "/my inbox", "action": "bring_in", "input": {"text": mail}});
    server.ok("/v1/call", &key, bring);

    let look = |server: &Server| {
        assert_eq!(server.read(&key, "/my folder/plan.md"), b"# Plan\n");
        let query = json!({"ref": "/my calendar", "query": {"kind": "event", "limit": 9}});
        let events = server.ok("/v1/query", &key, query);
        assert_eq!(events["items"][0]["fields"]["title"], "Launch", "{events}");
        let query = json!({"ref": "/my inbox", "query": {"kind": "message", "limit": 9}});
        let mails = server.ok("/v1/query", &key, query);
        assert_eq!(
            mails["items"][0]["fields"]["subject"], "The boathouse",
            "{mails}"
        );
        let all = server.ok("/v1/list", &key, json!({"ref": "/"}));
        // The kinds, and the folder with everybody.
        assert_eq!(all["items"].as_array().unwrap().len(), kinds.len() + 1);
    };
    look(&server);

    // Without a moment to clean up.
    server.child.kill().unwrap();
    let again = Server::start(folder.path());
    look(&again);
    let said = again.rest();
    assert!(!said.contains("/invite/"), "Sam is in already: {said}");
}

#[test]
fn until_somebody_is_in_every_start_prints_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let first = Server::start(folder.path()).code();
    let mut server = Server::start(folder.path());
    let old = json!({"code": first});
    let got = server.post("/auth/new_authenticator", "", &old);
    assert_eq!(got.0, 404, "only the last one works");
    server.let_sam_in();
}

#[test]
fn what_is_wrong_is_said_in_words() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start(folder.path());
    let fails = |command: &mut Command| {
        let out = command.output().expect("nbk starts");
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        let said = String::from_utf8(out.stderr).unwrap();
        assert!(said.starts_with("nbk: "), "{said}");
        said
    };
    // The folder belongs to the one that runs.
    let said = fails(&mut command(folder.path()));
    assert!(
        said.contains(&folder.path().display().to_string()),
        "{said}"
    );
    // So does its port, and then nothing is made.
    let other = tempfile::tempdir().unwrap();
    let new = other.path().join("new");
    let port = server.address.rsplit(':').next().unwrap();
    let mut taken = Command::new(env!("CARGO_BIN_EXE_nbk"));
    taken.env("NBK_ALLOW_ROOT", "1");
    taken.args([
        "serve",
        "--listen",
        &format!("127.0.0.1:{port}"),
        "--folder",
    ]);
    let said = fails(taken.arg(&new));
    assert!(said.contains("cannot listen"), "{said}");
    assert!(!new.exists());
}

#[cfg(unix)]
#[test]
fn it_ends_when_it_is_asked_to() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = Server::start(folder.path());
    server.let_sam_in();
    let id = server.child.id().to_string();
    let asked = Command::new("kill").args(["-TERM", &id]).status().unwrap();
    assert!(asked.success());
    let ended = server.child.wait().unwrap();
    assert!(ended.success(), "{ended}");
}

/// Whoever reads the folder reads everything in it, past every access rule.
#[cfg(unix)]
#[test]
fn nobody_else_on_this_computer_can_open_the_folder() {
    use std::os::unix::fs::PermissionsExt;
    let place = tempfile::tempdir().unwrap();
    let folder = place.path().join("srv/node.black");
    drop(Server::start(&folder));
    let mode = |at: &Path| std::fs::metadata(at).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&folder), 0o700);
    // What somebody made or opened on purpose stays as it is.
    let own = place.path().join("own");
    std::fs::create_dir(&own).unwrap();
    std::fs::set_permissions(&own, PermissionsExt::from_mode(0o750)).unwrap();
    drop(Server::start(&own));
    assert_eq!(mode(&own), 0o750);
}

/// Sam lost every device and every code, and is the only Admin. Whoever starts the
/// server can let them back in, and nobody else gets a link from that.
#[test]
fn whoever_starts_the_server_can_let_somebody_back_in() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = Server::start(folder.path());
    let old = server.let_sam_in();
    drop(server);
    let mut child = command(folder.path());
    let nobody = child.args(["--let-in", "nobody"]).output().unwrap();
    let why = String::from_utf8(nobody.stderr).unwrap();
    assert!(!nobody.status.success() && why.contains("nobody"), "{why}");

    let mut again = Server::start_with(folder.path(), &["--let-in", "sam-reed"]);
    let new = again.let_sam_in();
    assert_ne!(old, new);
    let me = again.ok("/v1/me", &new, json!({}));
    assert_eq!(me["level"], "admin");
}

/// A small disk that is one file. Only a Mac can make one without asking for a
/// password.
#[cfg(target_os = "macos")]
struct SmallDisk {
    image: std::path::PathBuf,
    at: std::path::PathBuf,
}

#[cfg(target_os = "macos")]
impl SmallDisk {
    fn new(home: &Path) -> Self {
        let (image, at) = (home.join("disk.dmg"), home.join("disk"));
        std::fs::create_dir(&at).unwrap();
        let disk = Self { image, at };
        let file = disk.image.to_str().unwrap();
        Self::hdiutil(&[
            "create", "-size", "600m", "-fs", "APFS", "-volname", "small", file,
        ]);
        disk.connect();
        disk
    }

    fn hdiutil(args: &[&str]) {
        let done = Command::new("hdiutil").args(args).output().unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{args:?}: {said}");
    }

    fn connect(&self) {
        let (at, image) = (self.at.to_str().unwrap(), self.image.to_str().unwrap());
        Self::hdiutil(&[
            "attach",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
            at,
            image,
        ]);
    }

    /// As if somebody pulled the cable: every open file is of no use from now on.
    fn take_away(&self) {
        Self::hdiutil(&["detach", "-force", self.at.to_str().unwrap()]);
    }
}

#[cfg(target_os = "macos")]
impl Drop for SmallDisk {
    fn drop(&mut self) {
        use std::os::unix::fs::MetadataExt;
        // If it was taken away, this is a folder on another disk.
        let disk = |path: &Path| path.metadata().map(|it| it.dev()).ok();
        if disk(&self.at) == self.at.parent().and_then(disk) {
            return;
        }
        let mut detach = Command::new("hdiutil");
        let _ = detach.args(["detach", "-force"]).arg(&self.at).output();
    }
}

/// How many seconds of work a program has done so far.
#[cfg(target_os = "macos")]
fn worked(child: &Child) -> f64 {
    let ps = Command::new("ps")
        .args(["-o", "time=", "-p", &child.id().to_string()])
        .output()
        .unwrap();
    let text = String::from_utf8(ps.stdout).unwrap();
    let parts = text
        .trim()
        .split(':')
        .map(|part| part.parse::<f64>().unwrap());
    parts.fold(0.0, |sum, part| sum * 60.0 + part)
}

/// The disk with everything is taken away under a server at work. It goes on
/// answering, and what it says is true. Nothing is confirmed that is not saved, the
/// log has it once, and nothing goes round in circles. Once the disk is back, the
/// server is as well, with everything that was confirmed.
#[cfg(target_os = "macos")]
#[test]
fn a_disk_that_goes_away_is_said_and_comes_back() {
    // Not in memory, because the system mounts no disk that is a file on such a one.
    let home = tempfile::tempdir_in("/private/tmp").unwrap();
    let disk = SmallDisk::new(home.path());
    let mut server = Server::start(&disk.at.join("org"));
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let (log, err) = (lines.clone(), server.child.stderr.take().unwrap());
    std::thread::spawn(move || {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            log.lock().unwrap().push(line);
        }
    });
    let code = server.code();
    let came = common::let_in(&server.address, &code);
    let key = came["key"].as_str().unwrap().to_owned();
    let new = |name: &str| json!({ "in": "/", "name": name, "text": "Hello" });
    for n in 0..30 {
        let made = server.post("/v1/create", &key, &new(&format!("early {n}.md")));
        assert_eq!(made.0, 200, "{made:?}");
    }

    disk.take_away();
    for n in 0..40 {
        let made = server.post("/v1/create", &key, &new(&format!("late {n}.md")));
        let why = "the disk of this server is not answering";
        assert_eq!((made.0, &made.1["message"]), (503, &json!(why)), "{made:?}");
        // Whoever only looks gets what there is or the same words. Never that there is
        // nothing, or that their key does not count any more.
        let list = json!({ "ref": "/", "limit": 1000 });
        let list = server.post("/v1/list", &key, &list);
        match list.0 {
            200 => assert!(list.1["items"].as_array().unwrap().len() > 30, "{list:?}"),
            _ => assert_eq!((list.0, &list.1["message"]), (503, &json!(why))),
        }
    }
    let before = worked(&server.child);
    std::thread::sleep(Duration::from_secs(5));
    let busy = worked(&server.child) - before;
    assert!(busy < 2.0, "it works for {busy} of 5 seconds on nothing");
    let said = lines.lock().unwrap().clone();
    let gone = said.iter().filter(|line| line.contains("is gone")).count();
    assert!(gone == 1 && said.len() <= 3, "{said:#?}");
    assert!(
        !said.iter().any(|line| line.contains("damaged")),
        "{said:#?}"
    );

    disk.connect();
    let first = server.hear("node.black is at ");
    server.address = first["node.black is at ".len()..].to_owned();
    let list = json!({ "ref": "/", "limit": 1000 });
    let (status, list) = server.post("/v1/list", &key, &list);
    assert_eq!(status, 200, "{list}");
    let names = list["items"].as_array().unwrap().iter();
    let names: Vec<_> = names.map(|it| it["name"].as_str().unwrap()).collect();
    let early = names
        .iter()
        .filter(|name| name.starts_with("early"))
        .count();
    assert_eq!(early, 30, "{names:?}");
    assert!(
        !names.iter().any(|name| name.starts_with("late")),
        "{names:?}"
    );
    let made = server.post("/v1/create", &key, &new("after.md"));
    assert_eq!(made.0, 200, "{made:?}");
    drop(server);
}
