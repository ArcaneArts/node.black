//! Clone, fetch and push with the real `git`, over HTTP and as SSH does it.

use crate::support::web::Web;
use crate::support::*;
use nbk_repository::git::*;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

fn clone(lab: &Lab, from: &str, name: &str) -> Work {
    let folder = lab.at(name);
    text(
        git(&lab.at(""))
            .args(["clone", "-q", from])
            .arg(&folder)
            .output()
            .unwrap(),
    );
    Work { folder }
}

/// What a command said when it had to fail.
fn fails(command: &mut Command) -> String {
    let output = command.output().unwrap();
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(!output.status.success(), "it worked: {said}");
    said
}

#[test]
fn clone_fetch_and_push_over_http() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let web = Web::open(&repo);

    // An empty one can be cloned, and the first push decides what is in it.
    let sam = clone(&lab, &web.address, "sam");
    sam.git(["checkout", "-q", "-B", "trunk"]);
    let one = sam.save("a ü.txt", "one\n", "one");
    sam.git(["push", "-q", "origin", "trunk"]);
    let change = RefChange::branch("trunk", None, Some(one));
    assert_eq!(web.pushed(), [change]);
    assert_eq!(repo.default_branch().unwrap(), "trunk");

    let dana = clone(&lab, &web.address, "dana");
    assert_eq!(dana.git(["symbolic-ref", "--short", "HEAD"]), "trunk");
    assert_eq!(dana.id("HEAD"), one);
    let two = dana.save("b", "x".repeat(3_000_000), "two");
    dana.git(["tag", "-a", "v1", "-m", "first"]);
    dana.git([
        "push",
        "-q",
        "origin",
        "trunk",
        "v1",
        "HEAD:refs/heads/feature/x",
    ]);
    assert_eq!(web.pushed().len(), 3);
    sam.git(["pull", "-q", "origin", "trunk"]);
    assert_eq!(sam.id("HEAD"), two);

    // Moving a branch back, and removing it.
    dana.git([
        "push",
        "-q",
        "--force",
        "origin",
        &format!("{one}:trunk"),
        ":feature/x",
    ]);
    let mut pushed = web.pushed();
    pushed.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(
        pushed,
        [
            RefChange::branch("feature/x", Some(two), None),
            RefChange::branch("trunk", Some(two), Some(one))
        ]
    );
    // Pushing nothing is fine too.
    dana.git(["push", "-q", "origin", &format!("{one}:trunk")]);
    assert_eq!(web.pushed(), []);
    // What Git took apart while pushing is in packs, and all of it is there.
    repo.tidy(Tidy::Quick).unwrap();
    whole(&repo);
    assert_eq!(web.seen.lock().unwrap().errors, []);
}

#[test]
fn every_way_to_clone() {
    let lab = Lab::new();
    let work = lab.work("work");
    for n in 0..20 {
        work.save(
            &format!("dir{}/file", n % 3),
            format!("{n}\n").repeat(500),
            &format!("commit {n}"),
        );
        work.git(["tag", &format!("t{n}")]);
    }
    let repo = lab.import("code", &work);
    let web = Web::open(&repo);
    for (n, options) in [
        vec!["-c", "protocol.version=0"],
        vec!["-c", "protocol.version=1"],
        vec!["-c", "protocol.version=2"],
        vec!["--depth=2"],
        vec!["--filter=blob:none"],
        vec!["--mirror"],
    ]
    .into_iter()
    .enumerate()
    {
        let folder = lab.at(&format!("clone {n}"));
        text(
            git(&lab.at(""))
                .args(["clone", "-q"])
                .args(&options)
                .arg(&web.address)
                .arg(&folder)
                .output()
                .unwrap(),
        );
        let clone = Work { folder };
        assert_eq!(clone.id("HEAD"), work.id("HEAD"), "{options:?}");
        let count = clone.git(["rev-list", "--count", "HEAD"]);
        assert_eq!(count, if options[0] == "--depth=2" { "2" } else { "20" });
    }
    assert_eq!(web.seen.lock().unwrap().errors, []);
}

