//! A vault with the real program: what a script gets, what is on the disk and in
//! an export, and that it comes back from a backup. What people do with one is
//! in `apps/web/tools/check-server-vault.ts`.

mod common;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

/// What must be nowhere but in an answer to whoever showed who they are.
const PASSWORD: &str = "plover-egg-basket";
const TITLE: &str = "Harbor sanctuary";
const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const HIDDEN: [&str; 3] = [PASSWORD, TITLE, SECRET];

fn nbk() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nbk"));
    command.env("NBK_ALLOW_ROOT", "1").env_remove("NBK_FOLDER");
    command.stdin(Stdio::null());
    command
}

struct Server {
    child: Child,
    address: String,
    invite: Option<String>,
}

impl Server {
    fn start(folder: &Path) -> Self {
        let mut command = nbk();
        command.args(["serve", "--listen", "127.0.0.1:0", "--name", "Tidewater"]);
        command
            .args(["--person", "Sam Reed", "--folder"])
            .arg(folder);
        let log = std::fs::File::create(folder.with_extension("log")).unwrap();
        let mut child = command.stdout(Stdio::piped()).stderr(log).spawn().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let (to, said) = channel();
        std::thread::spawn(move || {
            out.lines().map_while(Result::ok).for_each(|line| {
                let _ = to.send(line);
            });
        });
        let first = said.recv_timeout(Duration::from_secs(60)).expect("a line");
        let address = first.strip_prefix("node.black is at ").unwrap().to_owned();
        let start = format!("{address}/invite/");
        let mut invite = None;
        while let Ok(line) = said.recv_timeout(Duration::from_millis(1500)) {
            if let Some(code) = line.strip_prefix(&start) {
                invite = Some(code.to_owned());
                break;
            }
        }
        std::mem::forget(said);
        Self {
            child,
            address,
            invite,
        }
    }

    fn ask(&self, path: &str, key: &str, body: &Value) -> (u16, Value) {
        let config = ureq::Agent::config_builder().http_status_as_error(false);
        let config = config.timeout_global(Some(Duration::from_secs(60)));
        let ask = config
            .build()
            .new_agent()
            .post(format!("{}{path}", self.address));
        let ask = ask.header("authorization", format!("Bearer {key}"));
        let mut got = ask.send_json(body).unwrap();
        (got.status().as_u16(), got.body_mut().read_json().unwrap())
    }

    #[track_caller]
    fn ok(&self, path: &str, key: &str, body: &Value) -> Value {
        let (status, said) = self.ask(path, key, body);
        assert_eq!(status, 200, "{path} {body}: {said}");
        said
    }

    fn act(&self, key: &str, action: &str, on: Option<&str>, input: Value) -> (u16, Value) {
        let call = json!({ "ref": "/Team", "action": action, "on": on, "input": input });
        self.ask("/v1/call", key, &call)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => out.extend(files(&path)),
            false => out.push(path),
        }
    }
    out
}

#[track_caller]
fn nothing_in(folder: &Path) {
    let all = files(folder);
    assert!(!all.is_empty(), "{} is empty", folder.display());
    for file in all {
        let bytes = std::fs::read(&file).unwrap();
        for word in HIDDEN {
            let has = bytes
                .windows(word.len())
                .any(|part| part == word.as_bytes());
            assert!(!has, "{} has {word}", file.display());
        }
    }
}

