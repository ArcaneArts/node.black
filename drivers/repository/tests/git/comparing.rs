//! What changed, held against `git diff`.

use crate::support::*;
use nbk_repository::git::*;
use std::fmt::Write;

/// Draws hunks the way `git diff` prints them.
fn printed(diff: &FileDiff) -> String {
    let Shown::Lines { hunks, .. } = &diff.shown else {
        panic!("{diff:?}");
    };
    let mut out = String::new();
    for hunk in hunks {
        let count = |not: LineKind| hunk.lines.iter().filter(|l| l.kind != not).count();
        let range = |start: u32, count: usize| match count {
            0 => format!("{},0", start - 1),
            1 => start.to_string(),
            _ => format!("{start},{count}"),
        };
        let (old, new) = (
            range(hunk.old, count(LineKind::Added)),
            range(hunk.new, count(LineKind::Removed)),
        );
        let heading = if hunk.heading.is_empty() {
            String::new()
        } else {
            format!(" {}", hunk.heading)
        };
        writeln!(out, "@@ -{old} +{new} @@{heading}").unwrap();
        for line in &hunk.lines {
            let mark = match line.kind {
                LineKind::Same => ' ',
                LineKind::Added => '+',
                LineKind::Removed => '-',
            };
            writeln!(out, "{mark}{}", line.text).unwrap();
            if line.open {
                out += "\\ No newline at end of file\n";
            }
        }
    }
    out
}

/// What Git prints, from the first hunk on.
fn git_diff(repo: &Repo, old: Id, new: Id) -> String {
    let out = ask(
        repo,
        ["diff", "--no-color", &old.to_string(), &new.to_string()],
    );
    out.find("@@")
        .map_or(String::new(), |at| out[at..].to_owned() + "\n")
}

/// Puts the new side together from the old one and the difference.
fn applied(old: &str, diff: &FileDiff) -> String {
    let Shown::Lines { hunks, more: false } = &diff.shown else {
        panic!("{diff:?}");
    };
    let old: Vec<&str> = old.split_inclusive('\n').collect();
    let (mut out, mut at) = (String::new(), 0);
    for hunk in hunks {
        while at + 1 < hunk.old as usize {
            out += old[at];
            at += 1;
        }
        for line in &hunk.lines {
            if line.kind != LineKind::Added {
                assert_eq!(old[at].trim_end_matches('\n'), line.text);
                assert_eq!(line.old, Some(at as u32 + 1));
                at += 1;
            }
            if line.kind != LineKind::Removed {
                assert_eq!(line.new, Some(out.matches('\n').count() as u32 + 1));
                out += &line.text;
                out += if line.open { "" } else { "\n" };
            }
        }
    }
    out + &old[at..].concat()
}

#[test]
fn a_thousand_changed_files_are_right() {
    let lab = Lab::new();
    let work = lab.work("work");
    let mut dice = Dice(4242);
    let words = [
        "fn main() {",
        "}",
        "",
        "    let x = 1;",
        "    return x;",
        "\tif a {",
        "    }",
        "end",
        "// note",
        "struct A;",
    ];
    let text = |dice: &mut Dice, lines: usize| {
        (0..lines)
            .map(|_| words[dice.roll(words.len())].to_owned())
            .collect::<Vec<_>>()
    };
    let mut pairs = Vec::new();
    for n in 0..1000 {
        let length = 1 + dice.roll(60);
        let old = text(&mut dice, length);
        let mut new = old.clone();
        for _ in 0..=dice.roll(5) {
            let at = dice.roll(new.len() + 1);
            match dice.roll(3) {
                0 if at < new.len() => drop(new.remove(at)),
                1 if at < new.len() => new[at] = format!("changed {n}"),
                _ => {
                    let more = 1 + dice.roll(4);
                    let more = text(&mut dice, more);
                    new.splice(at..at, more);
                }
            }
        }
        let end = |dice: &mut Dice| if dice.roll(5) == 0 { "" } else { "\n" };
        let whole = |lines: Vec<String>, end: &str| {
            if lines.is_empty() {
                String::new()
            } else {
                lines.join("\n") + end
            }
        };
        let (a, b) = (end(&mut dice), end(&mut dice));
        pairs.push((whole(old, a), whole(new, b)));
    }
    for (n, (old, _)) in pairs.iter().enumerate() {
        work.write(&format!("{n:04}"), old);
    }
    let one = work.commit("old");
    for (n, (_, new)) in pairs.iter().enumerate() {
        work.write(&format!("{n:04}"), new);
    }
    let two = work.commit("new");
    let repo = lab.import("code", &work);

    let same = pairs.iter().filter(|(a, b)| a == b).count();
    let changes = repo.changes(Some(one), two, 0, 2000).unwrap();
    assert_eq!(changes.total, 1000 - same);
    // All of Git's differences in one go.
    let git = ask(
        &repo,
        [
            "diff",
            "--no-color",
            "--no-renames",
            &one.to_string(),
            &two.to_string(),
        ],
    ) + "\n";
    let mut git: std::collections::HashMap<String, String> = git
        .split("diff --git a/")
        .skip(1)
        .map(|file| {
            (
                file[..4].to_owned(),
                file[file.find("@@").unwrap()..].to_owned(),
            )
        })
        .collect();
    let mut equal = 0;
    for file in &changes.files {
        let n: usize = file.path.to_string().parse().unwrap();
        let (old, new) = (file.old.map(|o| o.1), file.new.map(|o| o.1));
        let diff = repo.diff(old, new, &Draw::default()).unwrap();
        assert_eq!(applied(&pairs[n].0, &diff), pairs[n].1, "file {n}");
        assert_eq!(file.lines, Some((diff.added, diff.removed)));
        equal += usize::from(printed(&diff) == git.remove(&file.path.to_string()).unwrap());
    }
    // There can be more than one shortest way to say what changed. Git and we
    // pick the same one nearly always.
    let part = equal * 100 / changes.total;
    println!("{equal} of {} look exactly like Git's", changes.total);
    assert!(part >= 95, "only {part}% look like Git's");
}