#[test]
fn a_long_question_arrives_compressed() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "0", "start");
    let repo = lab.import("code", &work);
    let web = Web::open(&repo);
    let clone = clone(&lab, &web.address, "clone");
    // Many commits of their own to tell us about.
    for n in 0..80 {
        clone.commit(&format!("mine {n}"));
    }
    for n in 0..60 {
        clone.git(["branch", &format!("b{n}"), &format!("HEAD~{n}")]);
    }
    let new = work.save("a", "1", "news");
    work.git(["push", "-q", repo.folder().to_str().unwrap(), "main"]);
    clone.git(["fetch", "-q", "origin"]);
    assert_eq!(clone.id("origin/main"), new);
    let seen = web.seen.lock().unwrap();
    assert!(seen.compressed > 0, "{:?}", seen.requests);
    assert_eq!(seen.errors, []);
}

/// Main only moves forward, and nobody removes a branch.
fn protect(repo: &Repo, change: &RefChange) -> std::result::Result<(), String> {
    match (change.branch_name(), change.old, change.new) {
        (_, _, None) => Err("branches stay here".into()),
        (Some("main"), Some(old), Some(new)) if !repo.is_part_of(old, new).unwrap() => {
            Err("main would lose commits".into())
        }
        (Some("main"), _, Some(new)) if repo.commit(new).unwrap().title.contains("WIP") => {
            // The commit can be read before anything has changed.
            assert_eq!(repo.branch("main").unwrap(), change.old);
            Err("this is not\nfinished yet".into())
        }
        _ => Ok(()),
    }
}

#[test]
fn a_rule_decides_about_every_branch() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let two = work.save("a", "2", "two");
    let repo = lab.import("code", &work);
    let web = Web::host(&repo, Door::new(Style::Ask), protect);
    let clone = clone(&lab, &web.address, "clone");
    let push = |args: &[&str]| {
        let mut push = git(&clone.folder);
        push.args(["push", "origin"]).args(args);
        push
    };

    // The rest of a push goes through.
    let back = format!("+{one}:main");
    let said = fails(&mut push(&[&back, &format!("{one}:refs/heads/fine")]));
    assert!(
        said.contains("[remote rejected]") && said.contains("(main would lose commits)"),
        "{said}"
    );
    assert_eq!(repo.branch("main").unwrap(), Some(two));
    assert_eq!(repo.branch("fine").unwrap(), Some(one));
    assert_eq!(web.pushed(), [RefChange::branch("fine", None, Some(one))]);

    // Unless it is all or nothing.
    let said = fails(&mut push(&[
        "--atomic",
        &back,
        &format!("{one}:refs/heads/other"),
    ]));
    assert!(
        said.contains("another part of this push was refused"),
        "{said}"
    );
    assert_eq!(
        (repo.branch("main").unwrap(), repo.branch("other").unwrap()),
        (Some(two), None)
    );

    assert!(fails(&mut push(&[":fine"])).contains("(branches stay here)"));
    clone.save("a", "3", "WIP");
    assert!(fails(&mut push(&["main"])).contains("(this is not finished yet)"));
    clone.git(["commit", "-q", "--amend", "-m", "three"]);
    text(push(&["--atomic", "main", "main:more"]).output().unwrap());
    assert_eq!(repo.branch("main").unwrap(), Some(clone.id("HEAD")));
    whole(&repo);
}

#[test]
fn a_rule_that_breaks_refuses() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "1", "one");
    let repo = lab.empty("code");
    let web = Web::host(&repo, Door::new(Style::Ask), |_, _| {
        panic!("a bug in the rule")
    });
    let said = fails(git(&work.folder).args(["push", &web.address, "main"]));
    assert!(
        said.contains("[remote rejected]") || said.contains("remote end hung up"),
        "{said}"
    );
    assert_eq!(repo.branch("main").unwrap(), None);
}

