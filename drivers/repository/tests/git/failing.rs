//! No Git, an old Git, and a Git that does not come back.

use crate::support::*;
use nbk_repository::git::*;

#[test]
fn without_git_it_says_so_when_it_is_needed() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let folder = lab.import("code", &work).folder().to_owned();
    let nowhere = Git::at(lab.at("no/such/git"));
    let e = nowhere.make(&lab.at("new"), "main").unwrap_err();
    assert!(
        matches!(&e, Error::NoGit { program, .. } if program.ends_with("no/such/git")),
        "{e}"
    );
    assert!(!lab.at("new").exists());

    let repo = nowhere.open(&folder).unwrap();
    // Browsing goes on without it.
    let entry = repo.entry(repo.find("main").unwrap(), &path("a")).unwrap();
    assert_eq!(repo.read(entry.id, 10).unwrap(), b"a");
    assert_eq!(
        repo.branches(&Branches {
            limit: 9,
            ..Default::default()
        })
        .unwrap()
        .0
        .len(),
        1
    );
    // The rest says what is missing.
    let log = repo.log(&Log {
        from: vec![one],
        limit: 9,
        ..Default::default()
    });
    let merge = repo.check_merge(one, one, How::Merge, &[]);
    let fetch = repo.fetch(&Door::new(Style::Talk));
    for e in [log.err(), merge.err(), fetch.err(), nowhere.version().err()] {
        assert!(matches!(e, Some(Error::NoGit { .. })), "{e:?}");
    }
}

/// A Git from years ago: it has another version, and does not know the command.
#[cfg(unix)]
fn old_git(lab: &Lab, version: &str, unknown: &str) -> Git {
    use std::os::unix::fs::PermissionsExt;
    let program = lab.at(&format!("git-{version}"));
    let real = text(
        std::process::Command::new("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap(),
    );
    let script = format!(
        "#!/bin/sh\ncase $1 in\n--version) echo 'git version {version}';;\n{unknown}) echo 'usage: what?' >&2; exit 129;;\n*) exec '{real}' \"$@\";;\nesac\n"
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    Git::at(program)
}

#[cfg(unix)]
#[test]
fn an_old_git_is_only_a_problem_where_it_is_one() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "a", "one");
    work.git(["checkout", "-q", "-b", "other"]);
    let other = work.save("b", "b", "two");
    work.git(["checkout", "-q", "main"]);
    let main = work.save("c", "c", "three");
    let folder = lab.import("code", &work).folder().to_owned();

    let old = old_git(&lab, "2.30.1", "merge-tree").open(&folder).unwrap();
    let e = old.check_merge(main, other, How::Merge, &[]).unwrap_err();
    assert!(
        matches!(&e, Error::OldGit { has, needs, .. } if has == "2.30.1" && needs == "2.38"),
        "{e}"
    );
    // What it can do, it does.
    assert_eq!(old.distance(main, other).unwrap(), (1, 1));

    // New enough and still failing is another problem.
    let new = old_git(&lab, "2.99.0", "merge-tree").open(&folder).unwrap();
    let e = new.check_merge(main, other, How::Merge, &[]).unwrap_err();
    assert!(
        matches!(&e, Error::Git { why, .. } if why.contains("what?")),
        "{e}"
    );
    // An old version that works anyway is not stopped by its number.
    let fine = old_git(&lab, "1.0", "nothing").open(&folder).unwrap();
    assert_eq!(
        fine.check_merge(main, other, How::Merge, &[]).unwrap(),
        Check::Clean
    );
}

