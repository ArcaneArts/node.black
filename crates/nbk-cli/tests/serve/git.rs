//! The real `git` against the real program, over the real `ssh`. HTTP is in
//! `tests/protocols`.

use super::Server;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Somebody's computer: a folder for their keys and their work.
pub struct Computer {
    folder: tempfile::TempDir,
    /// Where the server listens, such as `ssh://git@localhost:4748`.
    pub server: String,
}

pub fn said(output: &Output) -> String {
    let both = [&output.stdout[..], &output.stderr[..]].concat();
    String::from_utf8_lossy(&both).into_owned()
}

#[track_caller]
pub fn fine(output: Output) -> String {
    assert!(output.status.success(), "{}", said(&output));
    said(&output)
}

#[track_caller]
pub fn refused(output: Output, why: &str) {
    let said = said(&output);
    assert!(!output.status.success() && said.contains(why), "{said}");
}

impl Computer {
    pub fn new(server: &mut Server) -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            server: where_ssh_is(server),
        }
    }

    pub fn at(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Makes a key, and gives the public half.
    pub fn key(&self, name: &str, args: &[&str]) -> String {
        let mut make = Command::new("ssh-keygen");
        make.args(["-q", "-N", "", "-C", "Sam at home"]).args(args);
        fine(make.arg("-f").arg(self.at(name)).output().unwrap());
        std::fs::read_to_string(self.at(&format!("{name}.pub"))).unwrap()
    }

    /// Nothing from this computer's own settings, keys or agent. The name stays
    /// the same when the server comes back on another port.
    pub fn options(&self, key: &str) -> Vec<String> {
        let known = self.at("known_hosts").display().to_string();
        let mut all = vec!["-F".into(), "/dev/null".into()];
        all.extend(["-i".into(), self.at(key).display().to_string()]);
        for option in [
            "IdentitiesOnly=yes",
            "IdentityAgent=none",
            "BatchMode=yes",
            "StrictHostKeyChecking=accept-new",
            "HostKeyAlias=node.black",
            "ConnectTimeout=60",
            &format!("UserKnownHostsFile={known}"),
        ] {
            all.extend(["-o".into(), option.into()]);
        }
        all
    }

    /// `ssh`, with options and then a command.
    pub fn ssh_with(&self, key: &str, options: &[&str], command: &[&str]) -> Output {
        let mut ssh = Command::new("ssh");
        ssh.args(self.options(key)).args(options);
        ssh.arg(&self.server).args(command);
        // One that stays open would keep these open as well.
        let (out, err) = (self.at("out"), self.at("err"));
        let to = |path: &Path| std::fs::File::create(path).unwrap();
        ssh.stdin(Stdio::null()).stdout(to(&out)).stderr(to(&err));
        let status = ssh.status().unwrap();
        let (stdout, stderr) = (std::fs::read(out).unwrap(), std::fs::read(err).unwrap());
        Output {
            status,
            stdout,
            stderr,
        }
    }

    pub fn git(&self, key: &str, at: &Path, args: &[&str]) -> Output {
        let ssh = format!("ssh {}", self.options(key).join(" "));
        let mut git = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                git.env_remove(name);
            }
        }
        git.current_dir(at).args(args).stdin(Stdio::null());
        git.env("GIT_SSH_COMMAND", ssh)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        for who in ["AUTHOR", "COMMITTER"] {
            git.env(format!("GIT_{who}_NAME"), "Sam Reed");
            git.env(format!("GIT_{who}_EMAIL"), "sam@example.org");
        }
        git.output().unwrap()
    }

    pub fn clone(&self, key: &str, path: &str, name: &str) -> Output {
        let from = format!("{}{path}", self.server);
        self.git(key, self.folder.path(), &["clone", "-q", &from, name])
    }

    /// Changes a file in a clone.
    fn commit(&self, name: &str, text: &[u8]) -> String {
        let at = self.at(name);
        std::fs::write(at.join("file"), text).unwrap();
        fine(self.git("", &at, &["add", "."]));
        fine(self.git("", &at, &["commit", "-q", "-m", "mine"]));
        let id = fine(self.git("", &at, &["rev-parse", "HEAD"]));
        id.trim().to_owned()
    }
}

