//! Browsing: names, history, folders, files and blame.

use crate::support::*;
use nbk_repository::git::*;
use std::collections::BTreeSet;
use std::io::Read;

const MINUTE: std::time::Duration = std::time::Duration::from_secs(60);

/// Names that trip up programs that take Git's output apart.
const ODD: [&str; 9] = [
    "with spaces.txt",
    "ünïcode/日本語.md",
    "e\u{301} in two parts.txt",
    "-rf",
    "\"quoted\".txt",
    "tab\tand\nline.txt",
    "back\\slash",
    ":(glob)star*?[a].txt",
    "deep/er/and/deeper/file",
];

#[test]
fn an_empty_repository() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    assert_eq!(repo.default_branch().unwrap(), "main");
    assert_eq!(repo.branch("main").unwrap(), None);
    assert_eq!(
        repo.branches(&Branches {
            limit: 9,
            ..Default::default()
        })
        .unwrap(),
        (vec![], false)
    );
    assert_eq!(repo.tags().unwrap(), []);
    assert_eq!(
        repo.log(&Log {
            limit: 9,
            ..Default::default()
        })
        .unwrap(),
        LogPage::default()
    );
    for name in [
        "main",
        "HEAD",
        "",
        "nope",
        "refs/heads/main",
        "abcd",
        "-n",
        "main..x",
    ] {
        assert!(
            matches!(repo.find(name), Err(Error::NotFound { .. })),
            "{name}"
        );
    }
    repo.tidy(Tidy::Quick).unwrap();
    repo.tidy(Tidy::Full).unwrap();
    whole(&repo);
}

#[test]
fn no_main_branch() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let repo = lab.import("code", &work);
    repo.change(&[RefChange::branch("dev", None, Some(one))], "test")
        .unwrap();
    ask(&repo, ["update-ref", "-d", "refs/heads/main"]);
    assert_eq!(repo.default_branch().unwrap(), "main");
    assert!(repo.find("HEAD").is_err());
    let (branches, _) = repo
        .branches(&Branches {
            limit: 9,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        branches
            .iter()
            .map(|b| (&b.name[..], b.default))
            .collect::<Vec<_>>(),
        [("dev", false)]
    );
    repo.set_default_branch("dev").unwrap();
    assert_eq!(repo.find("HEAD").unwrap(), one);
}

#[test]
fn names_lead_to_commits() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    work.git(["tag", "light", &one.to_string()]);
    work.git([
        "tag",
        "-a",
        "heavy",
        "-m",
        "Version one\n\nWith notes",
        &one.to_string(),
    ]);
    work.git(["tag", "-a", "heavier", "-m", "tag of a tag", "heavy"]);
    work.git(["tag", "folder", "HEAD^{tree}"]);
    work.git(["branch", "feature/one", &one.to_string()]);
    work.git(["branch", "both", &one.to_string()]);
    work.git(["tag", "both", &two.to_string()]);
    let repo = lab.import("code", &work);

    for (name, id) in [
        ("main", two),
        ("HEAD", two),
        ("refs/heads/feature/one", one),
        ("feature/one", one),
        ("light", one),
        ("heavy", one),
        ("heavier", one),
        ("both", one),
        ("refs/tags/both", two),
        (&one.to_string(), one),
        (&two.short(), two),
    ] {
        assert_eq!(repo.find(name).unwrap(), id, "{name}");
    }
    assert!(matches!(repo.find("folder"), Err(Error::BadInput { .. })));
    // Not the start of a name, and not the way Git writes a range.
    for name in ["mai", "feature", "main~1", "main^", "@{0}", ":/one"] {
        assert!(repo.find(name).is_err(), "{name}");
    }

    let tags = repo.tags().unwrap();
    let heavy = tags.iter().find(|t| t.name == "heavy").unwrap();
    assert_eq!(heavy.message.as_deref(), Some("Version one\n\nWith notes"));
    assert_eq!(heavy.commit.as_ref().unwrap().id, one);
    assert_eq!(heavy.by.as_ref().unwrap().name, "Sam");
    let folder = tags.iter().find(|t| t.name == "folder").unwrap();
    assert_eq!((&folder.commit, &folder.message), (&None, &None));
}