#[test]
fn limits_and_hidden_branches() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let repo = lab.import("code", &work);
    repo.change(
        &[RefChange {
            name: "refs/unfinished/sam/laptop".into(),
            old: None,
            new: Some(one),
        }],
        "x",
    )
    .unwrap();
    let door = Door {
        hidden: vec!["refs/unfinished/".into()],
        limit: Some(100_000),
        ..Door::new(Style::Ask)
    };
    let web = Web::host(&repo, door, |_, _| Ok(()));
    let listed = work.git(["ls-remote", &web.address]);
    assert!(
        listed.contains("refs/heads/main") && !listed.contains("unfinished"),
        "{listed}"
    );
    let everything = work.git(["ls-remote", repo.folder().to_str().unwrap()]);
    assert!(everything.contains("unfinished"));

    let hidden =
        fails(git(&work.folder).args(["push", &web.address, "main:refs/unfinished/sam/laptop"]));
    assert!(hidden.contains("hidden ref"), "{hidden}");
    let mut dice = Dice(5);
    let noise: Vec<u8> = (0..300_000).map(|_| dice.roll(256) as u8).collect();
    work.save("big", noise, "big");
    fails(git(&work.folder).args(["push", &web.address, "main"]));
    assert_eq!(repo.branch("main").unwrap(), Some(one));
    whole(&repo);
}

#[test]
fn broken_objects_do_not_come_in() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let blob = work.git(["rev-parse", "main:a"]);
    // A folder called .git could take over the computer of whoever checks it
    // out.
    let make = |list: String, name: &str| {
        std::fs::write(lab.at("list"), list).unwrap();
        let mut make = git(&work.folder);
        text(
            make.arg(name)
                .stdin(std::fs::File::open(lab.at("list")).unwrap())
                .output()
                .unwrap(),
        )
    };
    let inner = make(format!("100644 blob {blob}\tconfig\n"), "mktree");
    let raw = lab.at("raw");
    let id: Vec<u8> = (0..20)
        .map(|n| u8::from_str_radix(&inner[n * 2..n * 2 + 2], 16).unwrap())
        .collect();
    std::fs::write(&raw, [b"40000 .git\0", &id[..]].concat()).unwrap();
    let outer = work.git([
        "hash-object",
        "-t",
        "tree",
        "-w",
        "--literally",
        raw.to_str().unwrap(),
    ]);
    let commit = work.git(["commit-tree", "-p", &one.to_string(), "-m", "trap", &outer]);
    let repo = lab.empty("code");
    let web = Web::open(&repo);
    let said =
        fails(git(&work.folder).args(["push", &web.address, &format!("{commit}:refs/heads/main")]));
    assert!(said.contains("hasDotgit"), "{said}");
    assert_eq!(repo.branch("main").unwrap(), None);
    assert!(Git::default().import(&work.folder, &lab.at("fine")).is_ok());
    work.git(["branch", "trap", &commit]);
    assert!(
        Git::default()
            .import(&work.folder, &lab.at("trap"))
            .is_err()
    );
}

/// The example that does what an SSH server does.
fn door() -> PathBuf {
    let program = std::env::current_exe().unwrap();
    let door = program.ancestors().nth(2).unwrap().join("examples/door");
    assert!(
        door.exists(),
        "{} is made by `cargo test`, or by `cargo build --examples`",
        door.display()
    );
    door
}