pub fn serving(folder: &Path) -> Server {
    Server::start_with(folder, &["--listen-ssh", "127.0.0.1:0"])
}

fn where_ssh_is(server: &mut Server) -> String {
    let start = "Git over SSH is at ";
    server.hear(start)[start.len()..].to_owned()
}

pub fn add(server: &Server, key: &str, public: &str, more: Value) -> Value {
    let mut ask = json!({ "public_key": public, "level": "admin" });
    let more = more.as_object().unwrap().clone();
    ask.as_object_mut().unwrap().extend(more);
    server.ok("/v1/add_ssh_key", key, ask)
}

pub fn make(server: &Server, key: &str, name: &str) {
    let input = json!({ "readme": true });
    let new = json!({ "in": "/", "name": name, "kind": "repository", "input": input });
    server.ok("/v1/create", key, new);
}

pub fn main_of(server: &Server, key: &str) -> String {
    let query = json!({ "ref": "/code", "query": { "kind": "tip", "limit": 9 } });
    let tips = server.ok("/v1/query", key, query);
    tips["items"][0]["fields"]["commit"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn cloning_and_pushing_with_every_kind_of_key() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    for (name, args) in [
        ("ed25519", &["-t", "ed25519"][..]),
        ("ecdsa", &["-t", "ecdsa", "-b", "384"]),
        ("rsa", &["-t", "rsa", "-b", "3072"]),
    ] {
        let public = mine.key(name, args);
        let at = &format!("with-{name}");
        refused(
            mine.clone(name, "/code", at),
            "Permission denied (publickey)",
        );
        let added = add(&server, &sam, &public, json!({}));
        assert_eq!(
            (&added["name"], &added["on"]),
            (&json!("Sam at home"), &json!(true))
        );
        let mut show = Command::new("ssh-keygen");
        show.arg("-l").arg("-f").arg(mine.at(name));
        let shown = fine(show.output().unwrap());
        assert!(
            shown.contains(added["fingerprint"].as_str().unwrap()),
            "{shown}"
        );

        fine(mine.clone(name, "/code.git", at));
        // More than fits in any buffer on the way.
        let much: Vec<u8> = (0..3_000_000_u32)
            .flat_map(|n| (n ^ (n * 31)).to_le_bytes())
            .collect();
        let id = mine.commit(at, &[name.as_bytes(), &much].concat());
        fine(mine.git(name, &mine.at(at), &["push", "-q", "origin", "main"]));
        assert_eq!(main_of(&server, &sam), id, "right when Git is done");
    }
    let history = server.ok("/v1/history", &sam, json!({ "ref": "/code" }));
    let who = &history["items"][0]["who"];
    assert_eq!(who["user"]["name"], "Sam Reed");
    assert_eq!(who["through"]["name"], "Sam at home");
    // One that is old, and one that is no secret from anybody.
    let public = mine.key("short", &["-t", "rsa", "-b", "1024"]);
    let ask = json!({ "public_key": public, "level": "read" });
    assert_eq!(server.post("/v1/add_ssh_key", &sam, &ask).0, 400);
    let fingerprint = add(
        &server,
        &sam,
        &mine.key("one", &["-t", "ed25519"]),
        json!({}),
    );
    let fingerprint = fingerprint["fingerprint"].as_str().unwrap();
    let (status, _) = server.post("/v1/me", fingerprint, &json!({}));
    assert_eq!(status, 401, "the public half lets nobody in");
}

#[test]
fn a_key_has_limits_and_can_be_cut_off() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    for name in ["code", "closed"] {
        make(&server, &sam, name);
    }
    let public = mine.key("key", &["-t", "ed25519"]);
    let limits = json!({ "level": "read", "only": ["/code"], "name": "The build" });
    let added = add(&server, &sam, &public, limits);
    let twice = json!({ "public_key": public, "level": "read" });
    assert_eq!(server.post("/v1/add_ssh_key", &sam, &twice).0, 400);

    fine(mine.clone("key", "/code", "code"));
    mine.commit("code", b"mine");
    let push = ["push", "-q", "origin", "main"];
    refused(
        mine.git("key", &mine.at("code"), &push),
        "you can read /code, but not change it",
    );
    // Whether it is there is not told.
    for path in ["/closed", "/nothing", "/node:nothing"] {
        let why = format!("there is no repository at {path}, or you cannot open it");
        refused(mine.clone("key", path, "other"), &why);
    }
    // Nothing else can be done with it.
    refused(
        mine.ssh_with("key", &["-T"], &[]),
        "this key works, for Sam Reed. There is no shell here",
    );
    refused(
        mine.ssh_with("key", &["-T"], &["sh"]),
        "there is no such command here",
    );
    refused(
        mine.ssh_with("key", &["-s"], &["sftp"]),
        "subsystem request failed",
    );
    refused(
        mine.ssh_with("key", &["-W", "127.0.0.1:22"], &[]),
        "administratively prohibited",
    );

    // One connection that stays open, for several commands.
    let socket = mine.at("s").display().to_string();
    let open = ["-T", "-o", "ControlMaster=auto", "-o", "ControlPersist=60"];
    let open: Vec<&str> = open.into_iter().chain(["-S", &socket]).collect();
    let over = |command: &str| mine.ssh_with("key", &open, &[command]);
    refused(
        over("git-upload-pack '/nothing'"),
        "there is no repository at /nothing",
    );

    let off = json!({ "id": added["id"], "on": false });
    server.ok("/v1/set_connection", &sam, off);
    // It counts for the next command, and not only for the next connection.
    refused(
        over("git-upload-pack '/code'"),
        "this key does not work anymore",
    );
    refused(
        mine.git("key", &mine.at("code"), &["fetch"]),
        "Permission denied (publickey)",
    );
    // Now it is free for another account, or for this one.
    add(&server, &sam, &public, json!({}));
    fine(mine.git("key", &mine.at("code"), &push));
}

