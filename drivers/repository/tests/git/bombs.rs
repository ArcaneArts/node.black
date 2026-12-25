//! Repositories that are small to send and huge to look at.

use crate::support::*;
use nbk_repository::git::*;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Runs Git with something to read, and gives the ID it answers with.
fn make(folder: &Path, args: &[&str], input: &str) -> Id {
    let mut child = git(folder)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    to.write_all(input.as_bytes()).unwrap();
    drop(to);
    text(child.wait_with_output().unwrap()).parse().unwrap()
}

/// Ten files, in ten folders, in ten folders, and so on, on top of `below`.
fn bomb(repo: &Repo, contents: &str, below: Id) -> Id {
    let folder = repo.folder();
    let file = make(folder, &["hash-object", "-w", "--stdin"], contents);
    let ten =
        |kind: &str, id: Id| -> String { (0..10).map(|n| format!("{kind} {id}\t{n}\n")).collect() };
    let mut tree = make(folder, &["mktree"], &ten("100644 blob", file));
    for _ in 0..12 {
        tree = make(folder, &["mktree"], &ten("040000 tree", tree));
    }
    let args = [
        "commit-tree",
        &tree.to_string(),
        "-p",
        &below.to_string(),
        "-m",
        "boom",
    ];
    make(folder, &args, "")
}

#[test]
fn ten_billion_files_are_too_many() {
    let lab = Lab::new();
    let work = lab.work("work");
    let first = work.save("a", "a", "one");
    let repo = lab.import("code", &work);
    let (one, two) = (bomb(&repo, "x", first), bomb(&repo, "y", first));
    assert!(repo.bytes().unwrap() < 200_000);
    let started = Instant::now();
    let top = RepoPath::top();
    for wrong in [
        repo.changes(Some(first), one, 0, 10).err(),
        repo.changes(None, one, 0, 10).err(),
        repo.changes(Some(one), two, 0, 10).err(),
        repo.archive(one, &top, "x", Format::Zip).err(),
        repo.archive(one, &path("0/0/0/0/0/0/0/0/0/0/0/0"), "x", Format::Tar)
            .err(),
        repo.check_merge(one, two, How::Merge, &[]).err(),
    ] {
        assert!(matches!(wrong, Some(Error::BadInput { .. })), "{wrong:?}");
    }
    // Each of these took a minute, and all the memory it could get.
    assert!(started.elapsed() < Duration::from_secs(50));
    // Looking at it is fine.
    assert_eq!(repo.folder_at(one, &path("1/2"), 0, 5).unwrap().total, 10);
}