#[test]
fn clone_fetch_and_push_as_ssh_does_it() {
    let lab = Lab::new();
    let work = lab.work("work");
    for n in 0..10 {
        work.save("a", n.to_string(), "work");
    }
    let repo = lab.import("it's code", &work);
    let address = format!("anyone:{}", repo.folder().display());
    let ssh = |folder: &std::path::Path| {
        let mut git = git(folder);
        git.env("GIT_SSH_COMMAND", format!("'{}'", door().display()))
            .env("GIT_SSH_VARIANT", "ssh");
        git
    };
    text(
        ssh(&lab.at(""))
            .args(["clone", "-q", &address, "clone"])
            .output()
            .unwrap(),
    );
    let clone = Work {
        folder: lab.at("clone"),
    };
    assert_eq!(clone.id("HEAD"), work.id("HEAD"));
    let new = clone.save("b", "x".repeat(500_000), "more");
    let push = ssh(&clone.folder)
        .args(["push", "origin", "HEAD:refs/heads/feature", "HEAD:main"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&push.stderr);
    assert!(
        said.contains("(main changes through a pull request)"),
        "{said}"
    );
    assert!(said.contains("refs/heads/feature changed"), "{said}");
    assert_eq!(
        (
            repo.branch("feature").unwrap(),
            repo.branch("main").unwrap()
        ),
        (Some(new), Some(work.id("HEAD")))
    );
    work.git(["fetch", "-q", repo.folder().to_str().unwrap()]);
    text(
        ssh(&clone.folder)
            .args(["fetch", "-q", "--all"])
            .output()
            .unwrap(),
    );
    text(
        ssh(&clone.folder)
            .args(["push", "-q", "origin", ":feature"])
            .output()
            .unwrap(),
    );
    assert_eq!(repo.branch("feature").unwrap(), None);
    whole(&repo);
}

#[test]
fn someone_who_hangs_up() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let repo = lab.import("code", &work);
    // Before saying anything, and in the middle of a sentence.
    for said in [&b""[..], b"00", b"0099command"] {
        for style in [Style::Talk, Style::Ask] {
            let (mut input, mut output) =
                repo.push(&Door::new(style), |_, _| Ok(())).unwrap().split();
            let _ = input.write_all(said);
            drop(input);
            let _ = output.read_to_end(&mut Vec::new());
            assert_eq!(output.finish().unwrap_or_default(), []);
        }
    }
    // In the middle of a clone. Nobody reads out the rest.
    let session = repo.fetch(&Door::new(Style::Talk)).unwrap();
    assert!(matches!(
        session.answer(&b""[..], &mut Gone(0)),
        Err(Error::Connection { .. })
    ));
    // Without waiting for the end.
    for _ in 0..3 {
        drop(repo.push(&Door::new(Style::Talk), |_, _| Ok(())).unwrap());
        drop(repo.fetch(&Door::new(Style::Talk)).unwrap());
    }
    assert_eq!(repo.branch("main").unwrap(), Some(one));
    assert_eq!(
        repo.clear_leftovers(std::time::Duration::ZERO).unwrap(),
        Vec::<PathBuf>::new()
    );
}

/// Writes nowhere, and stops working after a while.
struct Gone(usize);