#[test]
fn the_server_is_known_again_after_it_was_killed() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mut mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    add(
        &server,
        &sam,
        &mine.key("key", &["-t", "ed25519"]),
        json!({}),
    );
    fine(mine.clone("key", "/code", "code"));
    drop(server);
    let mut server = serving(folder.path());
    mine.server = where_ssh_is(&mut server);
    let at = mine.at("code");
    let to = format!("{}/code", mine.server);
    fine(mine.git("key", &at, &["fetch", "-q", &to]));
    // Another one with the same name is not taken for it.
    let other = tempfile::tempdir().unwrap();
    let mut other = serving(other.path());
    mine.server = where_ssh_is(&mut other);
    refused(
        mine.ssh_with("key", &["-T"], &[]),
        "Host key verification failed",
    );
}

/// Nobody can guess a key, but the public half of everybody's is on the web. So
/// trying them all to find out who has an account here has to be slow.
#[test]
fn trying_the_keys_of_others_gets_slow() {
    let folder = tempfile::tempdir().unwrap();
    let mut server = serving(folder.path());
    let mine = Computer::new(&mut server);
    let sam = server.let_sam_in();
    make(&server, &sam, "code");
    add(
        &server,
        &sam,
        &mine.key("key", &["-t", "ed25519"]),
        json!({}),
    );
    mine.key("other", &["-t", "ed25519"]);
    let mut last = String::new();
    for _ in 0..40 {
        last = said(&mine.ssh_with("other", &["-T"], &[]));
        if !last.contains("Permission denied") {
            break;
        }
    }
    assert!(
        !last.contains("Permission denied"),
        "it never got slow: {last}"
    );
    // Whoever has a key that works does not notice.
    fine(mine.clone("key", "/code", "code"));
}

/// The demo may run beside it, or another server.
#[test]
fn it_goes_on_without_ssh_if_the_port_is_taken() {
    // Whether this works or not, somebody has it.
    let _taken = std::net::TcpListener::bind("127.0.0.1:4722");
    let folder = tempfile::tempdir().unwrap();
    let mut server = Server::start_with(folder.path(), &[]);
    server.let_sam_in();
    let mut err = server.child.stderr.take().unwrap();
    let _ = server.child.kill();
    let mut why = String::new();
    std::io::Read::read_to_string(&mut err, &mut why).unwrap();
    assert!(why.contains("It goes on without SSH"), "{why}");
}
