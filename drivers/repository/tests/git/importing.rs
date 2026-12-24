//! Making repositories, and bringing in existing ones.

use crate::support::*;
use nbk_repository::git::*;

fn refs(repo: &Repo) -> String {
    ask(repo, ["for-each-ref", "--format=%(refname) %(objectname)"])
}

fn busy(lab: &Lab) -> Work {
    let work = lab.work("work");
    work.save("a", "a", "one");
    work.git(["tag", "-a", "v1", "-m", "first"]);
    work.git(["checkout", "-q", "-b", "feature/x"]);
    work.save("b", "b", "two");
    work.git(["notes", "add", "-m", "a note"]);
    work.git(["update-ref", "refs/remotes/origin/elsewhere", "HEAD"]);
    work
}

#[test]
fn from_a_folder_and_from_a_bundle() {
    let lab = Lab::new();
    let work = busy(&lab);
    let bundle = lab.at("it's a bundle.bundle");
    work.git([
        "bundle",
        "create",
        "-q",
        bundle.to_str().unwrap(),
        "--branches",
        "--tags",
        "--glob=refs/notes/*",
        "HEAD",
    ]);
    let wanted = ["refs/heads", "refs/tags", "refs/notes"];
    let wanted = ["for-each-ref", "--format=%(refname) %(objectname)"]
        .into_iter()
        .chain(wanted);
    let wanted = work.git(wanted);
    for (n, from) in [&work.folder, &work.folder.join(".git"), &bundle]
        .into_iter()
        .enumerate()
    {
        let repo = Git::default()
            .import(from, &lab.at(&format!("code {n}")))
            .unwrap();
        assert_eq!(refs(&repo), wanted, "{from:?}");
        // The branch that was open there.
        assert_eq!(repo.default_branch().unwrap(), "feature/x");
        whole(&repo);
        // Bringing it out again gives the same.
        let out = lab.at(&format!("out {n}"));
        repo.bundle(&out).unwrap();
        let again = Git::default()
            .import(&out, &lab.at(&format!("again {n}")))
            .unwrap();
        assert_eq!(refs(&again), wanted);
    }
}

#[test]
fn from_an_empty_one_and_from_a_loose_head() {
    let lab = Lab::new();
    let work = lab.work("work");
    let repo = lab.import("empty", &work);
    assert_eq!(
        (refs(&repo), repo.default_branch().unwrap()),
        (String::new(), "main".into())
    );

    work.git(["checkout", "-q", "-b", "trunk"]);
    let one = work.save("a", "a", "one");
    work.git(["checkout", "-q", "-b", "later"]);
    work.save("a", "b", "two");
    work.git(["checkout", "-q", "--detach", &one.to_string()]);
    assert_eq!(
        lab.import("loose", &work).default_branch().unwrap(),
        "trunk"
    );
}

#[test]
fn what_cannot_come_in_leaves_nothing_behind() {
    let lab = Lab::new();
    let work = busy(&lab);
    let git = Git::default();
    let nowhere = git.import(&lab.at("nowhere"), &lab.at("a")).unwrap_err();
    assert!(matches!(nowhere, Error::Git { .. }), "{nowhere}");
    // Not a program to run, even if Git knows such addresses.
    let marker = lab.at("ran");
    let trick = format!("ext::touch {}", marker.display());
    assert!(
        git.import(std::path::Path::new(&trick), &lab.at("a"))
            .is_err()
    );
    assert!(!marker.exists());

    // Half a bundle.
    let bundle = lab.at("bundle");
    work.git(["bundle", "create", "-q", bundle.to_str().unwrap(), "--all"]);
    let bytes = std::fs::read(&bundle).unwrap();
    std::fs::write(&bundle, &bytes[..bytes.len() - 30]).unwrap();
    assert!(git.import(&bundle, &lab.at("a")).is_err());

    // Without its whole history.
    let shallow = lab.at("shallow");
    let url = format!("file://{}", work.folder.display());
    work.git([
        "clone",
        "-q",
        "--depth=1",
        "--no-single-branch",
        &url,
        shallow.to_str().unwrap(),
    ]);
    let refused = git.import(&shallow, &lab.at("a")).unwrap_err();
    assert!(refused.to_string().contains("complete"), "{refused}");

    // Another kind of ID.
    let other = lab.at("sha256");
    work.git([
        "init",
        "-q",
        "--object-format=sha256",
        other.to_str().unwrap(),
    ]);
    let other = Work { folder: other };
    other.write("a", "a");
    other.git(["add", "a"]);
    other.git(["commit", "-q", "-m", "one"]);
    let refused = git.import(&other.folder, &lab.at("a")).unwrap_err();
    assert!(refused.to_string().contains("sha256"), "{refused}");
    assert!(!lab.at("a").exists());

    // A folder that was there stays, and is empty again.
    std::fs::create_dir(lab.at("mine")).unwrap();
    assert!(git.import(&shallow, &lab.at("mine")).is_err());
    assert_eq!(std::fs::read_dir(lab.at("mine")).unwrap().count(), 0);
    git.import(&work.folder, &lab.at("mine")).unwrap();
}

