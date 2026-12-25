//! Cloning and pushing with the Git that is installed.

use crate::{Person, Server, person, start};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Git without the settings of whoever runs the tests. Above all without
/// whatever keeps their passwords.
fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(folder)
        .stdin(Stdio::null())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true")
        .env("LC_ALL", "C");
    for who in ["AUTHOR", "COMMITTER"] {
        git.env(format!("GIT_{who}_NAME"), "Dana");
        git.env(format!("GIT_{who}_EMAIL"), "dana@tidewater.example");
    }
    git
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&[&out.stdout[..], &out.stderr].concat()).into_owned()
}

/// Runs Git, which has to work.
#[track_caller]
fn ok(folder: &Path, args: &[&str]) -> String {
    let out = git(folder).args(args).output().expect("Git is installed");
    assert!(out.status.success(), "git {args:?}: {}", said(&out));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Runs Git, which must not work, and gives what it said.
#[track_caller]
fn no(folder: &Path, args: &[&str]) -> String {
    let out = git(folder).args(args).output().expect("Git is installed");
    assert!(!out.status.success(), "git {args:?}: {}", said(&out));
    said(&out)
}

/// The address of a repository for one person, with their key in it.
fn at(who: &Person, repository: &str) -> String {
    let host = who.address.strip_prefix("http://").unwrap();
    format!(
        "http://{}:{}@{host}/git{repository}.git",
        who.handle, who.key
    )
}

#[track_caller]
fn commit(work: &Path, file: &str, text: impl AsRef<[u8]>) -> String {
    std::fs::write(work.join(file), text).unwrap();
    ok(work, &["add", "."]);
    ok(work, &["commit", "--quiet", "-m", file]);
    ok(work, &["rev-parse", "HEAD"])
}

fn main_of(folder: &Path, address: &str) -> String {
    let all = ok(folder, &["ls-remote", address, "refs/heads/main"]);
    all.split_whitespace().next().unwrap_or_default().to_owned()
}

/// Sam's repository `/booking/boathouse` with one file, a copy of it to work
/// in, and its ref.
fn boathouse(server: &Server, sam: &Person) -> (PathBuf, String) {
    sam.make("/", "booking", "folder");
    let node = sam.make("/booking", "boathouse", "repository");
    let git = sam.app("Git on a laptop", "write");
    let folder = server.folder.path();
    ok(
        folder,
        &["clone", "--quiet", &at(&git, "/booking/boathouse"), "sam"],
    );
    let work = folder.join("sam");
    ok(&work, &["checkout", "--quiet", "-B", "main"]);
    commit(&work, "tides.txt", "High water at six\n");
    ok(&work, &["push", "--quiet", "origin", "main"]);
    (work, node)
}

#[test]
fn a_repository_is_cloned_and_pushed_to() {
    let (server, sam) = start();
    let folder = server.folder.path();
    let (work, node) = boathouse(&server, &sam);

    // What was pushed is in the app at once.
    let list = sam.ok("list", json!({ "ref": "/booking/boathouse/main" }));
    assert_eq!(list["items"][0]["name"], "tides.txt", "{list}");

    // Dana can read. What they push is refused, in words, and changes nothing.
    let dana = person(&sam, "Dana");
    let share = |level| json!({ "ref": node, "user": dana.id, "level": level });
    sam.ok("share", share("read"));
    let git = dana.app("Git", "write");
    let theirs = at(&git, "/booking/boathouse");
    ok(folder, &["clone", "--quiet", &theirs, "dana"]);
    let copy = folder.join("dana");
    let text = std::fs::read_to_string(copy.join("tides.txt")).unwrap();
    assert_eq!(text, "High water at six\n");
    let before = main_of(folder, &theirs);
    let new = commit(&copy, "boats.txt", "Four\n");
    let refused = no(&copy, &["push", "origin", "main"]);
    assert!(refused.contains("remote: no access"), "{refused}");
    assert_eq!(main_of(folder, &theirs), before);

    // With Write it works, but not with a key that only reads.
    sam.ok("share", share("write"));
    let reads = at(&dana.app("A robot", "read"), "/booking/boathouse");
    let refused = no(&copy, &["push", &reads, "main"]);
    assert!(refused.contains("remote: no access"), "{refused}");
    ok(&copy, &["push", "--quiet", "origin", "main"]);
    ok(&work, &["pull", "--quiet", "origin", "main"]);
    assert_eq!(ok(&work, &["rev-parse", "HEAD"]), new);

    // Somebody who can open nothing here cannot tell what there is.
    let lee = person(&sam, "Lee").app("Git", "write");
    let one = no(folder, &["ls-remote", &at(&lee, "/booking/boathouse")]);
    let other = no(folder, &["ls-remote", &at(&lee, "/booking/nothing")]);
    assert!(
        one.contains("remote: a repository that you can open was not found"),
        "{one}"
    );
    assert_eq!(one, other.replace("nothing", "boathouse"));
    // Nor what is below a repository, also not somebody who can open that.
    let below = no(folder, &["ls-remote", &at(&git, "/booking/boathouse/main")]);
    assert!(
        below.contains("a repository that you can open was not found"),
        "{below}"
    );

    // With another name the old address leads nowhere. The one with the ID does
    // not mind.
    let by_id = at(&git, &format!("/{node}"));
    ok(&copy, &["remote", "add", "id", &by_id]);
    ok(&copy, &["fetch", "--quiet", "id"]);
    sam.ok("move", json!({ "ref": node, "name": "harbor house" }));
    no(&copy, &["fetch", "origin"]);
    let newest = commit(&copy, "ropes.txt", "Twelve\n");
    ok(&copy, &["push", "--quiet", "id", "main"]);
    let renamed = at(&git, "/booking/harbor%20house");
    assert_eq!(main_of(folder, &renamed), newest);
}

#[test]
fn only_a_key_that_works_lets_git_in() {
    let (server, sam) = start();
    let folder = server.folder.path();
    boathouse(&server, &sam);
    let there = "/booking/boathouse";

    let password = Person {
        key: "a%20long%20sentence".into(),
        ..sam.clone()
    };
    let refused = no(folder, &["ls-remote", &at(&password, there)]);
    assert!(
        refused.contains("Your own password does not work here"),
        "{refused}"
    );
    assert!(refused.contains("Authentication failed"), "{refused}");
    let nobody = format!("{}/git{there}.git", server.address);
    no(folder, &["ls-remote", &nobody]);

    // Cutting it off counts from the next request on.
    let git = sam.app("Git on an old laptop", "write");
    ok(folder, &["ls-remote", &at(&git, there)]);
    let all = sam.ok("connections", json!({}));
    let mut all = all.as_array().unwrap().iter();
    let old = all
        .find(|one| one["name"] == "Git on an old laptop")
        .unwrap();
    sam.ok("set_connection", json!({ "id": old["id"], "on": false }));
    let refused = no(folder, &["ls-remote", &at(&git, there)]);
    assert!(refused.contains("somebody cut this key off"), "{refused}");
}

/// An AI on Sam's account has a key like any app, and never more than it was
/// given. What it does says that it was the AI.
#[test]
fn an_ai_comes_in_with_its_limits_and_by_its_name() {
    let (server, sam) = start();
    let folder = server.folder.path();
    let (work, node) = boathouse(&server, &sam);
    let ai = |name: &str, more: Value| {
        let mut new = json!({ "name": name, "kind": "ai" });
        let more = more.as_object().unwrap().clone();
        new.as_object_mut().unwrap().extend(more);
        at(&sam.connect(new), "/booking/boathouse")
    };
    let looks = ai("Claude, reading", json!({ "level": "read" }));
    let writes = ai("Claude, writing", json!({ "level": "write" }));
    let elsewhere = sam.make("/", "legal", "folder");
    let elsewhere = json!({ "level": "write", "only": [elsewhere] });
    let elsewhere = ai("Claude, elsewhere", elsewhere);

    let newest = commit(&work, "boats.txt", "Four\n");
    no(folder, &["ls-remote", &elsewhere]);
    ok(folder, &["ls-remote", &looks]);
    let refused = no(&work, &["push", &looks, "main"]);
    assert!(refused.contains("remote: no access"), "{refused}");
    ok(&work, &["push", "--quiet", &writes, "main"]);
    assert_eq!(main_of(folder, &looks), newest);

    let history = sam.ok("history", json!({ "ref": node }));
    let who = &history["items"][0]["who"];
    assert_eq!(who["user"]["name"], "Sam Reed", "{history}");
    assert_eq!(who["through"]["name"], "Claude, writing", "{history}");
}

/// Bytes that do not get smaller, always the same for the same seed.
fn noise(mut seed: u64, bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes + 8);
    while out.len() < bytes {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        out.extend_from_slice(&seed.to_le_bytes());
    }
    out.truncate(bytes);
    out
}