#[test]
fn a_vault_gives_nothing_away_and_comes_back() {
    let home = tempfile::tempdir().unwrap();
    let (first, place) = (home.path().join("first"), home.path().join("backup"));
    std::fs::create_dir_all(&first).unwrap();
    let server = Server::start(&first);
    let came = common::let_in(&server.address, server.invite.as_deref().expect("a link"));
    let key = came["key"].as_str().unwrap().to_owned();

    // Coming in just now was a proof as well.
    let new = json!({ "in": "/", "name": "Team", "kind": "vault", "input": { "within": 3600 } });
    server.ok("/v1/create", &key, &new);
    let entry = json!({ "title": TITLE, "password": PASSWORD, "totp": SECRET });
    let (status, added) = server.act(&key, "add", None, entry);
    assert_eq!(status, 200, "{added}");
    let id = added["reply"]["ids"][0].as_str().unwrap().to_owned();
    let reveal = |server: &Server, key: &str| {
        server.act(
            key,
            "reveal",
            Some(&id),
            json!({ "field": "password", "why": "copied" }),
        )
    };
    let (status, shown) = reveal(&server, &key);
    assert_eq!((status, &shown["reply"]["value"]), (200, &json!(PASSWORD)));

    // A script and an AI, with everything that a person may do.
    for kind in ["key", "mcp"] {
        let new = json!({ "name": "A script", "kind": kind });
        let script = server.ok("/v1/connect", &key, &new)["key"].clone();
        let script = script.as_str().unwrap();
        for (action, on, input) in [
            ("open", None, json!({})),
            ("reveal", Some(&*id), json!({ "field": "password" })),
            ("export", None, json!({})),
            ("change", Some(&*id), json!({ "password": "mine" })),
            ("remove", Some(&*id), json!({})),
        ] {
            let (status, said) = server.act(script, action, on, input);
            assert_eq!(said["error"], "prove", "{kind} {action}: {status} {said}");
        }
        for (path, body) in [
            (
                "/v1/query",
                json!({ "ref": "/Team", "query": { "kind": "entry" } }),
            ),
            ("/v1/search", json!({ "text": "Harbor" })),
            ("/v1/history", json!({ "ref": "/Team" })),
            ("/v1/record_changes", json!({ "ref": "/Team", "after": 0 })),
        ] {
            let said = server.ask(path, script, &body).1.to_string();
            for word in HIDDEN {
                assert!(!said.contains(word), "{path} says {word}: {said}");
            }
        }
    }

    // Nor do they get to change something by taking a step of somebody back.
    let (status, changed) = server.act(&key, "change", Some(&id), json!({ "notes": "x" }));
    assert_eq!(status, 200, "{changed}");
    for (kind, level) in [("key", "write"), ("key", "admin"), ("mcp", "admin")] {
        let new = json!({ "name": "A script", "kind": kind, "level": level });
        let script = server.ok("/v1/connect", &key, &new)["key"].clone();
        let undo = json!({ "changes": [changed["change"]] });
        let undone = server.ok("/v1/undo", script.as_str().unwrap(), &undo);
        assert_eq!(undone["changes"], json!([]), "{kind} {level}: {undone}");
    }
    let undo = json!({ "changes": [changed["change"]] });
    let undone = server.ok("/v1/undo", &key, &undo);
    assert_eq!(undone["changes"], json!([changed["change"]]), "{undone}");

    // One with only variables is for scripts, and opens without asking.
    let new = json!({ "in": "/", "name": "Server", "kind": "vault", "input": { "ask": false } });
    server.ok("/v1/create", &key, &new);
    let new = json!({ "name": "Deploys", "kind": "key", "level": "write" });
    let script = server.ok("/v1/connect", &key, &new)["key"].clone();
    let script = script.as_str().unwrap();
    let call =
        |action: &str, input: Value| json!({ "ref": "/Server", "action": action, "input": input });
    server.ok(
        "/v1/call",
        script,
        &call("set", json!({ "name": "PORT", "value": "4747" })),
    );
    let env = server.ok("/v1/call", script, &call("export", json!({ "as": "env" })));
    assert_eq!(env["reply"]["text"], "PORT=4747\n");
    // In a terminal it is the file itself, so `> .env` makes one.
    let mut typed = nbk();
    typed.args(["do", "/Server", "export", "--as", "env"]);
    typed
        .env("NBK_SERVER", &server.address)
        .env("NBK_KEY", script)
        .env("NBK_LOGINS", home.path().join("logins.json"));
    let typed = typed.output().unwrap();
    assert_eq!(String::from_utf8_lossy(&typed.stdout), "PORT=4747\n");
    let (_, refused) = server.ask("/v1/call", script, &call("add", json!({ "title": "x" })));
    assert_eq!(refused["error"], "prove", "{refused}");

    // The log says what was opened, and how.
    let log = server.ok("/v1/opened", &key, &json!({ "ref": "/Team" }));
    let lines = log["items"].as_array().unwrap().iter();
    let copied: Vec<_> = lines
        .filter(|it| it["did"] == "copied something from it")
        .collect();
    assert_eq!(copied.len(), 1, "{log}");
    assert!(copied[0]["ref"].as_str().unwrap().ends_with(&id), "{log}");

    let out = home.path().join("taken out");
    let mut export = nbk();
    export.args(["export", "/"]).arg(&out);
    export
        .env("NBK_SERVER", &server.address)
        .env("NBK_KEY", &key);
    export.env("NBK_LOGINS", home.path().join("logins.json"));
    let export = export.output().unwrap();
    // It says that two things are missing, and why.
    let said = String::from_utf8_lossy(&export.stderr);
    assert!(said.contains("2 things are not in it"), "{said}");
    assert!(files(&out).iter().any(|f| f.ends_with("export.json")));
    nothing_in(&out);
    let index = std::fs::read_to_string(out.join("export.json")).unwrap();
    assert!(
        index.contains("Take it out with its own actions"),
        "{index}"
    );

    let here = |arguments: &[&str]| {
        let out = nbk()
            .args(arguments)
            .arg("--folder")
            .arg(&first)
            .output()
            .unwrap();
        assert!(out.status.success(), "{arguments:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    here(&["backup", "add", place.to_str().unwrap()]);
    let paper = here(&["key"]);
    drop(server);
    nothing_in(&first);
    nothing_in(&place);
    let log = std::fs::read_to_string(first.with_extension("log")).unwrap();
    for word in HIDDEN {
        assert!(!log.contains(word), "the server said {word}");
    }

    let second = home.path().join("second");
    let mut restore = nbk();
    restore
        .arg("restore")
        .arg(&place)
        .arg("--folder")
        .arg(&second);
    let restore = restore
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut restore = restore.spawn().unwrap();
    let mut answers = restore.stdin.take().unwrap();
    answers.write_all(paper.as_bytes()).unwrap();
    drop(answers);
    let restored = restore.wait_with_output().unwrap();
    assert!(restored.status.success(), "{restored:?}");
    let server = Server::start(&second);
    // The proof was for the server that is gone.
    assert_eq!(reveal(&server, &key).1["error"], "prove");
    let again = common::with_code(&server.address, &came["codes"][0], "Another app");
    let again = again["key"].as_str().unwrap();
    let (status, shown) = reveal(&server, again);
    assert_eq!(
        (status, &shown["reply"]["value"]),
        (200, &json!(PASSWORD)),
        "{shown}"
    );
}

const SAM: &str = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";
const DANA: &str = "age1lggyhqrw2nlhcxprm67z43rta597azn8gknawjehu9d9dl0jq3yqqvfafg";

/// Somebody with Write needs no key to send a new one, and nobody could open the
/// vault any more. Like everything else with Write, that can be taken back.
#[test]
fn nobody_loses_an_encrypted_vault_for_everybody() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("first");
    std::fs::create_dir_all(&folder).unwrap();
    let server = Server::start(&folder);
    let came = common::let_in(&server.address, server.invite.as_deref().expect("a link"));
    let (key, sam) = (came["key"].as_str().unwrap(), &came["user"]["id"]);
    let input =
        json!({ "within": 3600, "sealed": true, "key": SAM, "box": "for sam", "people": "p1" });
    let new = json!({ "in": "/", "name": "Team", "kind": "vault", "input": input });
    server.ok("/v1/create", key, &new);
    let entry = json!({ "id": "0123456789abcdef", "show": "a", "hide": "b" });
    let write = json!({ "gen": 1, "entries": [entry] });
    assert_eq!(server.act(key, "write", None, write).0, 200);
    let keys = || server.act(key, "open", None, json!({})).1["reply"]["keys"].clone();
    let before = keys();

    let dana = server.ok("/v1/add_avatar", key, &json!({ "name": "Dana" }))["id"].clone();
    let share = json!({ "ref": "/Team", "user": dana, "level": "write" });
    server.ok("/v1/share", key, &share);
    let invite = server.ok("/v1/invite", key, &json!({ "user": dana }));
    let theirs = common::let_in(&server.address, invite["code"].as_str().unwrap());
    let theirs = theirs["key"].as_str().unwrap();
    assert_eq!(
        server.act(theirs, "knock", None, json!({ "key": DANA })).0,
        200
    );
    let boxes = json!({ sam.as_str().unwrap(): "no use", dana.as_str().unwrap(): "no use" });
    let turn = json!({ "gen": 1, "seen": "p1", "boxes": boxes, "link": "none", "people": "none" });
    let (status, turned) = server.act(theirs, "turn", None, turn);
    assert_eq!(status, 200, "{turned}");
    assert_eq!(keys()["me"]["box"], "no use");
    let undone = server.ok("/v1/undo", key, &json!({ "changes": [turned["change"]] }));
    assert_eq!(undone["skipped"], json!([]), "{undone}");
    let after = keys();
    for what in ["gen", "people", "me", "links", "file"] {
        assert_eq!(after[what], before[what], "{what}");
    }

    // Whoever was let in still knows the key after that was taken back, and the
    // next app that saves something has to hear of it.
    let input = json!({ "user": dana, "key": DANA, "box": "for dana", "people": "p2", "seen": "p1", "gen": 1 });
    let (status, let_in) = server.act(key, "let_in", None, input);
    assert_eq!(status, 200, "{let_in}");
    server.ok("/v1/undo", key, &json!({ "changes": [let_in["change"]] }));
    let holders = keys()["holders"].as_array().unwrap().clone();
    let them = holders.iter().find(|one| one["user"] == dana).unwrap();
    assert_eq!((&them["gen"], &them["had"]), (&Value::Null, &json!(1)));
}
