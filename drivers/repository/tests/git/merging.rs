//! Merge, squash and rebase, held against what Git does in a checkout.

use crate::support::*;
use nbk_repository::git::*;

const HOWS: [How; 3] = [How::Merge, How::Squash, How::Rebase];

fn merge<'a>(repo: &Repo, from: &str, how: How, by: &'a Person, solved: &'a [Solved]) -> Merge<'a> {
    Merge {
        into: "main",
        seen: repo.find("main").unwrap(),
        from: repo.find(from).unwrap(),
        how,
        author: by,
        by,
        message: "Bring it in\n\nBody",
        solved,
        why: "test",
    }
}

fn folder(repo: &Repo, name: &str) -> String {
    ask(repo, ["rev-parse", &format!("{name}^{{tree}}")])
}

/// A branch that split from main, with a merge from main in the middle.
fn split(lab: &Lab) -> Work {
    let work = lab.work("work");
    let long: String = (0..30).map(|n| format!("line {n}\n")).collect();
    work.save("text", &long, "base");
    work.save("moved", format!("moved\n{long}"), "base 2");
    work.git(["checkout", "-q", "-b", "side"]);
    work.save(
        "text",
        long.replace("line 25\n", "line 25 side\n"),
        "side 1",
    );
    work.save("side/new file", "x\n", "side 2");
    work.git(["checkout", "-q", "main"]);
    work.save("text", long.replace("line 2\n", "line 2 main\n"), "main 1");
    work.git(["checkout", "-q", "side"]);
    work.git(["merge", "-q", "-m", "catch up", "main"]);
    work.save("moved", format!("moved\n{long}at the end\n"), "side 3");
    work.git(["checkout", "-q", "main"]);
    work.git(["mv", "moved", "elsewhere"]);
    work.commit("main 2");
    work
}

#[test]
fn the_same_result_as_in_a_checkout() {
    for how in HOWS {
        let lab = Lab::new();
        let work = split(&lab);
        let repo = lab.import("code", &work);
        let (main, side) = (repo.find("main").unwrap(), repo.find("side").unwrap());
        let before = repo.bytes().unwrap();
        assert_eq!(
            repo.check_merge(main, side, how, &[]).unwrap(),
            Check::Clean
        );
        assert_eq!(
            repo.bytes().unwrap(),
            before,
            "trying leaves nothing behind"
        );

        let by = person("Dana");
        let Merged::Done(done) = repo.merge(&merge(&repo, "side", how, &by, &[])).unwrap() else {
            panic!()
        };
        assert_eq!(repo.find("main").unwrap(), done);
        match how {
            How::Merge => work.git(["merge", "-q", "--no-ff", "-m", "x", "side"]),
            How::Squash => {
                work.git(["merge", "-q", "--squash", "side"]);
                work.git(["commit", "-q", "-m", "x"])
            }
            How::Rebase => work.git(["rebase", "-q", "main", "side"]),
        };
        assert_eq!(
            folder(&repo, "main"),
            work.git(["rev-parse", "HEAD^{tree}"]),
            "{how:?}"
        );
        let commit = repo.commit(done).unwrap();
        assert_eq!(commit.committer.name, "Dana");
        let titles = |out: String| out.lines().map(str::to_owned).collect::<Vec<_>>();
        match how {
            How::Merge => {
                assert_eq!(commit.parents, [main, side]);
                assert_eq!(
                    (&commit.title[..], &commit.body[..]),
                    ("Bring it in", "Body")
                );
            }
            How::Squash => assert_eq!(
                (commit.parents, &commit.title[..]),
                (vec![main], "Bring it in")
            ),
            How::Rebase => {
                let ours = ask(
                    &repo,
                    ["log", "--format=%an|%at|%T|%B", &format!("{main}..main")],
                );
                let git = work.git(["log", "--format=%an|%at|%T|%B", &format!("{main}..HEAD")]);
                assert_eq!(titles(ours), titles(git));
                assert_eq!(commit.author.name, "Sam");
            }
        }
        // Once more, and there is nothing to do.
        if how == How::Merge {
            assert_eq!(
                repo.merge(&merge(&repo, "side", how, &by, &[])).unwrap(),
                Merged::Nothing
            );
        }
        whole(&repo);
    }
}

