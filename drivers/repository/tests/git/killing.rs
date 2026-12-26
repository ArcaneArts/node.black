//! Kills a real process while it changes a repository, and looks at what it
//! left behind.
//!
//! The child is this same test program. It writes down every commit after it was
//! confirmed. This shows that a crash of ours leaves nothing half done. Losing
//! power is another matter: for that we rely on flushing, which no program can
//! test by itself.

use crate::support::*;
use nbk_repository::git::*;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

const FOLDER: &str = "NBK_REPOSITORY_KILL";

/// Runs in the child: edits, merges and tags until it is killed.
#[test]
#[ignore = "the kill test starts this"]
fn child() {
    let Some(folder) = std::env::var_os(FOLDER).map(PathBuf::from) else {
        return;
    };
    let repo = Git::default().open(&folder.join("code")).unwrap();
    let journal = std::fs::File::options()
        .append(true)
        .create(true)
        .open(folder.join("journal"));
    let mut journal = journal.unwrap();
    let mut confirmed = |id: Id| writeln!(journal, "{id}").unwrap();
    let sam = person("Sam");
    let edit = |branch: &str, name: String| {
        let edits = [Edit {
            path: path(&name),
            to: Content::Bytes(name.clone().into_bytes()),
        }];
        let seen = repo.branch(branch).unwrap();
        repo.commit_files(&NewCommit {
            branch,
            seen,
            author: &sam,
            committer: &sam,
            message: &name,
            edits: &edits,
        })
    };
    for n in std::process::id().. {
        let base = edit("main", format!("main/{n}")).unwrap();
        confirmed(base);
        let side = format!("side{n}");
        repo.change(&[RefChange::branch(&side, None, Some(base))], "make")
            .unwrap();
        let from = edit(&side, format!("side/{n}")).unwrap();
        let how = [How::Merge, How::Squash, How::Rebase][n as usize % 3];
        let merge = Merge {
            into: "main",
            seen: base,
            from,
            how,
            author: &sam,
            by: &sam,
            message: "merge",
            solved: &[],
            turned: false,
            why: "test",
        };
        let Merged::Done(done) = repo.merge(&merge).unwrap() else {
            panic!()
        };
        confirmed(done);
        repo.change(&[RefChange::branch(&side, Some(from), None)], "done")
            .unwrap();
        repo.tag(&format!("t{n}"), done, Some("tag"), &sam).unwrap();
    }
}

#[test]
fn a_crash_leaves_nothing_half_done() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("start", "x", "start");
    let repo = lab.import("code", &work);
    let mut dice = Dice(u64::from(std::process::id()) | 1);
    let journal = lab.at("journal");
    let confirmed = || std::fs::read_to_string(&journal).unwrap_or_default();
    for round in 0..12 {
        let before = confirmed().len();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "killing::child"])
            .env(FOLDER, lab.at(""))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // Until it has done something, and then a bit longer.
        for _ in 0..3000 {
            if confirmed().len() > before {
                break;
            }
            assert!(
                child.try_wait().unwrap().is_none(),
                "the child stopped by itself in round {round}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(dice.roll(150) as u64));
        child.kill().unwrap();
        child.wait().unwrap();
        // A `git` it had started finishes what it was doing.
        std::thread::sleep(Duration::from_millis(300));
        repo.clear_leftovers(Duration::ZERO).unwrap();

        whole(&repo);
        let tip = repo.find("main").unwrap();
        let log = ask(&repo, ["rev-list", &tip.to_string()]);
        let text = confirmed();
        assert!(text.len() > before, "nothing happened in round {round}");
        for id in text
            .split_inclusive('\n')
            .filter_map(|l| l.strip_suffix('\n'))
        {
            assert!(log.contains(id), "{id} was confirmed and is gone");
        }
    }
    println!(
        "{} commits were confirmed, and all are there",
        confirmed().lines().count()
    );
}
