//! Commits from the browser, and changing branches and tags.

use crate::support::*;
use nbk_repository::git::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

fn put(name: &str, text: &str) -> Edit {
    Edit {
        path: path(name),
        to: Content::Bytes(text.into()),
    }
}

fn gone(name: &str) -> Edit {
    Edit {
        path: path(name),
        to: Content::Gone,
    }
}

fn commit(repo: &Repo, branch: &str, seen: Option<Id>, edits: &[Edit]) -> Result<Id> {
    let (dana, sam) = (person("Dana"), person("Sam"));
    repo.commit_files(&NewCommit {
        branch,
        seen,
        author: &dana,
        committer: &sam,
        message: "Edit\r\n\r\nBody",
        edits,
    })
}

#[test]
fn files_change_without_a_checkout() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let one = commit(
        &repo,
        "main",
        None,
        &[put("README.md", "hi\n"), put("a/b/ü c.txt", "deep\n")],
    )
    .unwrap();
    assert_eq!(
        ask(
            &repo,
            [
                "log",
                "-1",
                "--date=raw",
                "--format=%an %ae %ad|%cn|%B",
                "main"
            ]
        ),
        "Dana dana@example.com 1800000000 -0500|Sam|Edit\n\nBody"
    );
    let two = commit(
        &repo,
        "main",
        Some(one),
        &[
            put("README.md", "hello\n"),
            gone("a/b/ü c.txt"),
            put("a/x", "x"),
        ],
    )
    .unwrap();
    assert_eq!(repo.branch("main").unwrap(), Some(two));
    assert_eq!(repo.commit(two).unwrap().parents, [one]);
    assert_eq!(
        ask(&repo, ["ls-tree", "-r", "--name-only", "main"]),
        "README.md\na/x"
    );
    assert_eq!(ask(&repo, ["show", "main:README.md"]), "hello");

    // Moving a file keeps its contents, and Git sees it as a move.
    let entry = repo.entry(two, &path("a/x")).unwrap();
    let moved = Edit {
        path: path("b/x"),
        to: Content::Known(entry.kind, entry.id),
    };
    let three = commit(&repo, "main", Some(two), &[gone("a/x"), moved]).unwrap();
    assert_eq!(
        repo.changes(Some(two), three, 0, 9).unwrap().files[0].what,
        What::Renamed
    );
    // A file makes room for a folder in one go.
    commit(
        &repo,
        "main",
        Some(three),
        &[gone("README.md"), put("README.md/index", "x")],
    )
    .unwrap();
    whole(&repo);
}

#[test]
fn programs_stay_programs() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.write("run", "old");
    work.git(["add", "run"]);
    work.git(["update-index", "--chmod=+x", "run"]);
    work.git(["commit", "-q", "-m", "one"]);
    let repo = lab.import("code", &work);
    let one = repo.find("main").unwrap();
    let two = commit(&repo, "main", Some(one), &[put("run", "new")]).unwrap();
    assert_eq!(
        repo.entry(two, &path("run")).unwrap().kind,
        EntryKind::Program
    );
}

#[test]
fn an_edit_never_undoes_someone_elses() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let one = commit(&repo, "main", None, &[put("a", "1"), put("b", "1")]).unwrap();
    let two = commit(&repo, "main", Some(one), &[put("a", "2")]).unwrap();
    // Someone who still looks at the first commit.
    let same = commit(&repo, "main", Some(one), &[put("a", "mine")]).unwrap_err();
    assert_eq!(
        same,
        Error::Changed {
            name: "a".into(),
            now: Some(two)
        }
    );
    let other = commit(&repo, "main", Some(one), &[put("b", "mine")]).unwrap();
    assert_eq!(repo.commit(other).unwrap().parents, [two]);
    assert_eq!(ask(&repo, ["show", "main:a"]), "2");
    // A file they never saw.
    let new = commit(&repo, "main", None, &[put("c", "x")]).unwrap_err();
    assert!(matches!(new, Error::Changed { .. }));
    let deleted = commit(&repo, "gone", Some(one), &[put("c", "x")]).unwrap_err();
    assert!(matches!(deleted, Error::Changed { now: None, .. }));
}