impl Write for Gone {
    fn write(&mut self, from: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(from.len())
            .ok_or(std::io::ErrorKind::BrokenPipe)?;
        Ok(from.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What `git push` sends for one new branch.
fn pushed_bytes(work: &Work, id: Id) -> Vec<u8> {
    let line = format!("{} {id} refs/heads/new\0 report-status", "0".repeat(40));
    let mut all = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    let mut pack = git(&work.folder);
    let pack = pack
        .args(["pack-objects", "--all", "--stdout", "-q"])
        .output()
        .unwrap();
    all.extend(pack.stdout);
    all
}

#[test]
fn a_push_that_arrived_is_known_even_if_nobody_hears_the_answer() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let repo = lab.empty("code");
    let question = pushed_bytes(&work, one);
    let session = repo.push(&Door::new(Style::Ask), |_, _| Ok(())).unwrap();
    let pushed = session.answer(&question[..], &mut Gone(0)).unwrap();
    assert_eq!(pushed, [RefChange::branch("new", None, Some(one))]);
    assert_eq!(repo.branch("new").unwrap(), Some(one));
    whole(&repo);
}

#[test]
fn the_end_of_the_answer_comes_after_all_is_saved() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let repo = lab.empty("code");
    let session = repo.push(&Door::new(Style::Ask), |_, _| Ok(())).unwrap();
    let (mut input, mut output) = session.split();
    input.write_all(&pushed_bytes(&work, one)).unwrap();
    drop(input);
    let (mut all, mut byte) = (Vec::new(), [0]);
    while output.read(&mut byte).unwrap() == 1 {
        all.push(byte[0]);
        if all.ends_with(b"0000") {
            // The last thing done before this is choosing the first branch.
            assert_eq!(repo.default_branch().unwrap(), "new");
        }
    }
    assert!(
        String::from_utf8_lossy(&all).contains("ok refs/heads/new"),
        "{all:?}"
    );
    assert!(all.ends_with(b"0000"));
    assert_eq!(output.finish().unwrap().len(), 1);
}

#[test]
fn many_at_once() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "1", "one");
    let repo = lab.import("code", &work);
    let asked = Arc::new(Mutex::new(0));
    let count = Arc::clone(&asked);
    let web = Web::host(&repo, Door::new(Style::Ask), move |_, _| {
        *count.lock().unwrap() += 1;
        Ok(())
    });
    std::thread::scope(|threads| {
        for n in 0..6 {
            let (lab, web) = (&lab, &web);
            threads.spawn(move || {
                let work = clone(lab, &web.address, &format!("clone {n}"));
                for m in 0..3 {
                    work.save(&format!("{n}"), m.to_string(), "work");
                    work.git([
                        "push",
                        "-q",
                        "origin",
                        &format!("HEAD:refs/heads/person{n}"),
                    ]);
                }
            });
        }
    });
    assert_eq!(*asked.lock().unwrap(), 18);
    assert_eq!(web.pushed().len(), 18);
    assert_eq!(
        repo.branches(&Branches {
            limit: 99,
            ..Default::default()
        })
        .unwrap()
        .0
        .len(),
        7
    );
    assert_eq!(web.seen.lock().unwrap().errors, []);
    whole(&repo);
}

#[test]
fn a_push_of_two_thousand_branches() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let repo = lab.empty("code");
    let web = Web::host(&repo, Door::new(Style::Ask), |_, change| {
        let name = change.branch_name().unwrap();
        // Long enough that the answers do not fit in a pipe all at once.
        if name.ends_with('7') {
            Err("x".repeat(400))
        } else {
            Ok(())
        }
    });
    let refs: Vec<_> = (0..2000)
        .map(|n| format!("{one}:refs/heads/branch/{n}"))
        .collect();
    let said = fails(git(&work.folder).args(["push", &web.address]).args(&refs));
    assert_eq!(said.matches("[remote rejected]").count(), 200);
    assert_eq!(web.pushed().len(), 1800);
}

/// Looking at many branches takes a while, and by then somebody may not push any
/// more. Then none of them moves, also those that were fine.
#[test]
fn the_last_look_decides_about_all_of_it() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let repo = lab.import("code", &work);
    let zeros = "0".repeat(40);
    let lines = [
        format!("{zeros} {one} refs/heads/first\0 report-status"),
        format!("{zeros} {one} refs/heads/second"),
    ];
    let mut push = String::new();
    for line in lines {
        push += &format!("{:04x}{line}", line.len() + 4);
    }
    let mut push = format!("{push}0000").into_bytes();
    push.extend(b"PACK\0\0\0\x02\0\0\0\0");
    push.extend(
        b"\x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e",
    );
    for goes in [false, true] {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (count, seen) = (asked.clone(), asked);
        let order = std::sync::atomic::Ordering::SeqCst;
        let may = move |_: &Repo, _: &RefChange| {
            count.fetch_add(1, order);
            Ok(())
        };
        let last = move || match (seen.load(order), goes) {
            (2, true) => Ok(()),
            (2, false) => Err("you left".to_owned()),
            (n, _) => Err(format!("asked after {n}")),
        };
        let session = repo.push_and_look_again(&Door::new(Style::Ask), may, last);
        let mut said = Vec::new();
        let pushed = session.unwrap().answer(&push[..], &mut said);
        let said = String::from_utf8_lossy(&said);
        assert_eq!(
            pushed.unwrap_or_default().len(),
            if goes { 2 } else { 0 },
            "{said}"
        );
        assert_eq!(
            said.matches("you left").count(),
            if goes { 0 } else { 2 },
            "{said}"
        );
        assert_eq!(repo.branch("first").unwrap().is_some(), goes);
        assert_eq!(repo.branch("second").unwrap().is_some(), goes);
    }
}