#[test]
fn this_computers_settings_do_not_matter() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let repo = lab.import("code", &work);
    // Settings and hooks inside the repository, as someone could leave there.
    let marker = lab.at("ran");
    let hooks = repo.folder().join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    for hook in ["reference-transaction", "post-update", "pre-receive"] {
        let file = hooks.join(hook);
        std::fs::write(&file, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    for (name, value) in [
        ("log.showSignature", "true"),
        ("log.date", "relative"),
        ("color.ui", "always"),
        ("core.abbrev", "5"),
        ("diff.noprefix", "true"),
    ] {
        ask(&repo, ["config", name, value]);
    }
    repo.change(&[RefChange::branch("new", None, Some(one))], "test")
        .unwrap();
    assert_eq!(
        repo.log(&Log {
            from: vec![one],
            limit: 5,
            ..Default::default()
        })
        .unwrap()
        .rows
        .len(),
        1
    );
    assert_eq!(repo.history(one, &path("a"), 0, 5).unwrap().0.len(), 1);
    assert_eq!(repo.changes(None, one, 0, 5).unwrap().total, 1);
    let search = Search {
        text: "a".into(),
        limit: 5,
        per_file: 5,
        ..Default::default()
    };
    assert_eq!(repo.search(one, &search).unwrap().files.len(), 1);
    assert!(!marker.exists());
}

#[test]
fn leftovers_of_a_crash() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    let repo = lab.import("code", &work);
    let lock = repo.folder().join("refs/heads/main.lock");
    std::fs::create_dir_all(lock.parent().unwrap()).unwrap();
    std::fs::write(&lock, "").unwrap();
    let half = repo.folder().join("objects/tmp_objdir-gone");
    std::fs::create_dir(&half).unwrap();
    std::fs::write(half.join("x"), "").unwrap();

    let back = [RefChange::branch("main", Some(two), Some(one))];
    assert!(repo.change(&back, "test").is_err());
    let minute = std::time::Duration::from_secs(60);
    // Someone may be using it.
    assert!(repo.clear_leftovers(minute).unwrap().is_empty());
    assert_eq!(
        repo.clear_leftovers(std::time::Duration::ZERO)
            .unwrap()
            .len(),
        2
    );
    repo.change(&back, "test").unwrap();
    assert!(!half.exists());
    whole(&repo);
}

#[test]
fn damage_is_found_and_never_a_crash() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "some contents\n", "one");
    let repo = lab.import("code", &work);
    let blob = repo.entry(one, &path("a")).unwrap().id;
    whole(&repo);
    let packs = repo.folder().join("objects/pack");
    for file in std::fs::read_dir(&packs).unwrap() {
        let file = file.unwrap().path();
        if file.extension().is_some_and(|e| e == "pack") {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
            }
            let mut bytes = std::fs::read(&file).unwrap();
            for byte in &mut bytes[12..] {
                *byte ^= 0x55;
            }
            std::fs::remove_file(&file).unwrap();
            std::fs::write(&file, bytes).unwrap();
        }
    }
    let repo = Git::default().open(repo.folder()).unwrap();
    assert!(repo.commit(one).is_err());
    assert!(repo.read(blob, 1000).is_err());
    assert!(repo.find("main").is_err());
    assert!(!repo.check().unwrap().is_empty());
}

#[test]
fn leftovers_that_disappear_by_themselves() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let over = std::sync::atomic::AtomicBool::new(false);
    let going = || !over.load(std::sync::atomic::Ordering::SeqCst);
    let locks: Vec<_> = (0..200)
        .map(|n| repo.folder().join(format!("refs/heads/b{n}.lock")))
        .collect();
    std::thread::scope(|threads| {
        // Others that make lock files and take them away again.
        for part in locks.chunks(100) {
            threads.spawn(move || {
                while going() {
                    part.iter()
                        .for_each(|lock| std::fs::write(lock, "").unwrap());
                    part.iter()
                        .for_each(|lock| drop(std::fs::remove_file(lock)));
                }
            });
        }
        let cleared: Vec<_> = (0..200)
            .map(|_| repo.clear_leftovers(std::time::Duration::ZERO))
            .collect();
        over.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(cleared.iter().all(Result::is_ok), "{cleared:?}");
    });
}
