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
        turned: false,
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
            edits: edits.clone(),
            ..Solved::default()
        }];
        let still = repo
            .merge(&merge(&repo, "side", how, &by, &solved))
            .unwrap();
        assert!(matches!(still, Merged::Conflicts(_)));
        assert_eq!(repo.find("main").unwrap(), main);

        edits.push(edit("both added ü", "both\n"));
        let sneaky = [Solved {
            edits: [edits.clone(), vec![edit("quiet", "changed")]].concat(),
            ..Solved::default()
        }];
        assert!(
            repo.merge(&merge(&repo, "side", how, &by, &sneaky))
                .is_err()
        );
        let solved = [Solved {
            edits,
            ..Solved::default()
        }];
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
        ..Solved::default()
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

/// Nine lines, of which two can be others.
fn nine(four: &str, last: &str) -> String {
    format!("line 1\nline 2\nline 3\n{four}\nline 5\nline 6\nline 7\nline 8\n{last}\n")
}

/// Conflicts that Git describes with names and contents of its own: both sides
/// gave a file another name and changed the same line of it, a folder where the
/// other side has a file, a link where the other side has a text, links, a last
/// line without an end, and letters in an old encoding.
fn odd(lab: &Lab) -> Work {
    let long = nine("line 4", "line 9");
    let work = lab.work("work");
    work.write("moved", &long);
    work.write("gone", "g1\ng2\ng3\ng4\n");
    work.write("thing", "x\n");
    work.write("endless", "a\nb\nc");
    work.write("latin", b"caf\xe9\n2\n3\n4\nend\n");
    work.write("tool", "#!/bin/sh\necho one\n");
    work.git(["add", "-A"]);
    work.git(["update-index", "--chmod=+x", "tool"]);
    work.git(["commit", "-q", "-m", "base"]);
    work.git(["checkout", "-q", "-f", "-b", "side"]);
    work.git(["mv", "moved", "moved there"]);
    work.write("moved there", nine("line 4 theirs", "line 9 theirs"));
    work.git(["mv", "gone", "gone there"]);
    work.git(["rm", "-q", "thing"]);
    std::fs::create_dir(work.folder.join("thing")).unwrap();
    work.write("thing/inner", "in\n");
    work.write("endless", "a\nb\ntheirs");
    work.write("latin", b"caf\xe9 theirs\n2\n3\n4\nend\n");
    work.write("tool", "#!/bin/sh\necho theirs\n");
    work.write("kinds", "a text\n");
    std::os::unix::fs::symlink("theirs", work.folder.join("link")).unwrap();
    work.commit("side");
    work.git(["checkout", "-q", "-f", "main"]);
    work.git(["mv", "moved", "moved here"]);
    work.write("moved here", nine("line 4 ours", "line 9"));
    work.git(["rm", "-q", "gone"]);
    work.write("thing", "x changed\n");
    work.write("endless", "a\nb\nours");
    work.write("latin", b"caf\xe9 ours\n2\n3\n4\nend\n");
    work.write("tool", "#!/bin/sh\necho ours\n");
    std::os::unix::fs::symlink("somewhere", work.folder.join("kinds")).unwrap();
    std::os::unix::fs::symlink("ours", work.folder.join("link")).unwrap();
    work.commit("main");
    work
}

fn all(take: Take) -> Solved {
    Solved {
        rest: Some(take),
        ..Solved::default()
    }
}

/// Every file with what is in it.
fn files(repo: &Repo, commit: Id) -> Vec<(String, String)> {
    let names = ask(
        repo,
        [
            "-c",
            "core.quotepath=off",
            "ls-tree",
            "-r",
            "-z",
            "--format=%(objectmode) %(path)",
            &commit.to_string(),
        ],
    );
    let names = names.split('\0').filter(|name| !name.is_empty());
    let read = |line: &str| {
        let (_, name) = line.split_once(' ').unwrap();
        let entry = repo.entry(commit, &path(name)).unwrap();
        String::from_utf8_lossy(&repo.read(entry.id, 1000).unwrap()).into_owned()
    };
    names.map(|line| (line.to_owned(), read(line))).collect()
}