#[test]
fn many_people_at_once_lose_nothing() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let first = commit(&repo, "main", None, &[put("start", "x")]).unwrap();
    let results: Vec<_> = std::thread::scope(|threads| {
        let start = |n: usize| {
            let repo = &repo;
            threads.spawn(move || {
                let edit =
                    |m: usize| commit(repo, "main", Some(first), &[put(&format!("{n}/{m}"), "x")]);
                (0..4).map(edit).collect::<Vec<_>>()
            })
        };
        let all: Vec<_> = (0..6).map(start).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let done: Vec<Id> = results
        .iter()
        .filter_map(|r| r.as_ref().ok().copied())
        .collect();
    // Whoever gave up was told so. Everything that was confirmed is there.
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Ok(_) | Err(Error::Changed { .. }))),
        "{results:?}"
    );
    let tip = repo.find("main").unwrap();
    for id in &done {
        assert!(repo.is_part_of(*id, tip).unwrap());
    }
    assert_eq!(repo.files(tip, "", 1000).unwrap().len(), done.len() + 1);
    assert_eq!(
        ask(&repo, ["rev-list", "--count", "main"]),
        (done.len() + 1).to_string()
    );
    assert!(done.len() > 6);
    whole(&repo);
}

#[test]
fn edits_that_make_no_sense() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let one = commit(
        &repo,
        "main",
        None,
        &[put("file", "1"), put("folder/x", "1")],
    )
    .unwrap();
    let before = repo.bytes().unwrap();
    for bad in [".git/config", "a/.GIT/x", "git~1", "a/.git "] {
        let refused = commit(&repo, "main", Some(one), &[put(bad, "x")]);
        assert!(
            matches!(refused, Err(Error::BadInput { .. })),
            "{bad}: {refused:?}"
        );
    }
    let top = Edit {
        path: RepoPath::top(),
        to: Content::Bytes(vec![]),
    };
    assert!(commit(&repo, "main", Some(one), &[top]).is_err());
    assert!(commit(&repo, "main", Some(one), &[]).is_err());
    assert!(commit(&repo, "main", Some(one), &[put("file", "1")]).is_err());
    assert!(matches!(
        commit(&repo, "main", Some(one), &[gone("folder")]),
        Err(Error::BadInput { .. })
    ));
    for bad in ["folder", "file/x", "file/x/y"] {
        let refused = commit(&repo, "main", Some(one), &[put(bad, "x")]);
        assert!(
            matches!(refused, Err(Error::Taken { .. })),
            "{bad}: {refused:?}"
        );
    }
    assert_eq!(repo.branch("main").unwrap(), Some(one));
    // None of it left anything behind.
    assert_eq!(repo.bytes().unwrap(), before);
}