#[test]
fn branches_with_ahead_and_behind() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "a", "one");
    for (branch, commits) in [("small", 1), ("big/one", 3), ("ünïcode", 2)] {
        work.git(["checkout", "-q", "-b", branch, "main"]);
        for n in 0..commits {
            work.save(&format!("{branch}{n}"), "x", branch);
        }
    }
    work.git(["checkout", "-q", "main"]);
    work.save("a", "b", "two");
    let repo = lab.import("code", &work);

    let which = Branches {
        against: repo.branch("main").unwrap(),
        limit: 10,
        ..Default::default()
    };
    let (all, more) = repo.branches(&which).unwrap();
    assert!(!more);
    assert_eq!(all.len(), 4);
    for branch in &all {
        let range = format!("main...{}", branch.name);
        let git = ask(&repo, ["rev-list", "--left-right", "--count", &range]);
        let ours = format!("{}\t{}", branch.behind.unwrap(), branch.ahead.unwrap());
        assert_eq!(ours, git, "{}", branch.name);
        let (ahead, behind) = repo
            .distance(which.against.unwrap(), branch.commit.id)
            .unwrap();
        assert_eq!((Some(ahead), Some(behind)), (branch.ahead, branch.behind));
    }
    let sorted = ask(
        &repo,
        [
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    );
    assert_eq!(
        all.iter()
            .map(|b| &b.name[..])
            .collect::<Vec<_>>()
            .join("\n"),
        sorted
    );

    let page = Branches {
        skip: 1,
        limit: 2,
        ..Default::default()
    };
    let (page, more) = repo.branches(&page).unwrap();
    assert_eq!(
        (page[0].name.clone(), page.len(), more),
        (all[1].name.clone(), 2, true)
    );
    let named = Branches {
        named: "ÜNÏ".into(),
        limit: 9,
        ..Default::default()
    };
    assert_eq!(repo.branches(&named).unwrap().0.len(), 1);
}

/// A history with branches, merges of two and of three, and two beginnings.
fn tangled(lab: &Lab) -> Work {
    let work = lab.work("work");
    let mut dice = Dice(7);
    work.save("start", "0", "start");
    work.git(["checkout", "-q", "--orphan", "other"]);
    work.save("other", "0", "another start");
    work.git(["checkout", "-q", "main"]);
    work.git([
        "merge",
        "-q",
        "--allow-unrelated-histories",
        "-m",
        "join",
        "other",
    ]);
    for n in 0..40 {
        let branch = format!("b{}", dice.roll(4));
        let exists = !work.git(["branch", "--list", &branch]).is_empty();
        match dice.roll(4) {
            0 if exists => {
                work.git(["checkout", "-q", "main"]);
                let time = format!("{} +0000", 1_700_100_000 + n * 60);
                let mut merge = git(&work.folder);
                merge
                    .env("GIT_COMMITTER_DATE", &time)
                    .env("GIT_AUTHOR_DATE", &time);
                text(
                    merge
                        .args(["merge", "-q", "--no-ff", "-m", "merge", &branch])
                        .output()
                        .unwrap(),
                );
            }
            1 if !exists => {
                work.git(["checkout", "-q", "-b", &branch, "main"]);
            }
            _ => {
                let on = if exists {
                    branch.clone()
                } else {
                    "main".into()
                };
                work.git(["checkout", "-q", &on]);
                work.write(&format!("{on}-{n}"), "x");
                work.commit_at(&format!("work {n}"), 1_700_100_000 + n * 60);
            }
        }
    }
    work.git(["checkout", "-q", "-B", "x", "main"]);
    for name in ["x1", "x2", "x3"] {
        work.git(["checkout", "-q", "-B", name, "main"]);
        work.write(name, name);
        work.commit_at(name, 1_700_200_000);
    }
    work.git(["checkout", "-q", "main"]);
    work.git(["merge", "-q", "-m", "octopus", "x1", "x2", "x3"]);
    work
}

