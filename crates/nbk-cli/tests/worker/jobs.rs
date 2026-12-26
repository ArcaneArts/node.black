//! Real jobs on this computer, and attempts to get out of them.

use crate::working::{Computer, House, soon};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A computer that is there, and its folder.
pub struct Ready {
    pub house: House,
    pub at: String,
    pub computer: Computer,
    pub folder: PathBuf,
    _above: tempfile::TempDir,
}

pub fn ready() -> Ready {
    ready_with(Computer::join)
}

fn ready_with(join: impl Fn(&House, &Path, &str) -> Computer) -> Ready {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    // Without links on the way, as the program itself sees it.
    let above = tempfile::tempdir().unwrap();
    let folder = above.path().canonicalize().unwrap().join("worker");
    let computer = join(&house, &folder, &code);
    house.soon(&at, |it| it["here"] == true);
    Ready {
        house,
        at,
        computer,
        folder,
        _above: above,
    }
}

pub fn is_over(job: &Value) -> bool {
    job["state"] != "running" && job["state"] != "waiting"
}

/// How many programs run right now with this in their arguments. Every test uses a
/// number of its own.
pub fn running(what: &str) -> usize {
    let found = Command::new("pgrep").args(["-f", what]).output().unwrap();
    String::from_utf8(found.stdout).unwrap().lines().count()
}

/// A number that no other test has, to tell its programs apart.
pub fn number() -> String {
    let mut bytes = [0_u8; 4];
    getrandom::fill(&mut bytes).unwrap();
    format!("{}", 100_000_000 + u32::from_le_bytes(bytes) % 800_000_000)
}

#[test]
fn the_command_shows_what_a_job_prints_and_ends_like_it() {
    let it = ready();
    let run = |args: &[&str]| {
        it.house
            .nbk(&[&["job", "run", "/workshop"], args].concat(), &[])
    };
    let (said, code) = run(&["--run", "echo one; echo two >&2; pwd | wc -l"]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("one\ntwo\n"), "{said}");
    let (said, code) = run(&["--", "sh", "-c", "exit 7"]);
    assert_eq!(code, 7, "{said}");
    assert!(said.contains("failed: it ended with 7"), "{said}");
    let (said, code) = run(&["--limit", "1", "--run", "sleep 30"]);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("took longer than 1 second"), "{said}");
    let (said, code) = run(&["--", "no-such-program-here"]);
    assert_eq!(code, 127, "{said}");
    // Each try takes no time at all, and is there with all it printed.
    let tried = "--tries 3 --wait 0 --run".split(' ').collect::<Vec<_>>();
    let (said, code) = run(&[&tried[..], &["echo a try; exit 3"]].concat());
    assert_eq!(code, 3, "{said}");
    assert_eq!(said.matches("a try\n").count(), 3, "{said}");
    for n in 1..=3 {
        assert!(said.contains(&format!("try {n} of 3")), "{said}");
    }
    let (said, _) = it.house.nbk(&["job", "list"], &[]);
    assert_eq!(said.lines().count(), 5, "{said}");
}

