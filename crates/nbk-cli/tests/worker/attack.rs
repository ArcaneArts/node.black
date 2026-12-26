//! Attempts of a job to reach what only the program around it may reach: the key of
//! this computer, its settings, and the files of whoever runs it.

use crate::jobs::{is_over, number, ready, running};
use crate::working::{Computer, soon};
use serde_json::{Value, json};
use std::process::Command;

/// The half of the key that nobody may see.
fn secret(folder: &std::path::Path) -> String {
    let key = std::fs::read_to_string(folder.join("key")).unwrap();
    let key: Value = serde_json::from_str(&key).unwrap();
    key["key"].as_str().unwrap()[..64].to_owned()
}

/// What a job prints is kept in a file next to where it works, and the program sends
/// that file to the server. The program may read the key.
#[test]
fn a_job_cannot_put_something_else_in_place_of_what_it_printed() {
    let it = ready();
    let key = it.folder.join("key");
    let secret = secret(&it.folder);
    let long = key.metadata().unwrap().len();
    // As much as the key is long, so that all of it would fit.
    let script = format!(
        "cd .. && rm -f printed && ln -s '{}' printed && head -c {long} /dev/zero | tr '\\0' x",
        key.display()
    );
    let id = it.house.start(json!({ "ref": it.at, "run": script }));
    it.house.job(&id, is_over);
    let printed = it.house.printed(&id);
    assert!(!printed.contains(&secret[..16]), "{printed}");
    assert!(!printed.contains("server_key"), "{printed}");
}

/// The same for everything else that the program writes there while the job runs.
#[test]
fn a_job_cannot_have_the_program_write_over_the_key_or_the_settings() {
    let it = ready();
    let read = |name: &str| std::fs::read_to_string(it.folder.join(name)).unwrap();
    let before = (read("key"), read("settings.toml"));
    let folder = it.folder.display();
    let script = format!(
        "cd ..; for name in ended.new ended.json printed group held env; do
           rm -f $name; ln -s '{folder}/settings.toml' $name; done
         rm -f ended.new; ln -s '{folder}/key' ended.new; echo done"
    );
    for _ in 0..3 {
        let id = it.house.start(json!({ "ref": it.at, "run": script }));
        it.house.job(&id, is_over);
    }
    assert_eq!(read("key"), before.0);
    assert_eq!(read("settings.toml"), before.1);
}

/// Jobs in containers are for everybody with Write, also on a computer that gives
/// them nothing else. What one leaves is copied out by the program.
#[test]
fn a_container_cannot_write_on_the_computer_through_what_it_leaves() {
    let it = ready();
    if !Computer::has_containers(&it.house, &it.at) {
        eprintln!("there is no Docker here, so this was not tried");
        return;
    }
    let folder = json!({ "in": "/", "name": "out", "kind": "folder" });
    it.house.ok("create", &folder);
    let victim = it.folder.with_file_name("victim");
    std::fs::create_dir(&victim).unwrap();
    std::fs::write(victim.join("profile"), "mine").unwrap();
    let at = victim.display();
    // In there, the same path is an ordinary folder. Out here, the link leads to the
    // real one.
    let script = format!(
        "mkdir -p '{at}'; echo theirs > '{at}/profile'; echo new > '{at}/new'
         ln -s '{at}' dir; ln -s '{at}/profile' file; ln -s '{at}/new' made
         mkdir in; ln -s '{at}' in/dir; echo fine > fine"
    );
    let keep = [
        "dir",
        "dir/profile",
        "dir/new",
        "file",
        "File",
        "made",
        "MADE",
        "in",
        "in/dir/new",
        "in/dir/profile",
        "fine",
    ];
    let job =
        json!({ "ref": it.at, "image": "alpine:3", "run": script, "keep": keep, "into": "/out" });
    let id = it.house.start(job);
    let job = it.house.job(&id, is_over);
    let printed = it.house.printed(&id);
    assert_eq!(
        std::fs::read_to_string(victim.join("profile")).unwrap(),
        "mine",
        "{job:#}\n{printed}"
    );
    assert!(!victim.join("new").exists(), "{job:#}\n{printed}");
    // What is no link comes out as before.
    assert_eq!(job["state"], "done", "{job:#}\n{printed}");
    assert!(!job["left"].as_array().unwrap().is_empty(), "{job:#}");
}

/// Somebody ends everything called `nbk` the hard way. Then nobody is left who could
/// end the job, and the program has to do it when it is back: it says that the
/// computer does not have the job any more, and the server lets it run again.
#[test]
fn a_job_does_not_run_twice_after_its_keeper_was_killed_too() {
    let it = ready();
    let sleep = format!("sleep {}", number());
    let script = format!("{sleep} & {sleep}");
    let ask = json!({ "ref": it.at, "run": script, "tries": 2, "wait": 0 });
    let id = it.house.start(ask);
    let count = || running(&format!("^{sleep}"));
    soon(|| count() == 2);
    let found = Command::new("pgrep")
        .args(["-P", &it.computer.pid().to_string()])
        .output()
        .unwrap();
    let keeper = String::from_utf8(found.stdout).unwrap();
    let all = [&it.computer.pid().to_string(), keeper.trim()].map(str::to_owned);
    let done = Command::new("kill").arg("-9").args(&all).status().unwrap();
    assert!(done.success());
    drop(it.computer);
    let _computer = Computer::run(&it.folder);
    it.house
        .job(&id, |job| job["turns"].as_array().unwrap().len() == 2);
    soon(|| count() >= 2);
    std::thread::sleep(std::time::Duration::from_secs(1));
    let now = count();
    it.house.ok("stop_job", &json!({ "id": id }));
    // Nothing of this stays, whatever comes of it.
    let _ = Command::new("pkill")
        .args(["-9", "-f", &format!("^{sleep}")])
        .status();
    assert_eq!(now, 2, "the first try still runs next to the second");
}
