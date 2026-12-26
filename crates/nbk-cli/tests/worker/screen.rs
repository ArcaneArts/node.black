//! The screen of a real computer in a program of its own, with one that is made up in
//! it, so that nobody's is seen.

use crate::working::{Computer, House, soon};
use serde_json::{Value, json};
use std::process::Command;

/// The programs that show a screen for this worker.
fn showing(worker: u32) -> Vec<u32> {
    let all = Command::new("ps")
        .args(["-axo", "pid=,ppid=,args="])
        .output();
    let all = String::from_utf8_lossy(&all.unwrap().stdout).into_owned();
    let mut out = Vec::new();
    for line in all.lines().filter(|line| line.ends_with(" worker-screen")) {
        let mut words = line
            .split_whitespace()
            .map(|word| word.parse().unwrap_or(0));
        if let (Some(pid), Some(parent)) = (words.next(), words.next())
            && parent == worker
        {
            out.push(pid);
        }
    }
    out
}

fn kill(pid: u32) {
    let done = Command::new("kill").args(["-9", &pid.to_string()]).status();
    assert!(done.unwrap().success());
}

fn is_there(pid: u32) -> bool {
    let done = Command::new("kill").args(["-0", &pid.to_string()]).output();
    done.unwrap().status.success()
}

#[test]
fn a_screen_takes_only_itself_along() {
    let house = House::new();
    let (at, code) = house.computer("workshop");
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("settings.toml"),
        "[desktop]\nto = [\"sam-reed\"]\n[terminal]\nto = [\"sam-reed\"]\n",
    )
    .unwrap();
    let env = ("NBK_SCREEN_STAND_IN", "alone");
    let computer = Computer::join_with(&house, folder.path(), &code, env);
    house.soon(&at, |it| it["here"] == true);
    let acts = |acts: Value| json!({ "ref": at, "acts": acts });
    let png = |shot: Value| {
        let picture = shot["picture"].as_str().unwrap().to_owned();
        assert!(picture.starts_with("iVBORw0KGgo"), "{picture:.40}");
        picture
    };

    let empty = png(house.ok("see_screen", &json!({ "ref": at })));
    let typed = acts(json!([{ "do": "type", "text": "high tide" }]));
    let typed = png(house.ok("use_screen", &typed));
    assert_ne!(empty, typed);
    // Each has their own, and it ends with them.
    assert_eq!(empty, png(house.ok("see_screen", &json!({ "ref": at }))));
    soon(|| showing(computer.pid()).is_empty());

    // The same as in the middle of something that goes wrong in it.
    let long = acts(json!(vec![
        json!({ "do": "wait", "milliseconds": 10_000 });
        4
    ]));
    let why = std::thread::scope(|all| {
        let using = all.spawn(|| house.try_to("use_screen", &long));
        soon(|| showing(computer.pid()).len() == 1);
        kill(showing(computer.pid())[0]);
        using.join().unwrap().unwrap_err()
    });
    assert!(
        why.contains("the program that shows the screen ended"),
        "{why}"
    );
    // The worker is still there, with everything else.
    let run = json!({ "ref": at, "run": "echo here" });
    assert_eq!(house.ok("run_command", &run)["out"], "here\n");
    png(house.ok("see_screen", &json!({ "ref": at })));

    // Nobody goes on looking for a worker that is gone.
    std::thread::scope(|all| {
        let using = all.spawn(|| house.try_to("use_screen", &long));
        soon(|| showing(computer.pid()).len() == 1);
        let one = showing(computer.pid())[0];
        drop(computer);
        soon(|| !is_there(one));
        assert!(using.join().unwrap().is_err());
    });
}