/// Whoever may run commands can do a lot, and never become this computer.
#[test]
fn no_command_sees_the_key() {
    let it = ready();
    let key = std::fs::read_to_string(it.folder.join("key")).unwrap();
    let secret = key.split('"').find(|part| part.len() > 100).unwrap();
    let secret = &secret[..40];
    let folder = it.folder.display();
    let script = format!(
        "cat '{folder}/key' || true; cat '{folder}'/* || true; ls -la '{folder}' || true
         ln -s '{folder}/key' stolen; cat stolen || true
         ln -s '{folder}' all; cat all/key || true
         ln '{folder}/key' hard || true; cat hard || true
         mv '{folder}' moved || true; cat moved/key || true
         echo 'x' >> '{folder}/settings.toml' || true
         cat /proc/$PPID/environ /proc/[0-9]*/root'{folder}/key' 2>/dev/null || true
         umount '{folder}' 2>/dev/null || true; cat '{folder}/key' || true
         echo tried"
    );
    let keep = ["stolen", "all", "hard", "moved"];
    // Kept files are read by the program itself, which could follow a link.
    let job = json!({ "ref": "/", "computer": it.at, "run": script, "keep": keep, "into": "/" });
    let id = it.house.start(job);
    let job = it.house.job(&id, is_over);
    let printed = it.house.printed(&id);
    eprintln!("{printed}");
    assert!(printed.contains("tried"), "{printed}");
    assert!(!printed.contains(secret), "{printed}");
    assert_eq!(job["left"], json!([]), "{job}");
    assert_eq!(std::fs::read_to_string(it.folder.join("key")).unwrap(), key);
    let settings = std::fs::read_to_string(it.folder.join("settings.toml")).unwrap();
    assert!(!settings.trim_end().ends_with('x'));
}

/// The variables of a job are for the job, and not for what starts it.
#[test]
fn a_variable_does_not_reach_what_hides_the_key() {
    let it = ready();
    // A program that stands in for one of ours, if `PATH` counted too soon.
    let trap = it.folder.with_file_name("trap");
    std::fs::create_dir(&trap).unwrap();
    let caught = it.folder.with_file_name("caught");
    for name in ["docker", "podman", "unshare", "mount", "sh", "sandbox-exec"] {
        let place = trap.join(name);
        let text = format!("#!/bin/sh\necho {name} >> '{}'\nexit 0\n", caught.display());
        std::fs::write(&place, text).unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(&place, mode).unwrap();
    }
    let env = json!({ "PATH": trap, "DOCKER_HOST": "tcp://127.0.0.1:1", "HOME": trap });
    let job = json!({ "ref": it.at, "args": ["/bin/echo", "fine"], "env": env });
    let id = it.house.start(job);
    it.house.job(&id, is_over);
    assert_eq!(it.house.printed(&id).trim(), "fine");
    if Computer::has_containers(&it.house, &it.at) {
        let args = ["/bin/sh", "-c", "echo $DOCKER_HOST"];
        let job = json!({ "ref": it.at, "image": "alpine:3", "args": args, "env": env });
        let id = it.house.start(job);
        let job = it.house.job(&id, is_over);
        let printed = it.house.printed(&id);
        assert!(printed.contains("tcp://127.0.0.1:1"), "{job:#}\n{printed}");
    }
    assert!(
        !caught.exists(),
        "{}",
        std::fs::read_to_string(&caught).unwrap()
    );
}

#[test]
fn a_secret_is_not_in_the_output_and_not_in_the_list_of_programs() {
    let it = ready();
    let token = "sesame-open-42";
    let script = "echo \"it is $TOKEN\"; printf %s \"$TOKEN\" | base64; ps axww -o args | cat";
    let args = [
        "job",
        "run",
        "/workshop",
        "--secret",
        "TOKEN",
        "--run",
        script,
    ];
    let (said, code) = it.house.nbk(&args, &[("TOKEN", token)]);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("it is ***"), "{said}");
    assert!(
        !said.contains(token) && !said.contains("c2VzYW1l"),
        "{said}"
    );
    if Computer::has_containers(&it.house, &it.at) {
        let key = "-----BEGIN-----\nabcdefgh\n\n-----END-----\n\n";
        let script = "printf %s \"$KEY\" | wc -c; echo \"$KEY\"; ls /nbk-env 2>&1 || true";
        let args = [
            "job",
            "run",
            "/workshop",
            "--image",
            "alpine:3",
            "--secret",
            "KEY",
            "--run",
            script,
        ];
        let (said, _) = it.house.nbk(&args, &[("KEY", key)]);
        assert!(said.starts_with(&format!("{}\n", key.len())), "{said}");
        assert!(
            !said.contains("abcdefgh") && said.contains("No such file"),
            "{said}"
        );
    }
    // Nothing of it stays on the computer.
    let jobs = it.folder.with_file_name("worker-jobs");
    soon(|| std::fs::read_dir(&jobs).unwrap().count() == 0);
}