#[test]
fn a_branch_that_is_ahead() {
    for how in HOWS {
        let lab = Lab::new();
        let work = lab.work("work");
        let one = work.save("a", "1", "one");
        work.git(["checkout", "-q", "-b", "side"]);
        work.save("a", "2", "two");
        let three = work.save("a", "3", "three");
        let repo = lab.import("code", &work);
        let by = person("Dana");
        let Merged::Done(done) = repo.merge(&merge(&repo, "side", how, &by, &[])).unwrap() else {
            panic!()
        };
        let parents = repo.commit(done).unwrap().parents;
        match how {
            How::Merge => assert_eq!(parents, [one, three]),
            How::Squash => assert_eq!(parents, [one]),
            // Nothing has to be written again.
            How::Rebase => assert_eq!(done, three),
        }
        assert_eq!(folder(&repo, "main"), folder(&repo, "side"));
        assert_eq!(
            repo.check_merge(three, one, how, &[]).unwrap(),
            Check::Nothing
        );
    }
}

#[test]
fn a_rebase_leaves_out_what_is_there_already() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "1\n", "one");
    work.git(["checkout", "-q", "-b", "side"]);
    work.save("fix", "fixed\n", "the fix");
    work.commit("empty on purpose");
    work.save("b", "b\n", "more");
    work.git(["checkout", "-q", "main"]);
    work.save("fix", "fixed\n", "the same fix");
    let repo = lab.import("code", &work);
    let by = person("Dana");
    let main = repo.find("main").unwrap();
    repo.merge(&merge(&repo, "side", How::Rebase, &by, &[]))
        .unwrap();
    assert_eq!(
        ask(&repo, ["log", "--format=%s", &format!("{main}..main")]),
        "more\nempty on purpose"
    );
}

/// One conflict of every kind.
fn fight(lab: &Lab) -> Work {
    let work = lab.work("work");
    work.write("text", "top\nmiddle\nbottom\n\n1\n2\n3\n4\n5\n6\n7\nend\n");
    work.write("marks", "<<<<<<< not a mark\nx\n=======\n>>>>>>> none\n");
    work.write("deleted here", "a\nb\nc\n");
    work.write("deleted there", "a\nb\nc\nd\n");
    work.write("renamed", "one\ntwo\nthree\nfour\nfive\n");
    work.write("binary", b"\0one");
    work.commit("base");
    work.git(["checkout", "-q", "-b", "side"]);
    work.write(
        "text",
        "top\ntheirs\nbottom\n\n1\n2\n3\n4\n5\n6\n7\nend theirs\n",
    );
    work.write(
        "marks",
        "<<<<<<< not a mark\ntheirs\n=======\n>>>>>>> none\n",
    );
    work.write("deleted here", "a\nb\nchanged\n");
    std::fs::remove_file(work.folder.join("deleted there")).unwrap();
    work.git(["mv", "renamed", "renamed there"]);
    work.write("binary", b"\0theirs");
    work.write("both added ü", "same\ntheirs\n");
    work.write("quiet", "no conflict\n");
    work.commit("side");
    work.git(["checkout", "-q", "main"]);
    work.write("text", "top\nours\nbottom\n\n1\n2\n3\n4\n5\n6\n7\nend\n");
    work.write("marks", "<<<<<<< not a mark\nours\n=======\n>>>>>>> none\n");
    std::fs::remove_file(work.folder.join("deleted here")).unwrap();
    work.write("deleted there", "a\nb\nc\nchanged\n");
    work.git(["mv", "renamed", "renamed here"]);
    work.write("binary", b"\0ours");
    work.write("both added ü", "same\nours\n");
    work.commit("main");
    work
}

