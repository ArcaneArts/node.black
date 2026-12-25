//! A repository that is always synced, as a real checkout: the real server, the real Git, and what
//! somebody does in there with it.

use crate::{Person, Server, start};
use nbk_checkout::{Checkouts, How};
use nbk_core::NodeId;
use nbk_sync::{OwnState, OwnWay};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Somebody's own Git, with nothing of whoever runs the tests.
fn git(folder: &Path, args: &[&str]) -> String {
    let out = theirs(folder)
        .args(args)
        .output()
        .expect("Git is installed");
    let said = String::from_utf8_lossy(&[&out.stdout[..], &out.stderr].concat()).into_owned();
    assert!(out.status.success(), "git {args:?}: {said}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn theirs(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "true");
    for who in ["AUTHOR", "COMMITTER"] {
        git.env(format!("GIT_{who}_NAME"), "Dana");
        git.env(format!("GIT_{who}_EMAIL"), "dana@tidewater.example");
    }
    git
}

/// One computer with a checkout of the same repository.
struct Computer {
    way: Checkouts,
    node: NodeId,
    folder: PathBuf,
    _home: tempfile::TempDir,
}

impl Computer {
    fn new(who: &Person, name: &str, repository: &str) -> Self {
        let home = tempfile::tempdir().unwrap();
        // What the app does for Git, as a script: it has the key and gives it to nobody else.
        let helper = home.path().join("helper.sh");
        let says = format!("echo username={}; echo password={}", who.id, who.key);
        fs::write(&helper, format!("[ \"$1\" = get ] && {{ {says}; }}\n")).unwrap();
        Self {
            way: Checkouts::new(How {
                address: format!("{}/", who.address).parse().unwrap(),
                user: who.id.clone(),
                key: who.key.clone(),
                device: name.into(),
                helper: Some(format!("!sh '{}'", helper.display())),
            }),
            node: repository.strip_prefix("node:").unwrap().parse().unwrap(),
            folder: home.path().join("Work/boathouse"),
            _home: home,
        }
    }

    fn step(&self) -> nbk_core::Result<OwnState> {
        fs::create_dir_all(self.folder.parent().unwrap()).unwrap();
        self.way.step(&self.node, &self.folder, &|| false, &|_| {})
    }

    #[track_caller]
    fn fine(&self) -> OwnState {
        let state = self.step().unwrap();
        assert_eq!(state.trouble, None);
        state
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.folder.join(file), text).unwrap();
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.folder.join(file)).unwrap()
    }

    fn commit(&self, file: &str, text: &str) {
        self.write(file, text);
        git(&self.folder, &["add", "."]);
        git(&self.folder, &["commit", "--quiet", "-m", file]);
    }

    /// Everything beside the checkout, which has to be nothing.
    fn beside(&self) -> Vec<String> {
        let all = fs::read_dir(self.folder.parent().unwrap()).unwrap();
        let names = all.map(|one| one.unwrap().file_name().into_string().unwrap());
        names.filter(|name| name != "boathouse").collect()
    }
}

/// Sam with a repository that has one commit, on two computers.
fn two() -> (Server, Person, Computer, Computer) {
    let (server, sam) = start();
    sam.make("/", "booking", "folder");
    let node = sam.make("/booking", "boathouse", "repository");
    let mac = Computer::new(&sam, "Sam's MacBook", &node);
    let desk = Computer::new(&sam, "Sam's desk", &node);
    // An empty one is a checkout too.
    mac.fine();
    git(&mac.folder, &["checkout", "--quiet", "-B", "main"]);
    mac.commit("README.md", "boats\n");
    // Nobody types a key. The helper has it.
    git(&mac.folder, &["push", "--quiet", "-u", "origin", "main"]);
    desk.fine();
    (server, sam, mac, desk)
}

#[test]
fn a_repository_is_a_checkout_that_follows_the_server() {
    let (_server, sam, mac, desk) = two();
    assert_eq!(desk.read("README.md"), "boats\n");
    assert_eq!(desk.beside(), [""; 0]);
    assert_eq!(git(&desk.folder, &["status", "--porcelain"]), "");

    mac.commit("plan.md", "one");
    assert_eq!(mac.fine().unsent, 1);
    git(&mac.folder, &["push", "--quiet"]);
    assert_eq!(mac.fine().unsent, 0);
    assert_eq!(desk.fine().unsent, 0);
    assert_eq!(desk.read("plan.md"), "one");

    // The key is nowhere in it, whatever Git writes down.
    let mut left = vec![mac.folder.clone(), desk.folder.clone()];
    while let Some(at) = left.pop() {
        for one in fs::read_dir(at).unwrap() {
            let path = one.unwrap().path();
            if path.is_dir() {
                left.push(path);
                continue;
            }
            let bytes = fs::read(&path).unwrap();
            let key = sam.key.as_bytes();
            assert!(!bytes.windows(key.len()).any(|at| at == key), "{path:?}");
        }
    }
}