#[test]
fn history_in_pages_is_the_same_as_in_one_go() {
    let lab = Lab::new();
    let work = tangled(&lab);
    let repo = lab.import("code", &work);
    let (branches, _) = repo
        .branches(&Branches {
            limit: 99,
            ..Default::default()
        })
        .unwrap();
    let from: Vec<_> = branches.iter().map(|b| b.commit.id).collect();
    let tips: Vec<_> = from.iter().map(Id::to_string).collect();
    let git = ask(
        &repo,
        ["rev-list", "--date-order"]
            .map(str::to_owned)
            .into_iter()
            .chain(tips),
    );
    let git: Vec<&str> = git.lines().collect();

    for limit in [1, 3, 7, 1000] {
        let mut rows = Vec::new();
        let mut which = Log {
            from: from.clone(),
            limit,
            ..Default::default()
        };
        loop {
            let page = repo.log(&which).unwrap();
            assert!(!page.rows.is_empty() && page.rows.len() <= limit);
            rows.extend(page.rows);
            // It has to survive being sent to a screen and back.
            let next = serde_json::to_string(&page.next).unwrap();
            which.after = serde_json::from_str(&next).unwrap();
            if which.after.is_none() {
                break;
            }
        }
        let seen: BTreeSet<_> = rows.iter().map(|r| r.commit.id.to_string()).collect();
        assert_eq!(
            seen,
            git.iter().map(|id| (*id).to_owned()).collect(),
            "pages of {limit}"
        );
        assert_eq!(
            rows.len(),
            git.len(),
            "a commit is there twice in pages of {limit}"
        );
        let place = |id: &Id| rows.iter().position(|r| r.commit.id == *id).unwrap();
        for row in &rows {
            assert!(
                row.commit
                    .parents
                    .iter()
                    .all(|p| place(p) > place(&row.commit.id))
            );
        }
        // The drawing says the same as the commits.
        let drawn: Vec<_> = rows
            .iter()
            .map(|r| (r.commit.id, r.lane, r.strands.clone()))
            .collect();
        let leads = graph_follow(&drawn);
        for row in &rows {
            let parents: BTreeSet<_> = row.commit.parents.iter().copied().collect();
            assert_eq!(leads[&row.commit.id], parents, "{}", row.commit.title);
        }
    }
}

fn graph_follow(rows: &[(Id, usize, Vec<Strand>)]) -> std::collections::HashMap<Id, BTreeSet<Id>> {
    let mut leads = std::collections::HashMap::new();
    for (at, (id, lane, strands)) in rows.iter().enumerate() {
        let mut found = BTreeSet::new();
        for strand in strands.iter().filter(|s| s.from == *lane) {
            let mut on = strand.to;
            for (next, next_lane, next_strands) in &rows[at + 1..] {
                if *next_lane == on {
                    found.insert(*next);
                    break;
                }
                on = next_strands
                    .iter()
                    .find(|s| s.from == on)
                    .expect("a line that ends nowhere")
                    .to;
            }
        }
        leads.insert(*id, found);
    }
    leads
}

#[test]
fn history_without_another_branch() {
    let lab = Lab::new();
    let work = lab.work("work");
    let base = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    let three = work.save("a", "c", "three");
    let repo = lab.import("code", &work);
    let which = Log {
        from: vec![three],
        without: vec![base],
        limit: 10,
        after: None,
    };
    let page = repo.log(&which).unwrap();
    assert_eq!(
        page.rows.iter().map(|r| r.commit.id).collect::<Vec<_>>(),
        [three, two]
    );
    assert_eq!(page.next, None);
}