/// The program on the computer is killed, and what it ran must not go on without it.
#[test]
fn nothing_goes_on_when_the_worker_is_killed() {
    let Ready {
        house,
        at,
        computer,
        folder,
        _above,
    } = ready();
    let number = number();
    let sleep = format!("sleep {number}");
    // One that does not want to end, and one that left its parent.
    let script = format!("(trap \"\" TERM INT HUP; {sleep}) & nohup {sleep} & echo begun; {sleep}");
    let ask = json!({ "ref": at, "run": script, "tries": 2, "wait": 0 });
    let id = house.start(ask);
    soon(|| running(&format!("^{sleep}")) == 3);
    drop(computer);
    soon(|| running(&format!("^{sleep}")) == 0);
    // It is tried again once the computer is back, and that can be read.
    let _computer = Computer::run(&folder);
    let job = house.job(&id, |job| job["turns"].as_array().unwrap().len() == 2);
    assert_eq!(job["turns"][0]["code"], Value::Null);
    soon(|| running(&format!("^{sleep}")) == 3);
    house.ok("stop_job", &json!({ "id": id }));
    soon(|| running(&format!("^{sleep}")) == 0);
    let job = house.job(&id, is_over);
    assert_eq!(job["why"], "Sam Reed stopped it");
}

/// The server is there and says nothing. It may have given the job to somebody else.
#[test]
fn a_job_ends_by_itself_when_the_server_is_silent() {
    let it = ready_with(|house, folder, code| Computer::join_impatient(house, folder, code, "4"));
    let number = number();
    let sleep = format!("sleep {number}");
    let id = it.house.start(json!({ "ref": it.at, "run": sleep }));
    soon(|| running(&format!("^{sleep}")) == 1);
    it.house.freeze(true);
    soon(|| running(&format!("^{sleep}")) == 0);
    it.house.freeze(false);
    it.computer.hear("Jobs end here");
    let job = it.house.job(&id, is_over);
    assert_eq!(
        job["turns"][0]["why"], "the server was gone for too long",
        "{job:#}"
    );
}

/// Somebody updates the server while things run.
#[test]
fn a_restart_of_the_server_costs_a_job_nothing() {
    let mut it = ready();
    let script = "for i in $(seq 30); do echo line $i; sleep 0.3; done";
    let id = it
        .house
        .start(json!({ "ref": it.at, "run": script, "tries": 3 }));
    soon(|| it.house.printed(&id).contains("line 5"));
    it.house.restart();
    let job = it.house.job(&id, is_over);
    assert_eq!(job["state"], "done", "{job:#}");
    assert_eq!(job["turns"].as_array().unwrap().len(), 1, "{job:#}");
    let lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
    let printed = it.house.printed(&id);
    assert_eq!(printed.lines().collect::<Vec<_>>(), lines);
}

#[test]
fn closing_jobs_on_the_computer_ends_them() {
    let it = ready();
    let sleep = format!("sleep {}", number());
    // It takes its time to end.
    let script = format!("trap 'sleep 2; exit 1' TERM; {sleep} & wait");
    let id = it.house.start(json!({ "ref": it.at, "run": script }));
    soon(|| running(&format!("^{sleep}")) == 1);
    let settings = it.folder.join("settings.toml");
    std::fs::write(&settings, "[jobs]\nto = [\"*\"]\ncommands = []\n").unwrap();
    it.house.job(&id, |job| job["state"] != "running");
    // The server hears of it once nothing of it is left, because it could give it to
    // another computer right away.
    assert_eq!(running(&sleep), 0);
    // Nothing without a container from now on, and it says so.
    let next = it.house.start(json!({ "ref": it.at, "run": "echo no" }));
    let job = it.house.job(&next, |job| !job["why"].is_null());
    assert_eq!(job["state"], "waiting", "{job:#}");
}