/// Whatever somebody is in the middle of stays exactly as it is.
#[test]
fn news_never_touch_what_somebody_is_working_on() {
    let (_server, _sam, mac, desk) = two();
    mac.commit("README.md", "boats, and more\n");
    git(&mac.folder, &["push", "--quiet"]);

    desk.write("README.md", "mine\n");
    desk.write("new.txt", "new\n");
    git(&desk.folder, &["add", "new.txt"]);
    let before = git(&desk.folder, &["status", "--porcelain"]);
    let state = desk.fine();
    assert_eq!(state.about["files"], 2);
    assert_eq!(desk.read("README.md"), "mine\n");
    assert_eq!(git(&desk.folder, &["status", "--porcelain"]), before);

    // A commit of their own on the same branch: both go on, and they bring them together.
    git(&desk.folder, &["commit", "--quiet", "-am", "mine"]);
    let head = git(&desk.folder, &["rev-parse", "HEAD"]);
    assert_eq!(desk.fine().about["commits"], 1);
    assert_eq!(git(&desk.folder, &["rev-parse", "HEAD"]), head);

    // In the middle of bringing them together, with a conflict.
    let merge = theirs(&desk.folder).args(["merge", "origin/main"]).output();
    assert!(!merge.unwrap().status.success());
    let conflict = desk.read("README.md");
    assert!(conflict.contains("<<<<<<<"), "{conflict}");
    desk.fine();
    assert_eq!(desk.read("README.md"), conflict);
    assert!(desk.folder.join(".git/MERGE_HEAD").exists());

    // Another branch, and no branch at all.
    git(&mac.folder, &["checkout", "--quiet", "--detach", "HEAD~1"]);
    let head = git(&mac.folder, &["rev-parse", "HEAD"]);
    mac.fine();
    assert_eq!(git(&mac.folder, &["rev-parse", "HEAD"]), head);
}

/// A file they have and never told Git about has the name of one that comes.
#[test]
fn a_file_in_the_way_is_not_written_over() {
    let (_server, _sam, mac, desk) = two();
    mac.commit("notes.txt", "from the Mac");
    git(&mac.folder, &["push", "--quiet"]);
    desk.write("notes.txt", "only here");
    desk.fine();
    assert_eq!(desk.read("notes.txt"), "only here");
    fs::remove_file(desk.folder.join("notes.txt")).unwrap();
    desk.fine();
    assert_eq!(desk.read("notes.txt"), "from the Mac");
}

/// What was not pushed is on the server for its owner, and nothing of it is in the branches that
/// everybody sees. What Git ignores never leaves the computer.
#[test]
fn work_that_is_not_finished_is_safe_and_private() {
    let (server, sam, mac, _desk) = two();
    let all = |who: &Person| {
        let node = format!("node:{}", mac.node);
        let act = serde_json::json!({ "ref": node, "action": "unfinished", "input": {} });
        who.ok("call", act)["reply"]["work"].clone()
    };
    assert_eq!(all(&sam), serde_json::json!([]));
    mac.write(".gitignore", ".env\n");
    mac.write(".env", "SECRET=1");
    mac.write("README.md", "half a thought\n");
    let index = fs::read(mac.folder.join(".git/index")).unwrap();
    assert_eq!(mac.fine().about["saved"], true);
    assert_eq!(fs::read(mac.folder.join(".git/index")).unwrap(), index);

    let work = all(&sam);
    assert_eq!(work[0]["device"], "Sam-s-MacBook", "{work}");
    assert_eq!(work[0]["branch"], "main");
    assert_eq!(
        work[0]["files"],
        serde_json::json!([".gitignore", "README.md"])
    );
    // The same work is not sent again, and has the same commit.
    mac.fine();
    assert_eq!(all(&sam)[0]["commit"], work[0]["commit"]);

    let address = format!("{}/git/node:{}.git", server.address, mac.node);
    let listed = git(&mac.folder, &["ls-remote", &address]);
    let mut names = listed.lines().filter_map(|line| line.split('\t').nth(1));
    assert!(
        names.all(|name| ["HEAD", "refs/heads/main"].contains(&name)),
        "{listed}"
    );

    // Once it is pushed there is nothing left to keep apart.
    git(&mac.folder, &["add", "."]);
    git(&mac.folder, &["commit", "--quiet", "-m", "a whole one"]);
    git(&mac.folder, &["push", "--quiet"]);
    mac.fine();
    assert_eq!(all(&sam), serde_json::json!([]));
}