#[test]
fn commits_say_what_git_says() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "A title\nthat goes on\n\nThe body\n\n  indented\n\nCo-authored-by: Claude <claude@example.com>");
    let empty = work.commit("");
    // Old and odd ones, which `git commit` would not make today.
    let folder = work.git(["rev-parse", "HEAD^{tree}"]);
    let raw = |text: &[u8]| {
        let file = lab.at("raw");
        std::fs::write(&file, text).unwrap();
        let args = ["hash-object", "-t", "commit", "-w", "--literally"];
        work.git(
            args.map(std::ffi::OsStr::new)
                .into_iter()
                .chain([file.as_os_str()]),
        )
    };
    let latin = [format!("tree {folder}\nauthor Ren").as_bytes(), b"\xe9 <rene@example.com> 1000000000 +0530\ncommitter X <x> 1 -0930\nencoding ISO-8859-1\n\ncaf\xe9"].concat();
    let latin = raw(&latin);
    let broken = raw(format!(
        "tree {folder}\nauthor No Address\ncommitter <> nonsense\n\n\n\nlate title\n"
    )
    .as_bytes());
    let signed = raw(format!("tree {folder}\nauthor A <a> 5 +0000\ncommitter A <a> 5 +0000\ngpgsig -----BEGIN X-----\n \n author Mallory <m> 1 +0000\n -----END X-----\n\nsigned\n").as_bytes());
    for (n, id) in [&latin, &broken, &signed].into_iter().enumerate() {
        work.git(["branch", &format!("odd{n}"), id]);
    }
    let repo = lab.empty("code");
    // Our own import would refuse some of these.
    text(
        git(&work.folder)
            .args(["push", "-q", "--all"])
            .arg(repo.folder())
            .output()
            .unwrap(),
    );

    let commit = repo.commit(one).unwrap();
    let show = |id: &str, format: &str| {
        ask(
            &repo,
            ["log", "-1", "--date=raw", &format!("--format={format}"), id],
        )
    };
    assert_eq!(commit.title, show(&one.to_string(), "%s"));
    assert_eq!(commit.title, "A title that goes on");
    assert_eq!(commit.body, show(&one.to_string(), "%b"));
    assert_eq!(commit.folder.to_string(), show(&one.to_string(), "%T"));
    assert_eq!(
        (commit.author.time, commit.author.offset),
        (1_700_000_000, 60)
    );
    assert_eq!(
        commit.message(),
        show(&one.to_string(), "%B").replace("A title\nthat", "A title that")
    );
    assert_eq!(repo.commit(empty).unwrap().title, "");

    let latin = repo.commit(latin.parse().unwrap()).unwrap();
    assert_eq!((&latin.author.name[..], &latin.title[..]), ("René", "café"));
    assert_eq!((latin.author.offset, latin.committer.offset), (330, -570));
    let broken = repo.commit(broken.parse().unwrap()).unwrap();
    assert_eq!(
        (&broken.author.name[..], &broken.title[..]),
        ("No Address", "late title")
    );
    let signed = repo.commit(signed.parse().unwrap()).unwrap();
    assert_eq!(
        (&signed.author.name[..], signed.author.time, signed.signed),
        ("A", 5, true)
    );
    assert_eq!((&signed.title[..], commit.signed), ("signed", false));
}