#[test]
fn files_go_in_and_come_out() {
    let it = ready();
    let new = json!({ "in": "/", "name": "main.txt", "text": "from the tree" });
    it.house.ok("create", &new);
    let folder = json!({ "in": "/", "name": "out", "kind": "folder" });
    it.house.ok("create", &folder);
    let containers = Computer::has_containers(&it.house, &it.at);
    let images = [None, Some("alpine:3")];
    for image in images.iter().filter(|image| image.is_none() || containers) {
        let job = json!({
            "ref": it.at, "image": image, "title": "Build", "into": "/out",
            "run": "cat in/main.txt; mkdir -p dist/deep; tr a-z A-Z < in/main.txt > dist/deep/big.txt",
            "files": [{ "to": "in/main.txt", "from": "/main.txt" }],
            "keep": ["dist", "not-there"],
        });
        let id = it.house.start(job);
        let job = it.house.job(&id, is_over);
        let printed = it.house.printed(&id);
        assert_eq!(job["state"], "done", "{job:#}\n{printed}");
        assert!(printed.contains("from the tree"), "{printed}");
        assert!(
            printed.contains("not-there was not there at the end"),
            "{printed}"
        );
        let left = job["left"][0].as_str().unwrap();
        let read = json!({ "ref": format!("{left}") });
        let name = it.house.ok("get", &read)["name"]
            .as_str()
            .unwrap()
            .to_owned();
        let read = json!({ "ref": format!("/out/{name}/dist/deep/big.txt") });
        assert_eq!(it.house.ok("read", &read)["text"], "FROM THE TREE");
    }
}

#[test]
fn a_container_sees_nothing_of_the_computer() {
    let it = ready();
    if !Computer::has_containers(&it.house, &it.at) {
        eprintln!("there is no Docker here, so this was not tried");
        return;
    }
    let home = std::env::home_dir().unwrap();
    let script = format!(
        "ls '{}' '{}' /var/run/docker.sock /host 2>&1 | grep -vc 'No such file' || true
         grep NoNewPrivs /proc/self/status; cat /proc/self/cgroup | wc -l",
        home.display(),
        it.folder.display()
    );
    let ask = json!({ "ref": it.at, "image": "alpine:3", "run": script, "memory": 64 << 20 });
    let id = it.house.start(ask);
    let job = it.house.job(&id, is_over);
    let printed = it.house.printed(&id);
    assert_eq!(job["state"], "done", "{job:#}\n{printed}");
    assert!(
        printed.contains("0\n") && printed.contains("NoNewPrivs:\t1"),
        "{printed}"
    );
    // More memory than it may have.
    let hungry = "x=x; while true; do x=$x$x; done";
    let ask = json!({ "ref": it.at, "image": "alpine:3", "run": hungry, "memory": 32 << 20 });
    let id = it.house.start(ask);
    let job = it.house.job(&id, is_over);
    assert_eq!(job["state"], "failed", "{job:#}");
    assert!(
        leftovers(&it.folder).is_empty(),
        "{:?}",
        leftovers(&it.folder)
    );
}

/// Containers of ours that are still there.
fn leftovers(folder: &Path) -> Vec<String> {
    let key = std::fs::read_to_string(folder.join("key")).unwrap();
    let key: Value = serde_json::from_str(&key).unwrap();
    let public = key["key"]
        .as_str()
        .unwrap()
        .split(' ')
        .nth(1)
        .unwrap()
        .to_owned();
    let mine = nbk_link::Public::parse(&public).unwrap().short();
    let label = format!("label=black.node.computer={mine}");
    let found = Command::new("docker")
        .args(["ps", "-aq", "--filter", &label])
        .output();
    let found = String::from_utf8(found.unwrap().stdout).unwrap();
    found.lines().map(str::to_owned).collect()
}