/// What a client could send that wants to be clever: it says it knows where the
/// branch is, under another name.
fn crafted(repo: &Repo, name: &str, old: Id, new: Option<Id>) -> Vec<RefChange> {
    let new = new.map_or("0".repeat(40), |id| id.to_string());
    let line = format!("{old} {new} refs/heads/{name}\0 report-status delete-refs");
    let mut all = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    if !new.starts_with("000000") {
        all.extend(b"PACK\0\0\0\x02\0\0\0\0");
        all.extend(
            b"\x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e",
        );
    }
    let session = repo.push(&Door::new(Style::Ask), |_, change| {
        // Only these are protected.
        match change.branch_name() {
            Some("main" | "caf\u{e9}") => Err("protected".into()),
            _ => Ok(()),
        }
    });
    session
        .unwrap()
        .answer(&all[..], &mut Vec::new())
        .unwrap_or_default()
}

#[test]
fn another_way_to_write_a_name_is_no_way_around_a_rule() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "1", "one");
    let two = work.save("a", "2", "two");
    let repo = lab.import("code", &work);
    repo.change(&[RefChange::branch("caf\u{e9}", None, Some(two))], "x")
        .unwrap();
    // Once with the names in one file, and once each in its own.
    for loose in [false, true] {
        if loose {
            for name in ["main", "caf\u{e9}"] {
                repo.change(&[RefChange::branch(name, Some(two), Some(one))], "x")
                    .unwrap();
                repo.change(&[RefChange::branch(name, Some(one), Some(two))], "x")
                    .unwrap();
            }
        } else {
            repo.tidy(Tidy::Full).unwrap();
        }
        for name in ["MAIN", "Main", "main", "CAF\u{c9}", "cafe\u{301}"] {
            for new in [Some(one), None] {
                assert_eq!(crafted(&repo, name, two, new), [], "{name}, {new:?}");
                assert_eq!(repo.branch("main").unwrap(), Some(two), "{name}, {new:?}");
                assert_eq!(
                    repo.branch("caf\u{e9}").unwrap(),
                    Some(two),
                    "{name}, {new:?}"
                );
            }
        }
    }
    let refused = repo
        .change(&[RefChange::branch("Main", None, Some(one))], "x")
        .unwrap_err();
    assert!(matches!(refused, Error::Taken { .. }), "{refused}");
    // Folders on the way count too. What only looks similar is fine.
    repo.change(&[RefChange::branch("fix/one", None, Some(one))], "x")
        .unwrap();
    assert!(
        repo.change(&[RefChange::branch("Fix/two", None, Some(one))], "x")
            .is_err()
    );
    let both = [
        RefChange::branch("new", None, Some(one)),
        RefChange::branch("NEW", None, Some(one)),
    ];
    assert!(repo.change(&both, "x").is_err());
    repo.change(
        &[
            RefChange::branch("fix/two", None, Some(one)),
            RefChange::branch("mainly", None, Some(one)),
        ],
        "x",
    )
    .unwrap();
    assert_eq!(crafted(&repo, "fix/two", one, Some(two)).len(), 1);
}