/// A checkout only goes if the server has everything in it.
#[test]
fn only_what_the_server_has_leaves_the_computer() {
    let (_server, _sam, _mac, desk) = two();
    let leave = || desk.way.leave(&desk.node, &desk.folder).unwrap();
    let stays = |why: &str| {
        assert!(leave() > 0, "{why}");
        assert_eq!(desk.beside(), [""; 0], "{why}");
        assert!(desk.folder.join(".git").exists(), "{why}");
    };
    desk.write("new.txt", "new");
    stays("a file that Git does not know");
    git(&desk.folder, &["add", "."]);
    stays("a file that was not committed");
    git(&desk.folder, &["stash", "--quiet"]);
    stays("something that was put aside");
    git(&desk.folder, &["stash", "pop", "--quiet"]);
    git(&desk.folder, &["commit", "--quiet", "-m", "new"]);
    stays("a commit that was not pushed");
    git(&desk.folder, &["reset", "--quiet", "--hard", "HEAD~1"]);
    stays("a commit that somebody threw away and may want back");
    git(&desk.folder, &["reflog", "expire", "--expire=now", "--all"]);
    fs::write(desk.folder.join(".git/info/exclude"), ".env\n").unwrap();
    desk.write(".env", "SECRET=1");
    stays("a file that Git ignores");
    fs::remove_file(desk.folder.join(".env")).unwrap();
    git(&desk.folder, &["branch", "idea"]);
    assert_eq!(leave(), 0, "a branch at a commit that the server has");
    assert!(!desk.folder.exists());
    assert_eq!(desk.beside(), [""; 0]);
    // And it comes back.
    desk.fine();
    assert_eq!(desk.read("README.md"), "boats\n");
}

#[test]
fn somebody_elses_things_in_its_place_are_left_alone() {
    let (_server, sam, _mac, desk) = two();
    let other = sam.make("/booking", "harbor", "repository");
    let at = |node: &str| {
        node.strip_prefix("node:")
            .unwrap()
            .parse::<NodeId>()
            .unwrap()
    };
    let step = |node: &NodeId, folder: &Path| {
        let done = desk.way.step(node, folder, &|| false, &|_| {});
        done.unwrap_err().to_string()
    };
    // The checkout of another repository.
    assert!(step(&at(&other), &desk.folder).contains("another repository"));
    assert!(desk.way.leave(&at(&other), &desk.folder).unwrap() > 0);
    assert_eq!(desk.read("README.md"), "boats\n");

    let photos = desk.folder.with_file_name("photos");
    fs::create_dir(&photos).unwrap();
    fs::write(photos.join("pier.jpg"), "a picture").unwrap();
    assert!(step(&at(&other), &photos).contains("something else"));
    assert!(desk.way.leave(&at(&other), &photos).unwrap() > 0);
    assert!(photos.join("pier.jpg").exists());
}

/// The program is stopped in the middle, the server is gone, and somebody was cut off.
#[test]
fn nothing_half_is_ever_seen() {
    let (server, _sam, _mac, desk) = two();
    let new = desk.folder.with_file_name("second");
    let stopped = desk.way.step(&desk.node, &new, &|| true, &|_| {});
    assert!(
        matches!(stopped, Err(nbk_core::Error::Unavailable { .. })),
        "{stopped:?}"
    );
    assert!(!new.exists());
    // What an earlier try left behind, when the computer lost its power.
    let half = desk.folder.with_file_name(".node.black");
    let half = half.join(format!("checkout-{}", desk.node));
    fs::create_dir_all(half.join(".git")).unwrap();
    desk.way.step(&desk.node, &new, &|| false, &|_| {}).unwrap();
    assert_eq!(
        fs::read_to_string(new.join("README.md")).unwrap(),
        "boats\n"
    );
    assert!(!half.exists());

    drop(server);
    desk.write("train.md", "on a train");
    let state = desk.step().unwrap();
    assert_eq!((state.unsent, state.trouble), (1, None));
    let gone = desk
        .way
        .step(&desk.node, &new.with_file_name("third"), &|| false, &|_| {});
    assert!(
        matches!(gone, Err(nbk_core::Error::Unavailable { .. })),
        "{gone:?}"
    );
}
