//! Finding things in code and in history, and archives.

use crate::support::*;
use nbk_repository::git::*;
use std::io::Read;

fn look(text: &str) -> Search {
    Search {
        text: text.into(),
        limit: 100,
        per_file: 100,
        ..Default::default()
    }
}

fn lines(found: &Found) -> Vec<String> {
    let line = |f: &Matches, l: &FoundLine| format!("{}:{}:{}", f.path, l.line, l.at);
    found
        .files
        .iter()
        .flat_map(|f| f.lines.iter().map(move |l| line(f, l)))
        .collect()
}

#[test]
fn text_in_files() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.write(
        "src/main.rs",
        "fn main() {\n    say(\"Hello\");\n}\n// hello again, hello\n",
    );
    work.write("src/deep/other.rs", "// Größe: hello\n");
    work.write(
        "notes with spaces.md",
        "says hello\nhelloes\n[hello] (a.b)\n",
    );
    work.write("binary", b"hello\0");
    work.write(
        "wide",
        format!("{}hello{}\n", "ä".repeat(5000), "ö".repeat(5000)),
    );
    let one = work.commit("one");
    work.save("src/main.rs", "", "two");
    let repo = lab.import("code", &work);

    let found = repo.search(one, &look("hello")).unwrap();
    assert!(!found.more);
    assert_eq!(
        lines(&found),
        [
            "notes with spaces.md:1:5",
            "notes with spaces.md:2:0",
            "notes with spaces.md:3:1",
            "src/deep/other.rs:1:10",
            "src/main.rs:2:9",
            "src/main.rs:4:3",
            "wide:1:50",
        ]
    );
    // Of an endless line, the part that matters.
    let wide = &found.files[3].lines[0];
    assert_eq!(wide.text.chars().count(), 300);
    assert!(
        wide.text
            .chars()
            .skip(wide.at)
            .collect::<String>()
            .starts_with("hello")
    );

    let with = |change: fn(&mut Search)| {
        let mut search = look("hello");
        change(&mut search);
        lines(&repo.search(one, &search).unwrap()).len()
    };
    assert_eq!(with(|s| s.exact = true), 6);
    assert_eq!(with(|s| s.word = true), 6);
    assert_eq!(with(|s| s.per_file = 1), 4);
    assert_eq!(with(|s| s.inside = vec!["src/**/*.rs".into()]), 3);
    assert_eq!(
        with(|s| s.inside = vec!["src/*.rs".into(), "*.md".into()]),
        5
    );
    assert_eq!(with(|s| s.text = "a.b".into()), 1);
    assert_eq!(
        with(|s| {
            s.text = "h.l+o( a|e)".into();
            s.pattern = true
        }),
        2
    );
    assert_eq!(with(|s| s.text = "-e".into()), 0);
    assert_eq!(with(|s| s.text = "nowhere".into()), 0);

    let page = repo
        .search(
            one,
            &Search {
                skip: 2,
                limit: 3,
                ..look("hello")
            },
        )
        .unwrap();
    assert_eq!(
        (lines(&page), page.more),
        (lines(&found)[2..5].to_vec(), true)
    );
    assert!(matches!(
        repo.search(
            one,
            &Search {
                pattern: true,
                ..look("(")
            }
        ),
        Err(Error::BadInput { .. })
    ));
    for bad in ["", " ", "a\nb", "a\0b"] {
        assert!(
            matches!(repo.search(one, &look(bad)), Err(Error::BadInput { .. })),
            "{bad:?}"
        );
    }
}

#[test]
fn capital_letters_outside_english() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "die GRÖSSE zählt\n", "one");
    let repo = lab.import("code", &work);
    assert_eq!(
        lines(&repo.search(one, &look("größe")).unwrap()),
        Vec::<String>::new()
    );
    assert_eq!(
        lines(&repo.search(one, &look("ZÄHLT")).unwrap()),
        ["a:1:11"]
    );
}