#[test]
fn conflicts_say_what_to_choose_from() {
    let lab = Lab::new();
    let work = fight(&lab);
    let repo = lab.import("code", &work);
    let (main, side) = (repo.find("main").unwrap(), repo.find("side").unwrap());
    let before = repo.bytes().unwrap();
    let Check::Conflicts(found) = repo.check_merge(main, side, How::Merge, &[]).unwrap() else {
        panic!()
    };
    assert_eq!(repo.bytes().unwrap(), before);
    assert_eq!(found.at, None);
    let get = |name: &str| {
        let all: Vec<_> = found
            .files
            .iter()
            .filter(|c| c.paths.contains(&path(name)))
            .collect();
        assert_eq!(all.len(), 1, "{name} in {:?}", found.files);
        all[0]
    };
    assert_eq!(found.files.len(), 7);

    let text = get("text");
    assert_eq!(text.kind, "contents");
    let choice = |base: &str, ours: &str, theirs: &str| Part::Choice {
        base: base.into(),
        ours: ours.into(),
        theirs: theirs.into(),
    };
    assert_eq!(
        text.parts.as_ref().unwrap()[..],
        [
            Part::Settled("top\n".into()),
            choice("middle\n", "ours\n", "theirs\n"),
            // Only one side changed the end, so that is settled.
            Part::Settled("bottom\n\n1\n2\n3\n4\n5\n6\n7\nend theirs\n".into()),
        ]
    );
    let read = |side: &Option<Side>| {
        String::from_utf8(repo.read(side.as_ref().unwrap().id, 100).unwrap()).unwrap()
    };
    assert!(read(&text.ours).starts_with("top\nours\n"));
    assert!(read(&text.theirs).starts_with("top\ntheirs\n"));
    assert!(read(&text.base).starts_with("top\nmiddle\n"));

    // A file about merge conflicts does not confuse it.
    assert_eq!(
        get("marks").parts.as_ref().unwrap()[..],
        [
            Part::Settled("<<<<<<< not a mark\n".into()),
            choice("x\n", "ours\n", "theirs\n"),
            Part::Settled("=======\n>>>>>>> none\n".into()),
        ]
    );
    let added = get("both added ü");
    assert_eq!(
        (&added.base, added.parts.as_ref().unwrap().len()),
        (&None, 2)
    );
    let binary = get("binary");
    assert_eq!((&binary.kind[..], &binary.parts), ("binary", &None));
    let here = get("deleted here");
    assert_eq!(
        (&here.kind[..], here.ours.is_none(), here.theirs.is_some()),
        ("modify/delete", true, true)
    );
    let there = get("deleted there");
    assert_eq!((there.ours.is_some(), there.theirs.is_none()), (true, true));
    let renamed = get("renamed");
    let name = |side: &Option<Side>| side.as_ref().unwrap().path.to_string();
    assert_eq!(renamed.paths.len(), 3);
    assert_eq!(
        [&renamed.base, &renamed.ours, &renamed.theirs].map(name),
        ["renamed", "renamed here", "renamed there"]
    );
    // It survives being sent to a screen.
    let sent = serde_json::to_string(&found).unwrap();
    assert_eq!(serde_json::from_str::<Conflicts>(&sent).unwrap(), found);
}

#[test]
fn conflicts_are_solved_by_choosing() {
    let edit = |name: &str, to: &str| Edit {
        path: path(name),
        to: Content::Bytes(to.into()),
    };
    let gone = |name: &str| Edit {
        path: path(name),
        to: Content::Gone,
    };
    for how in [How::Merge, How::Squash] {
        let lab = Lab::new();
        let work = fight(&lab);
        let repo = lab.import("code", &work);
        let by = person("Dana");
        let theirs = repo
            .entry(repo.find("side").unwrap(), &path("binary"))
            .unwrap();
        let mut edits = vec![
            edit("text", "top\nboth\nbottom\n"),
            edit("marks", "solved\n"),
            gone("deleted here"),
            edit("deleted there", "kept\n"),
            gone("renamed"),
            edit("renamed here", "one\n"),
            gone("renamed there"),
            Edit {
                path: path("binary"),
                to: Content::Known(theirs.kind, theirs.id),
            },
        ];
        let main = repo.find("main").unwrap();
        // One is missing.
        let solved = [Solved {
            at: None,
            edits: edits.clone(),
        }];
        let still = repo
            .merge(&merge(&repo, "side", how, &by, &solved))
            .unwrap();
        assert!(matches!(still, Merged::Conflicts(_)));
        assert_eq!(repo.find("main").unwrap(), main);

        edits.push(edit("both added ü", "both\n"));
        let sneaky = [Solved {
            at: None,
            edits: [edits.clone(), vec![edit("quiet", "changed")]].concat(),
        }];
        assert!(
            repo.merge(&merge(&repo, "side", how, &by, &sneaky))
                .is_err()
        );
        let solved = [Solved { at: None, edits }];
        let Merged::Done(done) = repo
            .merge(&merge(&repo, "side", how, &by, &solved))
            .unwrap()
        else {
            panic!()
        };
        let files = ask(
            &repo,
            ["ls-tree", "-r", "--name-only", "-z", &done.to_string()],
        );
        assert_eq!(
            files.trim_end_matches('\0').split('\0').collect::<Vec<_>>(),
            [
                "binary",
                "both added ü",
                "deleted there",
                "marks",
                "quiet",
                "renamed here",
                "text"
            ]
        );
        assert_eq!(ask(&repo, ["show", "main:text"]), "top\nboth\nbottom");
        assert_eq!(repo.entry(done, &path("binary")).unwrap().id, theirs.id);
        whole(&repo);
    }
}