/// How much memory a process has right now, in bytes.
fn memory(process: u32) -> u64 {
    let process = process.to_string();
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &process])
        .output();
    let out = said(&out.expect("ps is there"));
    out.trim().parse::<u64>().expect("a number") * 1024
}

/// Does something, and gives the most memory the server had meanwhile.
fn watched(server: &Server, work: impl FnOnce() + Send) -> u64 {
    std::thread::scope(|threads| {
        let work = threads.spawn(work);
        let mut most = 0;
        while !work.is_finished() {
            most = most.max(memory(server.child.id()));
            std::thread::sleep(Duration::from_millis(50));
        }
        work.join().unwrap();
        most
    })
}

/// A bad line to the server: after this many bytes in one direction, it breaks.
fn breaks(server: &Server, up: u64, down: u64) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let to = server.address.rsplit(':').next().unwrap().parse().unwrap();
    let left = Arc::new([AtomicU64::new(up), AtomicU64::new(down)]);
    std::thread::spawn(move || {
        for here in listener.incoming().flatten() {
            let there = TcpStream::connect(("127.0.0.1", to)).unwrap();
            for way in [0, 1] {
                let (here, there) = (here.try_clone().unwrap(), there.try_clone().unwrap());
                let left = left.clone();
                std::thread::spawn(move || {
                    let (mut from, mut into) = match way {
                        0 => (here, there),
                        _ => (there, here),
                    };
                    let mut piece = [0; 16 << 10];
                    while let Ok(read @ 1..) = from.read(&mut piece) {
                        let left = &left[way];
                        if left.load(Ordering::SeqCst) < read as u64 {
                            let _ = from.shutdown(Shutdown::Both);
                            let _ = into.shutdown(Shutdown::Both);
                            return;
                        }
                        left.fetch_sub(read as u64, Ordering::SeqCst);
                        if into.write_all(&piece[..read]).is_err() {
                            return;
                        }
                    }
                    let _ = into.shutdown(Shutdown::Write);
                });
            }
        }
    });
    port
}

