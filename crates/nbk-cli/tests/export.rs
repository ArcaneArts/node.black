//! Everything comes out as plain files, with the real program and a real server.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct Server {
    child: Child,
    address: String,
    /// The key of Sam, who runs everything.
    sam: String,
    home: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start() -> Self {
        let home = tempfile::tempdir().unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--person", "Sam"]);
        command.arg("--folder").arg(home.path().join("server"));
        command.env("NBK_ALLOW_ROOT", "1");
        command.stdin(Stdio::null()).stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let link = loop {
            let line = lines.next().unwrap().unwrap();
            if line.contains("/invite/") {
                break line.trim().to_owned();
            }
        };
        std::thread::spawn(move || lines.for_each(drop));
        let (address, code) = link.split_once("/invite/").unwrap();
        let mut server = Self {
            child,
            address: address.to_owned(),
            sam: String::new(),
            home,
        };
        let accept = json!({"code": code, "password": "a long sentence", "app": "A test"});
        server.sam = server.ok("/auth/accept", "", &accept)["key"]
            .as_str()
            .unwrap()
            .into();
        server
    }

    #[track_caller]
    fn ok(&self, path: &str, key: &str, body: &Value) -> Value {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build();
        let mut ask = config.new_agent().post(format!("{}{path}", self.address));
        if !key.is_empty() {
            ask = ask.header("authorization", format!("Bearer {key}"));
        }
        let mut got = ask.send_json(body).unwrap();
        let said: Value = got.body_mut().read_json().unwrap();
        assert_eq!(got.status().as_u16(), 200, "{path} {body}: {said}");
        said
    }

    /// Exports something as somebody. Returns where it is, and what went wrong.
    fn export(&self, key: &str, at: &str, name: &str) -> (PathBuf, bool, String) {
        let to = self.home.path().join(name);
        let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
        command.args(["export", at]).arg(&to);
        command.env("NBK_SERVER", &self.address).env("NBK_KEY", key);
        command.env("NBK_LOGINS", self.home.path().join("logins.json"));
        let out = command.stdin(Stdio::null()).output().unwrap();
        let said = [&out.stdout[..], &out.stderr[..]].concat();
        (to, out.status.success(), String::from_utf8(said).unwrap())
    }
}