#[test]
fn a_side_is_taken_whatever_kind_of_conflict_it_is() {
    let lab = Lab::new();
    let work = odd(&lab);
    let by = person("Dana");
    for (take, turned) in [
        (Take::Ours, false),
        (Take::Theirs, false),
        (Take::Ours, true),
    ] {
        let repo = lab.import(&format!("{take:?} {turned}"), &work);
        let (main, side) = (repo.find("main").unwrap(), repo.find("side").unwrap());
        // Turned, the answers are about the other direction, and so is the
        // result.
        let into = if turned { "side" } else { "main" };
        let merge = Merge {
            into,
            seen: if turned { side } else { main },
            from: if turned { main } else { side },
            turned,
            ..merge(&repo, "side", How::Merge, &by, &[])
        };
        assert!(matches!(repo.merge(&merge).unwrap(), Merged::Conflicts(_)));
        let solved = [all(take)];
        let merge = Merge {
            solved: &solved,
            ..merge
        };
        let Merged::Done(done) = repo.merge(&merge).unwrap() else {
            panic!()
        };
        assert_eq!(repo.commit(done).unwrap().parents[0], merge.seen);
        let found = files(&repo, done);
        let found: Vec<_> = found.iter().map(|(a, b)| (&a[..], &b[..])).collect();
        let kept = format!("100644 thing~{main}");
        let ours = nine("line 4 ours", "line 9 theirs");
        let theirs = nine("line 4 theirs", "line 9 theirs");
        let expected = match take {
            Take::Ours => vec![
                ("100644 endless", "a\nb\nours"),
                ("120000 kinds", "somewhere"),
                ("100644 latin", "caf\u{fffd} ours\n2\n3\n4\nend\n"),
                ("120000 link", "ours"),
                // What only the other side changed is in it.
                ("100644 moved here", &ours[..]),
                // A folder has its name.
                ("100644 thing/inner", "in\n"),
                (&kept[..], "x changed\n"),
                ("100755 tool", "#!/bin/sh\necho ours\n"),
            ],
            _ => vec![
                ("100644 endless", "a\nb\ntheirs"),
                ("100644 gone there", "g1\ng2\ng3\ng4\n"),
                ("100644 kinds", "a text\n"),
                ("100644 latin", "caf\u{fffd} theirs\n2\n3\n4\nend\n"),
                ("120000 link", "theirs"),
                ("100644 moved there", &theirs[..]),
                ("100644 thing/inner", "in\n"),
                ("100755 tool", "#!/bin/sh\necho theirs\n"),
            ],
        };
        assert_eq!(found, expected, "{take:?}");
        whole(&repo);
    }
}

#[test]
fn a_file_that_both_renamed_shows_what_each_has() {
    let lab = Lab::new();
    let repo = lab.import("code", &odd(&lab));
    let (main, side) = (repo.find("main").unwrap(), repo.find("side").unwrap());
    let Check::Conflicts(found) = repo.check_merge(main, side, How::Merge, &[]).unwrap() else {
        panic!()
    };
    let get = |name: &str| {
        let mut all = found.files.iter();
        all.find(|c| c.paths.contains(&path(name))).unwrap()
    };
    let moved = get("moved here");
    let real = |commit, name| repo.entry(commit, &path(name)).unwrap().id;
    assert_eq!(moved.ours.as_ref().unwrap().id, real(main, "moved here"));
    assert_eq!(moved.theirs.as_ref().unwrap().id, real(side, "moved there"));
    let choice = |base: &str, ours: &str, theirs: &str| Part::Choice {
        base: base.into(),
        ours: ours.into(),
        theirs: theirs.into(),
    };
    assert_eq!(
        moved.parts.as_ref().unwrap()[..],
        [
            Part::Settled("line 1\nline 2\nline 3\n".into()),
            choice("line 4\n", "line 4 ours\n", "line 4 theirs\n"),
            Part::Settled("line 5\nline 6\nline 7\nline 8\nline 9 theirs\n".into()),
        ]
    );
    assert_eq!(
        get("endless").parts.as_ref().unwrap()[1],
        choice("c", "ours", "theirs"),
    );
    // Nothing could be written back as it was.
    assert_eq!(get("latin").parts, None);
    assert_eq!(get("link").parts, None);
}