#[test]
fn what_happened_to_each_file() {
    let lab = Lab::new();
    let work = lab.work("work");
    let long: String = (0..30).map(|n| format!("line {n}\n")).collect();
    for name in ["same", "changed", "gone", "ünïcode name", "exact copy"] {
        work.write(name, format!("{name}\n{long}"));
    }
    work.write("binary", b"a\0b");
    let one = work.commit("one");
    work.write("changed", format!("changed\n{long}more\n"));
    work.write("new", "new\n");
    work.write("binary", b"a\0c");
    std::fs::remove_file(work.folder.join("gone")).unwrap();
    std::fs::remove_file(work.folder.join("ünïcode name")).unwrap();
    work.write(
        "moved/with a tab\t",
        format!("ünïcode name\n{long}and more\n"),
    );
    #[cfg(unix)]
    {
        std::fs::remove_file(work.folder.join("exact copy")).unwrap();
        std::os::unix::fs::symlink("same", work.folder.join("exact copy")).unwrap();
    }
    let two = work.commit("two");
    let repo = lab.import("code", &work);

    let changes = repo.changes(Some(one), two, 0, 100).unwrap();
    let seen: Vec<_> = changes
        .files
        .iter()
        .map(|f| {
            (
                f.what,
                f.path.to_string(),
                f.was.as_ref().map(ToString::to_string),
                f.lines,
            )
        })
        .collect();
    let mut wanted = vec![
        (What::Changed, "binary".to_owned(), None, None),
        (What::Changed, "changed".into(), None, Some((1, 0))),
        (What::Removed, "gone".into(), None, Some((0, 31))),
        (
            What::Renamed,
            "moved/with a tab\t".into(),
            Some("ünïcode name".into()),
            Some((1, 0)),
        ),
        (What::Added, "new".into(), None, Some((1, 0))),
    ];
    if cfg!(unix) {
        wanted.insert(
            2,
            (What::Replaced, "exact copy".into(), None, Some((1, 31))),
        );
    }
    assert_eq!(seen, wanted);

    let page = repo.changes(Some(one), two, 1, 2).unwrap();
    assert_eq!(
        (page.total, &page.files[..]),
        (wanted.len(), &changes.files[1..3])
    );
    let first = repo.changes(None, one, 0, 100).unwrap();
    assert_eq!(first.total, 6);
    assert!(
        first
            .files
            .iter()
            .all(|f| f.what == What::Added && f.old.is_none())
    );
    assert_eq!(
        repo.changes(Some(two), two, 0, 100).unwrap(),
        Changes::default()
    );

    let binary = &changes.files[0];
    let diff = repo
        .diff(
            binary.old.map(|o| o.1),
            binary.new.map(|o| o.1),
            &Draw::default(),
        )
        .unwrap();
    assert_eq!(diff.shown, Shown::Binary);
}