#[test]
fn history() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "let limit = 10;\n", "Add the limit");
    let two = work.save("b", "x\n", "Something else (limit)");
    let three = work.save("a", "let other = 10;\n", "Rename it");
    work.git(["config", "user.name", "unused"]);
    let repo = lab.import("code", &work);
    let find = |change: &dyn Fn(&mut Seek)| {
        let mut seek = Seek {
            from: vec![three],
            limit: 10,
            ..Default::default()
        };
        change(&mut seek);
        let (found, more) = repo.seek(&seek).unwrap();
        (found.iter().map(|c| c.id).collect::<Vec<_>>(), more)
    };
    assert_eq!(find(&|_| {}), (vec![three, two, one], false));
    assert_eq!(
        find(&|s| s.message = "LIMIT".into()),
        (vec![two, one], false)
    );
    assert_eq!(find(&|s| s.message = "(limit)".into()), (vec![two], false));
    assert_eq!(
        find(&|s| s.changed = "limit".into()),
        (vec![three, one], false)
    );
    assert_eq!(
        find(&|s| s.path = Some(path("a"))),
        (vec![three, one], false)
    );
    assert_eq!(
        find(&|s| s.author = "sam@".into()),
        (vec![three, two, one], false)
    );
    assert_eq!(find(&|s| s.author = "dana".into()), (vec![], false));
    assert_eq!(find(&|s| s.limit = 1), (vec![three], true));
    assert_eq!(
        find(&|s| {
            s.skip = 1;
            s.limit = 1
        }),
        (vec![two], true)
    );
    let time = repo.commit(two).unwrap().committer.time;
    assert_eq!(find(&|s| s.since = Some(time)), (vec![three, two], false));
    assert_eq!(find(&|s| s.until = Some(time)), (vec![two, one], false));
    assert_eq!(find(&|s| s.from = vec![]), (vec![], false));
}

#[test]
fn archives() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.write("a file.txt", "contents\n");
    work.write("src/ünï.rs", "code\n");
    let one = work.commit("one");
    let repo = lab.import("code", &work);
    for format in [Format::Zip, Format::Tar, Format::TarGz] {
        let file = lab.at(&format!("out.{}", format.ending()));
        let mut archive = repo
            .archive(one, &RepoPath::top(), "code/1.0", format)
            .unwrap();
        let mut bytes = Vec::new();
        archive.read_to_end(&mut bytes).unwrap();
        std::fs::write(&file, &bytes).unwrap();
        // This computer's own tools can open it.
        let out = lab.at(&format!("out {}", format.ending()));
        std::fs::create_dir(&out).unwrap();
        // On a Mac `tar` opens both, and `unzip` stumbles over names like ours.
        let unzip = format == Format::Zip && cfg!(not(target_os = "macos"));
        let mut open = std::process::Command::new(if unzip { "unzip" } else { "tar" });
        if unzip {
            open.arg("-q").arg(&file).arg("-d").arg(&out);
        } else {
            open.arg("-xf").arg(&file).arg("-C").arg(&out);
        }
        text(open.output().unwrap());
        assert_eq!(
            std::fs::read(out.join("code-1.0/a file.txt")).unwrap(),
            b"contents\n"
        );
        assert_eq!(
            std::fs::read(out.join("code-1.0/src/ünï.rs")).unwrap(),
            b"code\n"
        );
    }
    let mut part = Vec::new();
    repo.archive(one, &path("src"), "x", Format::Tar)
        .unwrap()
        .read_to_end(&mut part)
        .unwrap();
    assert!(!String::from_utf8_lossy(&part).contains("a file"));
    assert!(repo.archive(one, &path("nope"), "x", Format::Tar).is_err());
    // One that cannot be made fails, and is not just short.
    let folder = repo.entry(one, &path("a file.txt")).unwrap().id;
    let broken = repo.archive(folder, &RepoPath::top(), "x", Format::Tar);
    assert!(broken.unwrap().read_to_end(&mut Vec::new()).is_err());
}