#[test]
fn a_folder_with_something_in_it_is_left_alone() {
    let lab = Lab::new();
    let work = busy(&lab);
    let git = Git::default();
    std::fs::create_dir(lab.at("full")).unwrap();
    std::fs::write(lab.at("full/letter"), "dear").unwrap();
    for made in [
        git.make(&lab.at("full"), "main"),
        git.import(&work.folder, &lab.at("full")),
    ] {
        assert!(matches!(made, Err(Error::Taken { .. })));
    }
    assert_eq!(std::fs::read(lab.at("full/letter")).unwrap(), b"dear");
    let repo = lab.import("code", &work);
    let before = refs(&repo);
    assert!(git.make(repo.folder(), "main").is_err());
    assert_eq!(refs(&repo), before);
    for name in ["", "a b", "-x", "a..b", "x.lock", "HEAD"] {
        assert!(git.make(&lab.at("new"), name).is_err(), "{name}");
        assert!(!lab.at("new").exists());
    }
}

#[test]
fn opening_what_is_no_repository() {
    let lab = Lab::new();
    std::fs::create_dir(lab.at("plain")).unwrap();
    for name in ["plain", "missing"] {
        let e = Git::default().open(&lab.at(name)).unwrap_err();
        assert!(matches!(e, Error::NotARepository { .. }), "{e}");
    }
    let repo = lab.empty("code");
    std::fs::remove_dir_all(repo.folder()).unwrap();
    assert!(repo.default_branch().is_err());
    assert!(matches!(
        repo.tidy(Tidy::Quick),
        Err(Error::NotARepository { .. })
    ));
}

#[test]
fn names_that_this_disk_cannot_keep_apart() {
    let lab = Lab::new();
    let work = lab.work("work");
    let one = work.save("a", "a", "one");
    let two = work.save("a", "b", "two");
    // In one file, two such names are no problem on any disk.
    let list = format!("{one} refs/heads/Fix\n{two} refs/heads/fix\n");
    std::fs::write(work.folder.join(".git/packed-refs"), list).unwrap();
    let apart = {
        std::fs::write(lab.at("Case"), "").unwrap();
        !lab.at("case").exists()
    };
    match Git::default().import(&work.folder, &lab.at("code")) {
        Ok(repo) => {
            assert!(apart);
            let branch = |name| repo.branch(name).unwrap();
            assert_eq!((branch("Fix"), branch("fix")), (Some(one), Some(two)));
            // Those that exist can still change.
            let change = RefChange::branch("Fix", Some(one), Some(two));
            repo.change(&[change], "x").unwrap();
        }
        Err(e) => {
            assert!(!apart);
            assert!(e.to_string().contains("refs/heads/Fix"), "{e}");
            assert!(e.to_string().contains("apart"), "{e}");
            assert!(!lab.at("code").exists());
        }
    }
}