fn index(folder: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(folder.join("export.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The names in a folder, sorted.
fn names(folder: &Path) -> Vec<String> {
    let all = std::fs::read_dir(folder).unwrap();
    let mut all: Vec<_> = all
        .map(|one| one.unwrap().file_name().into_string().unwrap())
        .collect();
    all.sort();
    all
}

#[test]
fn everything_comes_out_as_plain_files() {
    let server = Server::start();
    let sam = &server.sam;
    let make = |body: Value| server.ok("/v1/create", sam, &body);
    make(json!({"in": "/", "name": "Projects", "kind": "folder"}));
    make(json!({"in": "/Projects", "name": "Empty", "kind": "folder"}));
    make(json!({"in": "/Projects", "name": "plan.md", "text": "# Plan\n"}));
    make(json!({"in": "/Projects", "name": "What now?.md", "text": "Nothing.\n"}));
    make(json!({"in": "/", "name": "Work", "kind": "calendar"}));
    for (title, start) in [
        ("Launch", "2026-12-28T15:00"),
        ("Dinner", "2026-12-29T19:00"),
    ] {
        let event = json!({"title": title, "start": start});
        let add = json!({"ref": "/Work", "action": "add", "input": event});
        server.ok("/v1/call", sam, &add);
    }
    let (to, fine, said) = server.export(sam, "/", "all");
    assert!(fine, "{said}");

    let projects = to.join("Projects");
    assert_eq!(names(&projects), ["Empty", "What now？.md", "plan.md"]);
    assert_eq!(
        std::fs::read(projects.join("plan.md")).unwrap(),
        b"# Plan\n"
    );
    let events = names(&to.join("Work"));
    let files: Vec<_> = events
        .iter()
        .filter(|name| name.ends_with(".ics"))
        .collect();
    assert_eq!(files.len(), 2, "{events:?}");
    let launch = files.iter().find(|name| name.contains("Launch")).unwrap();
    let launch = std::fs::read_to_string(to.join("Work").join(launch)).unwrap();
    assert!(launch.starts_with("BEGIN:VCALENDAR") && launch.contains("SUMMARY:Launch"));
    // Every field as well, for a program.
    let all = std::fs::read(to.join("Work/event.json")).unwrap();
    let all: Vec<Value> = serde_json::from_slice(&all).unwrap();
    assert_eq!(all.len(), 2);

    // The index knows the real names.
    let index = index(&to);
    let what = index
        .iter()
        .find(|line| line["name"] == "What now?.md")
        .unwrap();
    assert_eq!(what["path"], "Projects/What now？.md");
    assert!(what["ref"].as_str().unwrap().starts_with("node:"));

    // Only one folder of it, and never over something that is there.
    let (to, fine, _) = server.export(sam, "/Projects", "one");
    assert!(fine);
    assert_eq!(names(&to), ["Projects", "export.json"]);
    let (_, fine, said) = server.export(sam, "/Projects", "one");
    assert!(!fine && said.contains("not empty"), "{said}");
}

/// It is the same person as in the app, so they get the same and nothing more.
#[test]
fn nobody_gets_out_what_they_cannot_open() {
    let server = Server::start();
    let sam = &server.sam;
    for name in ["Open", "Closed"] {
        let make = json!({"in": "/", "name": name, "kind": "folder"});
        server.ok("/v1/create", sam, &make);
        let text = json!({"in": format!("/{name}"), "name": "a.md", "text": format!("{name}\n")});
        server.ok("/v1/create", sam, &text);
    }
    server.ok("/v1/add_user", sam, &json!({"name": "Dana Whitcombe"}));
    let users = server.ok("/v1/users", sam, &json!({}));
    let users = users["items"]
        .as_array()
        .unwrap_or_else(|| users.as_array().unwrap());
    let dana = users
        .iter()
        .find(|user| user["name"] == "Dana Whitcombe")
        .unwrap();
    let dana = dana["id"].as_str().unwrap();
    let share = json!({"ref": "/Open", "user": dana, "level": "read"});
    server.ok("/v1/share", sam, &share);
    let invited = server.ok("/v1/invite", sam, &json!({"user": dana}));
    let accept = json!({"code": invited["code"], "password": "another sentence", "app": "A test"});
    let key = server.ok("/auth/accept", "", &accept)["key"]
        .as_str()
        .unwrap()
        .to_owned();
    let (to, _, said) = server.export(&key, "/", "hers");
    let all: Vec<_> = index(&to)
        .iter()
        .map(|line| line["path"].to_string())
        .collect();
    assert!(
        all.iter().any(|path| path.contains("Open/a.md")),
        "{all:?} {said}"
    );
    assert!(!all.iter().any(|path| path.contains("Closed")), "{all:?}");
    let (_, fine, _) = server.export(&key, "/Closed", "closed");
    assert!(!fine);
}

/// A repository comes along whole, as Git itself keeps one.
#[test]
fn a_repository_comes_out_with_its_branches() {
    let server = Server::start();
    let sam = &server.sam;
    let make = json!({"in": "/", "name": "boathouse", "kind": "repository"});
    server.ok("/v1/create", sam, &make);
    let (to, fine, said) = server.export(sam, "/boathouse", "code");
    assert!(fine, "{said}");
    let bare = to.join("boathouse/repository.git");
    assert!(bare.join("HEAD").is_file() && bare.join("objects").is_dir());
    // The key is in none of the files that Git leaves.
    let config = std::fs::read_to_string(bare.join("config")).unwrap();
    assert!(!config.to_lowercase().contains("authorization"), "{config}");
}