#[test]
fn one_side_or_both_for_a_file_and_the_rest_at_once() {
    let lab = Lab::new();
    let repo = lab.import("code", &fight(&lab));
    let by = person("Dana");
    let solved = |takes: &[(&str, Take)], rest| {
        [Solved {
            takes: takes
                .iter()
                .map(|(name, take)| (path(name), *take))
                .collect(),
            rest,
            ..Solved::default()
        }]
    };
    let try_it = |solved: &[Solved]| repo.merge(&merge(&repo, "side", How::Merge, &by, solved));
    // Something is still open, something is not in conflict, and there is no
    // both of what is no text.
    let some = solved(&[("text", Take::Both)], None);
    assert!(matches!(try_it(&some).unwrap(), Merged::Conflicts(_)));
    let sneaky = solved(&[("quiet", Take::Ours)], Some(Take::Ours));
    assert!(matches!(try_it(&sneaky), Err(Error::BadInput { .. })));
    let no_text = solved(&[("binary", Take::Both)], Some(Take::Ours));
    assert!(matches!(try_it(&no_text), Err(Error::BadInput { .. })));

    let some = solved(
        &[
            ("text", Take::Both),
            ("both added ü", Take::Both),
            // Any of its names will do.
            ("renamed", Take::Theirs),
            ("deleted there", Take::Theirs),
        ],
        Some(Take::Ours),
    );
    let Merged::Done(done) = try_it(&some).unwrap() else {
        panic!()
    };
    let found = files(&repo, done);
    let found: Vec<_> = found.iter().map(|(a, b)| (&a[7..], &b[..])).collect();
    assert_eq!(
        found,
        [
            ("binary", "\0ours"),
            ("both added ü", "same\nours\ntheirs\n"),
            ("marks", "<<<<<<< not a mark\nours\n=======\n>>>>>>> none\n"),
            ("quiet", "no conflict\n"),
            ("renamed there", "one\ntwo\nthree\nfour\nfive\n"),
            (
                "text",
                "top\nours\ntheirs\nbottom\n\n1\n2\n3\n4\n5\n6\n7\nend theirs\n"
            ),
        ]
    );
    whole(&repo);
}

/// Contents that are not there would leave a folder that points at nothing.
#[test]
fn an_answer_with_contents_that_do_not_exist_is_refused() {
    let lab = Lab::new();
    let repo = lab.import("code", &fight(&lab));
    let by = person("Dana");
    let main = repo.find("main").unwrap();
    for id in ["1".repeat(40), main.to_string()] {
        let solved = [Solved {
            edits: vec![Edit {
                path: path("binary"),
                to: Content::Known(EntryKind::File, id.parse().unwrap()),
            }],
            rest: Some(Take::Ours),
            ..Solved::default()
        }];
        assert!(
            repo.merge(&merge(&repo, "side", How::Merge, &by, &solved))
                .is_err()
        );
        assert_eq!(repo.find("main").unwrap(), main);
    }
    whole(&repo);
}

/// Thousands of files in conflict are named at once, and only some are read.
#[test]
fn very_many_conflicts_are_taken_apart_in_pages() {
    let lab = Lab::new();
    let work = lab.work("work");
    let all_at_once = |text: &str| {
        for n in 0..1500 {
            work.write(&format!("f{n:04}"), format!("top\n{text}\n"));
        }
        work.commit(text);
    };
    all_at_once("base");
    work.git(["checkout", "-q", "-b", "side"]);
    all_at_once("theirs");
    work.git(["checkout", "-q", "main"]);
    all_at_once("ours");
    let repo = lab.import("code", &work);
    let (main, side) = (repo.find("main").unwrap(), repo.find("side").unwrap());
    let within = |within| repo.check_merge_within(main, side, How::Merge, &[], within);
    let Check::Conflicts(found) = within(10..13).unwrap() else {
        panic!()
    };
    assert_eq!(found.files.len(), 1500);
    let cut = |c: &Conflict| c.parts.is_some();
    let cut: Vec<_> = (0..1500).filter(|n| cut(&found.files[*n])).collect();
    assert_eq!(cut, [10, 11, 12]);

    // And one short answer is enough for all of them.
    let by = person("Dana");
    let solved = [Solved {
        takes: vec![(path("f0700"), Take::Both)],
        rest: Some(Take::Theirs),
        ..Solved::default()
    }];
    let start = std::time::Instant::now();
    let merged = repo.merge(&merge(&repo, "side", How::Merge, &by, &solved));
    let Merged::Done(done) = merged.unwrap() else {
        panic!()
    };
    println!("1,500 conflicts were solved in {:?}", start.elapsed());
    let read = |name: &str| {
        let id = repo.entry(done, &path(name)).unwrap().id;
        String::from_utf8(repo.read(id, 100).unwrap()).unwrap()
    };
    assert_eq!(read("f0700"), "top\nours\ntheirs\n");
    assert_eq!(read("f1499"), "top\ntheirs\n");
}