#[test]
fn a_large_repository_is_never_held_in_memory_and_can_be_cut_off() {
    const LARGE: usize = 200 << 20;
    let (server, sam) = start();
    let folder = server.folder.path();
    let (work, _) = boathouse(&server, &sam);
    // Packing noise takes long and gains nothing.
    ok(&work, &["config", "core.compression", "0"]);
    ok(&work, &["config", "core.bigFileThreshold", "1m"]);
    let small = main_of(&work, "origin");
    let film = commit(&work, "film.mov", noise(1, LARGE));
    let address = ok(&work, &["remote", "get-url", "origin"]);
    let port = server.address.rsplit(':').next().unwrap();
    let through = |bad: u16| address.replace(&format!(":{port}/"), &format!(":{bad}/"));

    // Broken off halfway, nothing of it is there.
    let bad = through(breaks(&server, 50 << 20, u64::MAX));
    no(&work, &["push", &bad, "main"]);
    assert_eq!(main_of(&work, "origin"), small);

    let before = memory(server.child.id());
    let most = watched(&server, || {
        ok(&work, &["push", "--quiet", "origin", "main"]);
    });
    assert_eq!(main_of(&work, "origin"), film);
    let room = 80 << 20;
    assert!(most < before + room, "pushing took {before} to {most}");

    let bad = through(breaks(&server, u64::MAX, 50 << 20));
    no(folder, &["clone", "--quiet", &bad, "half"]);
    let most = watched(&server, || {
        ok(folder, &["clone", "--quiet", &address, "whole"]);
    });
    assert!(most < before + room, "cloning took {before} to {most}");
    let got = std::fs::read(folder.join("whole/film.mov")).unwrap();
    assert!(got == noise(1, LARGE), "the film is another one");
}