#[test]
fn big_changes_are_cut_and_say_so() {
    let lab = Lab::new();
    let work = lab.work("work");
    let lines = |word: &str| {
        (0..50_000)
            .map(|n| format!("{word} {n}\n"))
            .collect::<String>()
    };
    work.write("long", lines("old"));
    work.write("wide", format!("{}\nsecond\n", "ä".repeat(100_000)));
    work.write("big", "x\n".repeat(2 << 20));
    let one = work.commit("one");
    work.write("long", lines("new"));
    work.write("wide", format!("{}\nsecond\n", "ö".repeat(100_000)));
    work.write("big", "y\n".repeat(2 << 20));
    let two = work.commit("two");
    let repo = lab.import("code", &work);
    let changes = repo.changes(Some(one), two, 0, 10).unwrap();
    let diff = |n: usize, draw: &Draw| {
        let file = &changes.files[n];
        repo.diff(file.old.map(|o| o.1), file.new.map(|o| o.1), draw)
            .unwrap()
    };
    assert_eq!(changes.files[0].lines, None);
    assert_eq!(diff(0, &Draw::default()).shown, Shown::TooBig);

    let long = diff(
        1,
        &Draw {
            lines: 500,
            ..Default::default()
        },
    );
    assert_eq!((long.added, long.removed), (50_000, 50_000));
    let Shown::Lines { hunks, more: true } = &long.shown else {
        panic!()
    };
    assert_eq!(hunks.iter().map(|h| h.lines.len()).sum::<usize>(), 500);

    let Shown::Lines { hunks, more: false } = diff(2, &Draw::default()).shown else {
        panic!()
    };
    assert_eq!(
        (
            hunks[0].lines[0].text.chars().count(),
            hunks[0].lines[0].cut
        ),
        (2000, true)
    );
    assert_eq!(
        (&hunks[0].lines[2].text[..], hunks[0].lines[2].cut),
        ("second", false)
    );
}

#[test]
fn spaces_can_be_ignored() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.write("a", "if x {\ny();\n}\n");
    let one = work.commit("one");
    work.write("a", "if x {\n    y();\n}\nz();\n");
    let two = work.commit("two");
    let repo = lab.import("code", &work);
    let id = |at| Some(repo.entry(at, &path("a")).unwrap().id);
    let diff = |ignore_spaces| {
        let diff = repo
            .diff(
                id(one),
                id(two),
                &Draw {
                    ignore_spaces,
                    ..Default::default()
                },
            )
            .unwrap();
        (diff.added, diff.removed)
    };
    assert_eq!((diff(false), diff(true)), ((2, 1), (1, 0)));
}

#[test]
fn a_comment_follows_its_line() {
    let lab = Lab::new();
    let work = lab.work("work");
    let old: Vec<String> = (1..=20).map(|n| format!("line {n}")).collect();
    let mut new = old.clone();
    new[9] = "line ten".into();
    new.remove(4);
    new.splice(0..0, ["top 1".to_owned(), "top 2".into()]);
    work.write("a", old.join("\n") + "\n");
    let one = work.commit("one");
    work.write("a", new.join("\n") + "\n");
    let two = work.commit("two");
    let repo = lab.import("code", &work);
    let id = |at| repo.entry(at, &path("a")).unwrap().id;
    let all: Vec<u32> = (0..=21).collect();
    let moved = repo.follow(id(one), id(two), &all).unwrap();
    for (line, moved) in all.into_iter().zip(moved) {
        let text = old.get((line as usize).wrapping_sub(1));
        let wanted = text
            .and_then(|t| new.iter().position(|n| n == t))
            .map(|at| at as u32 + 1);
        assert_eq!(moved, wanted, "line {line}");
    }
}

#[test]
fn what_a_branch_did_since_it_split() {
    let lab = Lab::new();
    let work = lab.work("work");
    let base = work.save("a", "a\n", "base");
    work.git(["checkout", "-q", "-b", "side"]);
    let side = work.save("side", "s\n", "side");
    work.git(["checkout", "-q", "main"]);
    let main = work.save("main", "m\n", "main");
    work.git(["checkout", "-q", "--orphan", "alone"]);
    let alone = work.save("b", "b\n", "alone");
    let repo = lab.import("code", &work);
    assert_eq!(repo.split(main, side).unwrap(), Some(base));
    assert_eq!(repo.split(main, alone).unwrap(), None);
    assert!(repo.is_part_of(base, side).unwrap());
    assert!(!repo.is_part_of(main, side).unwrap());
    let changes = repo
        .changes(repo.split(main, side).unwrap(), side, 0, 9)
        .unwrap();
    assert_eq!(
        changes
            .files
            .iter()
            .map(|f| f.path.to_string())
            .collect::<Vec<_>>(),
        ["side"]
    );
    // And the drawing is the one from Git.
    let file = &changes.files[0];
    let new = file.new.unwrap().1;
    let diff = repo.diff(None, Some(new), &Draw::default()).unwrap();
    assert_eq!(printed(&diff), "@@ -0,0 +1 @@\n+s\n");
    let blobs = (repo.entry(main, &path("main")).unwrap().id, new);
    let diff = repo
        .diff(Some(blobs.0), Some(blobs.1), &Draw::default())
        .unwrap();
    assert_eq!(printed(&diff), git_diff(&repo, blobs.0, blobs.1));
}