#[test]
fn a_rebase_is_solved_commit_by_commit() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "base\n", "base");
    work.git(["checkout", "-q", "-b", "side"]);
    let first = work.save("a", "first\n", "first");
    work.save("other", "x\n", "in between");
    let second = work.save("a", "second\n", "second");
    work.git(["checkout", "-q", "main"]);
    work.save("a", "main\n", "main");
    let repo = lab.import("code", &work);
    let by = person("Dana");
    let answer = |at: Id, text: &str| Solved {
        at: Some(at),
        edits: vec![Edit {
            path: path("a"),
            to: Content::Bytes(text.into()),
        }],
    };

    let mut solved = Vec::new();
    for (commit, text) in [(first, "main and first\n"), (second, "main and second\n")] {
        let Merged::Conflicts(found) = repo
            .merge(&merge(&repo, "side", How::Rebase, &by, &solved))
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(found.at.unwrap().id, commit);
        assert_eq!(found.files[0].paths, [path("a")]);
        solved.push(answer(commit, text));
    }
    repo.merge(&merge(&repo, "side", How::Rebase, &by, &solved))
        .unwrap();
    assert_eq!(
        ask(&repo, ["log", "--format=%s", "-3", "main"]),
        "second\nin between\nfirst"
    );
    assert_eq!(ask(&repo, ["show", "main:a"]), "main and second");
    assert_eq!(ask(&repo, ["show", "main~2:a"]), "main and first");
}

#[test]
fn merges_that_cannot_be() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    work.git(["checkout", "-q", "--orphan", "alone"]);
    work.save("b", "b", "alone");
    work.git(["checkout", "-q", "-b", "side", &one.to_string()]);
    let side = work.save("a", "c", "side");
    let repo = lab.import("code", &work);
    let by = person("Dana");
    for how in HOWS {
        assert_eq!(
            repo.merge(&merge(&repo, "alone", how, &by, &[]))
                .unwrap_err(),
            Error::Unrelated
        );
        let old = Merge {
            seen: side,
            ..merge(&repo, "side", how, &by, &[])
        };
        assert_eq!(
            repo.merge(&old).unwrap_err(),
            Error::Changed {
                name: "main".into(),
                now: Some(one)
            }
        );
    }
    assert_eq!(repo.find("main").unwrap(), one);
}

#[test]
fn only_one_of_two_merges_at_once_happens() {
    let lab = Lab::new();
    let work = lab.work("work");
    let base = work.save("a", "a", "base");
    for n in 0..4 {
        work.git([
            "checkout",
            "-q",
            "-b",
            &format!("side{n}"),
            &base.to_string(),
        ]);
        work.save(&format!("s{n}"), "x", &format!("side {n}"));
    }
    let repo = lab.import("code", &work);
    let by = person("Dana");
    let results: Vec<_> = std::thread::scope(|threads| {
        let start = |n: usize| {
            let merge = merge(&repo, &format!("side{n}"), How::Merge, &by, &[]);
            let repo = &repo;
            threads.spawn(move || repo.merge(&merge))
        };
        let all: Vec<_> = (0..4).map(start).collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
    assert!(
        results
            .iter()
            .all(|r| matches!(r, Ok(Merged::Done(_)) | Err(Error::Changed { .. }))),
        "{results:?}"
    );
    whole(&repo);
}