#[test]
fn branches_and_tags_check_what_was_there() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    let repo = lab.import("code", &work);
    let make = RefChange::branch("fix/ünï", None, Some(one));
    repo.change(std::slice::from_ref(&make), "make").unwrap();
    assert_eq!(repo.branch("fix/ünï").unwrap(), Some(one));
    let again = repo
        .change(std::slice::from_ref(&make), "make")
        .unwrap_err();
    assert!(matches!(again, Error::Taken { .. }), "{again}");

    let stale = RefChange::branch("main", Some(one), Some(two));
    assert_eq!(
        repo.change(&[stale], "x").unwrap_err(),
        Error::Changed {
            name: "refs/heads/main".into(),
            now: Some(two)
        }
    );
    let lost = RefChange::branch("nope", Some(one), None);
    assert_eq!(
        repo.change(&[lost], "x").unwrap_err(),
        Error::Changed {
            name: "refs/heads/nope".into(),
            now: None
        }
    );

    // One that cannot be stops them all.
    let both = [
        RefChange::branch("main", Some(two), Some(one)),
        RefChange::branch("fix", None, Some(one)),
    ];
    let refused = repo.change(&both, "x").unwrap_err();
    assert_eq!(
        refused,
        Error::Taken {
            name: "refs/heads/fix".into(),
            by: "refs/heads/fix/ünï".into()
        }
    );
    assert_eq!(repo.branch("main").unwrap(), Some(two));

    // A new name for a branch, and back again.
    let rename = [
        RefChange::branch("fix/ünï", Some(one), None),
        RefChange::branch("other", None, Some(one)),
    ];
    repo.change(&rename, "rename").unwrap();
    assert_eq!(
        (
            repo.branch("fix/ünï").unwrap(),
            repo.branch("other").unwrap()
        ),
        (None, Some(one))
    );
    let back: Vec<_> = rename.iter().rev().map(RefChange::undone).collect();
    repo.change(&back, "undo").unwrap();
    assert_eq!(
        (
            repo.branch("fix/ünï").unwrap(),
            repo.branch("other").unwrap()
        ),
        (Some(one), None)
    );

    for bad in [
        "", "a b", "a..b", "-d", "x.lock", "a\nb", "HEAD", "a~1", "/x",
    ] {
        let refused = repo.change(&[RefChange::branch(bad, None, Some(one))], "x");
        assert!(
            matches!(refused, Err(Error::BadInput { .. })),
            "{bad:?}: {refused:?}"
        );
    }
    let outside = RefChange {
        name: "HEAD".into(),
        old: None,
        new: Some(one),
    };
    assert!(repo.change(&[outside], "x").is_err());
    let nothing = "1234567890123456789012345678901234567890".parse().unwrap();
    assert!(
        repo.change(&[RefChange::branch("x", None, Some(nothing))], "x")
            .is_err()
    );
    whole(&repo);
}

#[test]
fn tags() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let repo = lab.import("code", &work);
    assert_eq!(repo.tag("v1", one, None, &person("Dana")).unwrap(), one);
    let two = repo
        .tag("v2", one, Some("Second\n\nNotes ünï"), &person("Dana"))
        .unwrap();
    assert_ne!(two, one);
    assert_eq!(
        ask(
            &repo,
            [
                "for-each-ref",
                "--format=%(objecttype) %(taggername) %(contents)",
                "refs/tags/v2"
            ]
        ),
        "tag Dana Second\n\nNotes ünï"
    );
    assert_eq!(repo.find("v2").unwrap(), one);
    assert!(matches!(
        repo.tag("v1", one, Some("x"), &person("Dana")),
        Err(Error::Taken { .. })
    ));
    repo.change(&[RefChange::tag("v1", Some(one), None)], "x")
        .unwrap();
    assert_eq!(repo.tags().unwrap().len(), 1);
    whole(&repo);
}

/// Says that it is over, also when a test fails halfway.
struct Over<'a>(&'a AtomicBool);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

#[test]
fn looking_works_while_others_change_things() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    let repo = lab.import("code", &work);
    let over = AtomicBool::new(false);
    let looks = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let _over = Over(&over);
            for n in 0..25 {
                let name = format!("work/{}", n % 5);
                let change = |old, new| {
                    let change = [RefChange::branch(&name, old, new)];
                    repo.change(&change, "test").unwrap();
                };
                change(None, Some(one));
                change(Some(one), Some(two));
                if n % 8 == 0 {
                    repo.tidy(Tidy::Full).unwrap();
                }
                change(Some(two), None);
            }
        });
        for _ in 0..2 {
            threads.spawn(|| {
                while !over.load(Ordering::SeqCst) {
                    // Main was there all the time.
                    let all = Branches {
                        limit: 99,
                        ..Default::default()
                    };
                    let (all, _) = repo.branches(&all).unwrap();
                    assert!(all.iter().any(|b| b.name == "main"), "{all:?}");
                    assert_eq!(repo.find("main").unwrap(), two);
                    assert_eq!(repo.commit(one).unwrap().title, "one");
                    looks.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
    });
    assert!(looks.into_inner() > 20);
    whole(&repo);
}