#[test]
fn folders_and_files_with_odd_names() {
    let lab = Lab::new();
    let work = lab.work("work");
    for (n, name) in ODD.iter().enumerate() {
        work.write(name, format!("contents {n}\n"));
    }
    work.write("empty", "");
    work.write("run.sh", "#!/bin/sh\n");
    work.git(["add", "-A"]);
    work.git(["update-index", "--chmod=+x", "run.sh"]);
    #[cfg(unix)]
    std::os::unix::fs::symlink("with spaces.txt", work.folder.join("link")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::PermissionsExt::set_mode(
        &mut std::fs::metadata(work.folder.join("run.sh"))
            .unwrap()
            .permissions(),
        0o755,
    );
    work.git(["-c", "core.fileMode=false", "add", "-A"]);
    text(
        git(&work.folder)
            .args(["commit", "-q", "-m", "odd"])
            .output()
            .unwrap(),
    );
    let repo = lab.import("code", &work);
    let at = repo.find("main").unwrap();

    // Everything Git lists, one by one.
    let mut out = git(repo.folder());
    let out = out
        .args(["ls-tree", "-r", "-l", "-z", "main"])
        .output()
        .unwrap()
        .stdout;
    let mut count = 0;
    for line in out.split(|b| *b == 0).filter(|l| !l.is_empty()) {
        let line = String::from_utf8(line.to_vec()).unwrap();
        let (about, name) = line.split_once('\t').unwrap();
        let about: Vec<_> = about.split_whitespace().collect();
        let name = if name.starts_with('"') {
            // A path as text says so when it starts with a quote.
            format!("\"{}\"", name.replace('"', "\\\""))
        } else {
            name.to_owned()
        };
        let entry = repo.entry(at, &path(&name)).unwrap();
        let kind = match about[0] {
            "100755" => EntryKind::Program,
            "120000" => EntryKind::Link,
            _ => EntryKind::File,
        };
        assert_eq!(
            (entry.kind, entry.id.to_string()),
            (kind, about[2].to_owned()),
            "{name}"
        );
        assert_eq!(entry.bytes.unwrap().to_string(), about[3]);
        assert_eq!(
            repo.read(entry.id, 1000).unwrap().len(),
            about[3].parse::<usize>().unwrap()
        );
        // Every question that hands a path to Git.
        let (past, more) = repo.history(at, &entry.path, 0, 10).unwrap();
        assert_eq!(
            (past.len(), more, &past[0].path),
            (1, false, &entry.path),
            "{name}"
        );
        let blame = repo.blame(at, &entry.path, 1, 10).unwrap();
        assert_eq!(
            blame.parts.len(),
            usize::from(entry.bytes != Some(0)),
            "{name}"
        );
        assert!(
            blame
                .parts
                .iter()
                .all(|p| p.path == entry.path && p.commit == at),
            "{name}"
        );
        count += 1;
    }
    assert_eq!(count, ODD.len() + 2 + usize::from(cfg!(unix)));
    assert_eq!(repo.files(at, "", 1000).unwrap().len(), count);
    assert_eq!(
        repo.files(at, "DEEP file", 1000).unwrap(),
        [path("deep/er/and/deeper/file")]
    );

    let top = repo.folder_at(at, &RepoPath::top(), 0, 3).unwrap();
    assert_eq!(top.total, count);
    let kinds: Vec<_> = top
        .entries
        .iter()
        .map(|e| (&e.name[..], e.kind == EntryKind::Folder))
        .collect();
    assert_eq!(
        kinds,
        [
            ("deep", true),
            ("ünïcode", true),
            ("\"\\\"quoted\\\".txt\"", false)
        ]
    );
    let rest = repo.folder_at(at, &RepoPath::top(), 3, 1000).unwrap();
    assert_eq!(rest.entries.len(), count - 3);

    let last = repo.last_changes(at, &RepoPath::top(), MINUTE).unwrap();
    assert_eq!(last.len(), count);
    assert!(last.values().all(|id| *id == at));

    for (name, error) in [("nope", "not found"), ("with spaces.txt/x", "not found")] {
        let e = repo.entry(at, &path(name)).unwrap_err();
        assert!(e.to_string().contains(error), "{e}");
    }
    assert!(repo.folder_at(at, &path("empty"), 0, 9).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn names_that_are_not_unicode() {
    use std::os::unix::ffi::OsStrExt;
    let lab = Lab::new();
    let work = lab.work("work");
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.txt");
    std::fs::write(work.folder.join(name), "old\n").unwrap();
    let at = work.commit("old");
    let repo = lab.import("code", &work);
    let entry = &repo.folder_at(at, &RepoPath::top(), 0, 9).unwrap().entries[0];
    assert_eq!(entry.name, "\"caf\\351.txt\"");
    let again = path(&entry.path.to_string());
    assert_eq!(repo.entry(at, &again).unwrap().bytes, Some(4));
    assert_eq!(repo.history(at, &again, 0, 9).unwrap().0.len(), 1);
    assert_eq!(repo.blame(at, &again, 1, 9).unwrap().parts[0].path, again);
}

#[test]
fn names_that_are_not_unicode_can_be_read_from_history() {
    let lab = Lab::new();
    let work = lab.work("work");
    let blob = work.save("a", "old\n", "a");
    let blob = work.git(["rev-parse", &format!("{blob}:a")]);
    // Not every disk can hold such a name, but every repository can.
    let list = [format!("100644 blob {blob}\t").as_bytes(), b"caf\xe9.txt\0"].concat();
    std::fs::write(lab.at("list"), list).unwrap();
    let mut make = git(&work.folder);
    make.args(["mktree", "-z"])
        .stdin(std::fs::File::open(lab.at("list")).unwrap());
    let folder = text(make.output().unwrap());
    let commit = work.git(["commit-tree", "-m", "odd", &folder]);
    work.git(["branch", "odd", &commit]);
    let repo = lab.import("code", &work);
    let at = repo.find("odd").unwrap();
    let entry = &repo.folder_at(at, &RepoPath::top(), 0, 9).unwrap().entries[0];
    let again = path(&entry.path.to_string());
    assert_eq!(entry.name, "\"caf\\351.txt\"");
    assert_eq!(repo.entry(at, &again).unwrap().bytes, Some(4));
    assert_eq!(repo.history(at, &again, 0, 9).unwrap().0.len(), 1);
    assert_eq!(repo.blame(at, &again, 1, 9).unwrap().parts[0].path, again);
}

#[test]
fn a_file_is_followed_through_renames() {
    let lab = Lab::new();
    let work = lab.work("work");
    let text: String = (0..40).map(|n| format!("line {n}\n")).collect();
    let one = work.save("old name.txt", &text, "one");
    let two = work.save(
        "old name.txt",
        text.replace("line 7\n", "line seven\n"),
        "two",
    );
    work.save("unrelated", "x", "elsewhere");
    std::fs::create_dir(work.folder.join("new")).unwrap();
    work.git(["mv", "old name.txt", "new/näme.txt"]);
    let three = work.commit("three");
    let four = work.save(
        "new/näme.txt",
        text.replace("line 7\n", "line 7!\n"),
        "four",
    );
    let repo = lab.import("code", &work);

    let (past, more) = repo.history(four, &path("new/näme.txt"), 0, 10).unwrap();
    let names: Vec<_> = past
        .iter()
        .map(|p| (p.commit.id, p.path.to_string()))
        .collect();
    let (old, new) = ("old name.txt".to_owned(), "new/näme.txt".to_owned());
    assert_eq!(
        names,
        [
            (four, new.clone()),
            (three, new.clone()),
            (two, old.clone()),
            (one, old.clone())
        ]
    );
    assert!(!more);
    let (page, more) = repo.history(four, &path("new/näme.txt"), 1, 2).unwrap();
    assert_eq!((page.len(), page[0].commit.id, more), (2, three, true));

    let blame = repo.blame(four, &path("new/näme.txt"), 5, 6).unwrap();
    let parts: Vec<_> = blame
        .parts
        .iter()
        .map(|p| (p.line, p.count, p.commit, p.path.to_string()))
        .collect();
    assert_eq!(
        parts,
        [
            (5, 3, one, old.clone()),
            (8, 1, four, new.clone()),
            (9, 2, one, old.clone())
        ]
    );
    let (before, name) = blame.parts[1].before.clone().unwrap();
    assert_eq!((before, name.to_string()), (three, new));
    assert_eq!(blame.commits.len(), 2);
    assert_eq!(
        repo.blame(four, &path("new/näme.txt"), 41, 5).unwrap(),
        Blame::default()
    );
    assert_eq!(
        repo.blame(four, &path("new/näme.txt"), 39, u32::MAX)
            .unwrap()
            .parts[0]
            .count,
        2
    );
}

#[test]
fn blame_of_a_busy_file_is_what_git_says() {
    let lab = Lab::new();
    let work = lab.work("work");
    let mut dice = Dice(99);
    let mut lines: Vec<String> = (0..60).map(|n| format!("line {n}")).collect();
    for round in 0..25 {
        for _ in 0..4 {
            let at = dice.roll(lines.len());
            match dice.roll(3) {
                0 => drop(lines.remove(at)),
                1 => lines.insert(at, format!("new in {round} at {at}")),
                _ => lines[at] = format!("changed in {round}"),
            }
        }
        work.save("busy", lines.join("\n") + "\n", &format!("round {round}"));
    }
    let repo = lab.import("code", &work);
    let at = repo.find("main").unwrap();
    let blame = repo.blame(at, &path("busy"), 1, u32::MAX).unwrap();
    let ours = blame
        .parts
        .iter()
        .flat_map(|p| (0..p.count).map(move |n| (p.commit, p.was + n, p.line + n)));
    let git = ask(&repo, ["blame", "--line-porcelain", "main", "--", "busy"]);
    let git: Vec<_> = git
        .lines()
        .filter_map(|l| {
            let words: Vec<_> = l.split(' ').collect();
            let id = words[0].parse::<Id>().ok()?;
            Some((id, words[1].parse().ok()?, words[2].parse().ok()?))
        })
        .collect();
    assert_eq!(ours.collect::<Vec<(Id, u32, u32)>>(), git);
}

#[test]
fn the_last_change_of_everything_in_a_folder() {
    let lab = Lab::new();
    let work = tangled(&lab);
    work.write("src/deep/a", "1");
    work.write("src/b", "1");
    work.commit("add src");
    work.write("src/deep/a", "2");
    work.commit("change a");
    // Two versions of one file, and the merge keeps the older one.
    work.git(["checkout", "-q", "-b", "loses"]);
    work.save("src/b", "theirs", "a newer version that nobody took");
    work.git(["checkout", "-q", "main"]);
    work.save("src/deep/a", "3", "something else");
    work.git(["merge", "-q", "-s", "ours", "-m", "keep ours", "loses"]);
    let repo = lab.import("code", &work);
    let at = repo.find("main").unwrap();
    for folder in ["", "src", "src/deep"] {
        let folder = path(folder);
        let last = repo.last_changes(at, &folder, MINUTE).unwrap();
        let listed = repo.folder_at(at, &folder, 0, 1000).unwrap();
        assert_eq!(last.len(), listed.total);
        for entry in listed.entries {
            let name = entry.path.to_string();
            let git = ask(&repo, ["log", "-1", "--format=%H", "main", "--", &name]);
            assert_eq!(last[&entry.name].to_string(), git, "{name}");
        }
    }
    // Out of time is not an error.
    assert!(
        repo.last_changes(at, &RepoPath::top(), Default::default())
            .unwrap()
            .is_empty()
    );
    assert!(repo.last_changes(at, &path("nope"), MINUTE).is_err());
}

#[test]
fn huge_files_are_streamed() {
    let lab = Lab::new();
    let work = lab.work("work");
    let size = 80 * 1024 * 1024;
    let mut contents = vec![b'x'; size];
    contents[size / 2] = b'y';
    work.save("huge.bin", &contents, "huge");
    let repo = lab.import("code", &work);
    let entry = repo
        .entry(repo.find("main").unwrap(), &path("huge.bin"))
        .unwrap();
    assert_eq!(entry.bytes, Some(size as u64));
    let refused = repo.read(entry.id, 1000).unwrap_err();
    assert_eq!(
        refused,
        Error::TooBig {
            what: entry.id.to_string(),
            bytes: size as u64,
            limit: 1000
        }
    );

    let mut stream = repo.stream(entry.id).unwrap();
    let (mut at, mut part) = (0, vec![0; 1 << 20]);
    loop {
        let read = stream.read(&mut part).unwrap();
        if read == 0 {
            break;
        }
        assert!(part[..read] == contents[at..at + read]);
        at += read;
    }
    assert_eq!(at, size);
    // Stopping early is fine.
    drop(repo.stream(entry.id).unwrap());
}

#[test]
fn submodules_point_elsewhere() {
    let lab = Lab::new();
    let library = lab.work("library");
    let inside = library.save("lib.rs", "", "library");
    let work = lab.work("work");
    work.save("a", "a", "one");
    let from = library.folder.display().to_string();
    work.git([
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
        &from,
        "libs/a b",
    ]);
    work.commit("add library");
    let repo = lab.import("code", &work);
    let at = repo.find("main").unwrap();
    let entry = repo.entry(at, &path("libs/a b")).unwrap();
    assert_eq!(
        (entry.kind, entry.id, entry.bytes),
        (EntryKind::Submodule, inside, None)
    );
    assert_eq!(
        repo.submodules(at).unwrap(),
        [Submodule {
            path: path("libs/a b"),
            from
        }]
    );
    assert_eq!(repo.folder_at(at, &path("libs"), 0, 9).unwrap().total, 1);
    assert!(repo.entry(at, &path("libs/a b/lib.rs")).is_err());
    let changes = repo
        .changes(repo.commit(at).unwrap().parents.first().copied(), at, 0, 9)
        .unwrap();
    assert_eq!((changes.total, changes.files[1].lines), (2, Some((0, 0))));
    assert!(repo.blame(at, &path("libs/a b"), 1, 1).is_err());
    whole(&repo);
}

#[test]
fn one_open_repository_keeps_up_with_many_pushes() {
    let lab = Lab::new();
    let work = lab.work("work");
    let repo = lab.empty("code");
    let to = repo.folder().display().to_string();
    let mut ids = Vec::new();
    // More packs than gitoxide makes room for by itself.
    for n in 0..45 {
        ids.push(work.save("a", n.to_string(), &format!("commit {n}")));
        let push = [
            "-c",
            "gc.auto=0",
            "push",
            "-q",
            "--receive-pack=git -c receive.unpackLimit=1 -c receive.autogc=false receive-pack",
            &to,
            "main",
        ];
        work.git(push);
        assert_eq!(repo.commit(ids[n]).unwrap().title, format!("commit {n}"));
    }
    let packs = || {
        let files = std::fs::read_dir(repo.folder().join("objects/pack")).unwrap();
        files
            .filter(|f| {
                f.as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|e| e == "pack")
            })
            .count()
    };
    assert_eq!(packs(), 45);
    for how in [Tidy::Quick, Tidy::Full] {
        repo.tidy(how).unwrap();
        assert_eq!(packs(), 1, "{how:?}");
        for (n, id) in ids.iter().enumerate() {
            let commit = repo.commit(*id).unwrap();
            assert_eq!(commit.title, format!("commit {n}"));
            let entry = repo.entry(*id, &path("a")).unwrap();
            assert_eq!(repo.read(entry.id, 10).unwrap(), n.to_string().as_bytes());
        }
    }
    whole(&repo);
}

#[test]
fn tidying_keeps_what_no_branch_leads_to() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    let repo = lab.import("code", &work);
    repo.change(&[RefChange::branch("main", Some(two), Some(one))], "back")
        .unwrap();
    std::fs::remove_dir_all(repo.folder().join("logs")).unwrap();
    repo.tidy(Tidy::Full).unwrap();
    repo.tidy(Tidy::Full).unwrap();
    let repo = Git::default().open(repo.folder()).unwrap();
    assert_eq!(repo.commit(two).unwrap().title, "two");
    repo.change(&[RefChange::branch("main", Some(one), Some(two))], "undo")
        .unwrap();
    whole(&repo);
}
