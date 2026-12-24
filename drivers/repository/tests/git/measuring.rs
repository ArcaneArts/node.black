//! How long things take in a repository with a long history. Not a test: run it
//! by hand, and write down what else the computer was doing.
//!
//! ```text
//! cargo test -p nbk-repository --test git -- --ignored --nocapture measure
//! ```

use crate::support::*;
use nbk_repository::git::*;
use std::fmt::Write as _;
use std::io::Write as _;
use std::process::Stdio;
use std::time::Instant;

/// Fewer are quicker to make: `NBK_COMMITS=20000`.
fn commits() -> usize {
    let asked = std::env::var("NBK_COMMITS")
        .ok()
        .and_then(|n| n.parse().ok());
    asked.unwrap_or(100_000)
}

const FILES: usize = 5_000;

fn name(file: usize) -> String {
    format!("dir{}/sub{}/file{file}.rs", file % 40, file % 7)
}

/// Every commit changes one file. Every tenth is a merge.
fn long_history(work: &Work) {
    let mut import = git(&work.folder);
    let mut import = import
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = std::io::BufWriter::new(import.stdin.take().unwrap());
    let mut dice = Dice(11);
    let mut versions = vec![0; FILES];
    for n in 1..=commits() {
        let mut out = String::new();
        let person = format!("Person {} <p{}@example.com>", n % 50, n % 50);
        let message = format!("Commit number {n}\n\nSome words about it.\n");
        writeln!(
            out,
            "commit refs/heads/main\nmark :{n}\ncommitter {person} {} +0000",
            1_500_000_000 + n * 600
        )
        .unwrap();
        write!(out, "data {}\n{message}", message.len()).unwrap();
        if n > 1 {
            writeln!(out, "from :{}", n - 1).unwrap();
        }
        if n % 10 == 0 {
            writeln!(out, "merge :{}", n - 1 - dice.roll(n.min(8))).unwrap();
        }
        let files = if n == 1 {
            0..FILES
        } else {
            let f = dice.roll(FILES);
            f..f + 1
        };
        for file in files {
            versions[file] = n;
            let text: String = (0..40)
                .map(|l| {
                    format!(
                        "line {l} of {file}{}\n",
                        if l == n % 40 {
                            format!(" in {n}")
                        } else {
                            String::new()
                        }
                    )
                })
                .collect();
            writeln!(
                out,
                "M 100644 inline {}\ndata {}\n{text}",
                name(file),
                text.len()
            )
            .unwrap();
        }
        to.write_all(out.as_bytes()).unwrap();
    }
    drop(to);
    assert!(import.wait().unwrap().success());
}

#[test]
#[ignore = "run by hand"]
fn measure() {
    let lab = Lab::new();
    let work = lab.work("work");
    let start = Instant::now();
    long_history(&work);
    println!("making it: {:?}", start.elapsed());
    let start = Instant::now();
    let repo = lab.import("code", &work);
    println!(
        "import: {:?}, {} MB",
        start.elapsed(),
        repo.bytes().unwrap() / 1_000_000
    );

    let tip = repo.find("main").unwrap();
    let first = repo
        .log(&Log {
            from: vec![tip],
            limit: 50,
            ..Default::default()
        })
        .unwrap();
    let mut place = first.next.clone();
    for _ in 0..commits() / 5_000 {
        place = repo
            .log(&Log {
                limit: 500,
                after: place,
                ..Default::default()
            })
            .unwrap()
            .next;
    }
    let far: Id = ask(
        &repo,
        [
            "rev-list",
            &format!("--skip={}", commits() / 2),
            "-n1",
            "main",
        ],
    )
    .parse()
    .unwrap();
    let old = repo.find(&far.to_string()).unwrap();
    let file = path(&name(77));
    let time = |what: &str, job: &dyn Fn()| {
        let mut all: Vec<_> = (0..9)
            .map(|_| {
                let start = Instant::now();
                job();
                start.elapsed()
            })
            .collect();
        all.sort();
        println!("{what}: {:.1?} typical, {:.1?} slowest", all[4], all[8]);
    };
    time("find a branch and read its commit", &|| {
        drop(repo.commit(repo.find("main").unwrap()).unwrap())
    });
    time("list a folder of 40", &|| {
        drop(repo.folder_at(tip, &RepoPath::top(), 0, 100).unwrap())
    });
    time("open a file", &|| {
        drop(
            repo.read(repo.entry(tip, &file).unwrap().id, 100_000)
                .unwrap(),
        )
    });
    time("first 50 commits", &|| {
        drop(
            repo.log(&Log {
                from: vec![tip],
                limit: 50,
                ..Default::default()
            })
            .unwrap(),
        )
    });
    time("50 commits, a tenth further on", &|| {
        drop(
            repo.log(&Log {
                limit: 50,
                after: place.clone(),
                ..Default::default()
            })
            .unwrap(),
        )
    });
    time("history of a file", &|| {
        drop(repo.history(tip, &file, 0, 50).unwrap())
    });
    time("blame of a file", &|| {
        drop(repo.blame(tip, &file, 1, 100).unwrap())
    });
    let minute = std::time::Duration::from_secs(60);
    time("last change of 7 folders", &|| {
        drop(repo.last_changes(tip, &path("dir1"), minute).unwrap())
    });
    time("last change of the files in one", &|| {
        drop(repo.last_changes(tip, &path("dir1/sub1"), minute).unwrap())
    });
    time("ahead and behind by half of it", &|| {
        assert_eq!(repo.distance(old, tip).unwrap().1, 0)
    });
    time("compare with half of it, first 50 files", &|| {
        drop(repo.changes(Some(old), tip, 0, 50).unwrap())
    });
    time("search in 5,000 files", &|| {
        drop(
            repo.search(
                tip,
                &Search {
                    text: "in 99".into(),
                    limit: 100,
                    per_file: 5,
                    ..Default::default()
                },
            )
            .unwrap(),
        )
    });
    time("search messages", &|| {
        drop(
            repo.seek(&Seek {
                from: vec![tip],
                message: "number 99".into(),
                limit: 5,
                ..Default::default()
            })
            .unwrap(),
        )
    });
}
