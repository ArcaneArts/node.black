//! The contract, and what is particular to repositories. The rig plays the core.

mod door;
mod more;
mod pulls;
mod runs;
#[path = "../git/support/mod.rs"]
mod support;

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use nbk_repository::Repositories;
use nbk_repository::git::{self, Content, Git, Id, NewCommit, RefChange, Repo};
use std::path::Path;
use std::sync::Arc;
use support::{Lab, Work, ask, git, text, whole};

/// It keeps nothing, so any one of them can ask about any node.
fn driver() -> Repositories {
    Repositories::default()
}

async fn made(input: Value) -> Rig {
    let driver = Arc::new(driver());
    Rig::create(driver, "repository", input).await.unwrap()
}

async fn start() -> Rig {
    made(json!({ "readme": true })).await
}

async fn repo(rig: &Rig) -> Repo {
    let folder = rig.cx("sam", Level::Read).folder().await.unwrap();
    Git::default().open(&folder).unwrap()
}

/// What the records say about branches and tags.
fn tips(rig: &Rig) -> Vec<(String, String)> {
    let tips = rig.records("tip").into_iter();
    let mut tips: Vec<_> = tips
        .map(|r| (r.text("name").to_owned(), r.text("commit").to_owned()))
        .collect();
    tips.sort();
    tips
}

/// The records and the folder say the same.
async fn in_line(rig: &Rig) {
    let there = repo(rig).await.refs().unwrap().into_iter();
    let there: Vec<_> = there.map(|(name, id)| (name, id.to_string())).collect();
    assert_eq!(tips(rig), there);
}

async fn act(rig: &Rig, action: &str, input: Value) -> Result<Value> {
    rig.act(Level::Write, action, None, input).await
}

async fn act_at(rig: &Rig, action: &str, at: &str, input: Value) -> Result<Value> {
    rig.act(Level::Write, action, Some(at), input).await
}

/// Every new repository has something in it already: a branch `side` that split
/// from `main`, and a tag. The rest is left to the real driver.
struct Prepared(Repositories);

#[async_trait]
impl Driver for Prepared {
    fn manifest(&self) -> Manifest {
        self.0.manifest()
    }
    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        self.0.create(cx, input).await?;
        let repo = Git::default().open(&cx.folder().await?)?;
        let by = support::person("Dana");
        let first = repo.find("main")?;
        repo.change(&[RefChange::branch("side", None, Some(first))], "x")?;
        repo.tag("v1", first, None, &by)?;
        for (branch, file) in [("side", "side.txt"), ("main", "main.txt")] {
            repo.commit_files(&NewCommit {
                branch,
                seen: Some(first),
                author: &by,
                committer: &by,
                message: file,
                edits: &[git::Edit {
                    path: file.parse()?,
                    to: Content::Bytes(b"one\ntwo\nthree\n".to_vec()),
                }],
            })?;
        }
        let mut out = self.0.settle(cx).await?;
        // Whoever makes a node did all of it.
        for line in &mut out.activity {
            line.by = None;
        }
        Ok(out)
    }
    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        self.0.act(cx, call).await
    }
    async fn undo(&self, cx: &Cx, back: Vec<Change>) -> Result<Outcome> {
        self.0.undo(cx, back).await
    }
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        self.0.check(cx, edits).await
    }
    async fn settle(&self, cx: &Cx) -> Result<Outcome> {
        self.0.settle(cx).await
    }
    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        self.0.list(cx, at, after, limit).await
    }
    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        self.0.read(cx, at).await
    }
    async fn past(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Past>> {
        self.0.past(cx, at, after, limit).await
    }
    fn answers(&self, ask: &Ask) -> Option<Level> {
        self.0.answers(ask)
    }
    async fn answer(&self, cx: &Cx, ask: Ask) -> Result<Answer> {
        self.0.answer(cx, ask).await
    }
    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        self.0.run(cx, runner, memo).await
    }
    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        self.0.scrape(cx, item).await
    }
    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        self.0.stats(cx).await
    }
    async fn health(&self, cx: &Cx) -> Result<Health> {
        self.0.health(cx).await
    }
}

/// A repository with a branch `side`, two commits apart from `main`.
async fn prepared() -> Rig {
    let driver = Arc::new(Prepared(driver()));
    let input = json!({ "readme": true });
    Rig::create(driver, "repository", input).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    // The same input gives the same commits, so their IDs are known before.
    let side = repo(&prepared().await).await.find("side").unwrap();
    let line = json!({ "path": "side.txt", "commit": side, "line": 2, "count": 1, "text": "2" });
    let look = |action| (action, json!({}));
    let steps = vec![
        (
            "write_file",
            json!({ "at": "main/src/lib.rs", "text": "pub fn one() {}\n" }),
        ),
        (
            "write_files",
            json!({ "branch": "main", "files": [
            { "path": "a b/ü.txt", "text": "one\n" },
            { "path": "docs/index.md", "text": "# Hello\n" },
        ] }),
        ),
        (
            "move_file",
            json!({ "at": "main/README.md", "to": "docs/README.md" }),
        ),
        ("remove_file", json!({ "at": "main/README.md" })),
        ("make_branch", json!({ "name": "feature/x" })),
        ("rename_branch", json!({ "name": "main", "to": "trunk" })),
        ("remove_branch", json!({ "name": "side" })),
        ("make_tag", json!({ "name": "v2", "message": "Second" })),
        ("remove_tag", json!({ "name": "v1" })),
        ("set_main", json!({ "name": "side" })),
        look("branches"),
        look("tags"),
        look("commits"),
        ("commit", json!({ "at": "main" })),
        ("history", json!({ "path": "README.md" })),
        ("find_commits", json!({ "message": "start" })),
        ("compare", json!({ "base": "main", "head": "side" })),
        ("changes", json!({ "to": "main" })),
        look("diff"),
        ("blame", json!({ "path": "README.md" })),
        ("search", json!({ "text": "#" })),
        look("find_files"),
        look("last_changes"),
        ("add_rule", json!({ "branches": "release/*", "keep": true })),
        (
            "change_rule",
            json!({ "branches": "release/*", "keep_history": true }),
        ),
        ("remove_rule", json!({})),
        (
            "open_pull",
            json!({ "title": "Side", "from": "side", "text": "For node:dana" }),
        ),
        (
            "change_pull",
            json!({ "title": "The side", "reviewers": ["lee"] }),
        ),
        look("workflows"),
        ("set_runs", json!({ "on": true, "called": "acme/boat" })),
        ("set_secret", json!({ "name": "TOKEN", "value": "sesame" })),
        ("set_variable", json!({ "name": "PLACE", "value": "here" })),
        look("remove_variable"),
        look("pull_state"),
        look("conflicts"),
        ("follow_lines", json!({ "places": [line] })),
        ("review", json!({ "says": "comment", "text": "Nice" })),
        ("view_file", json!({ "path": "side.txt", "on": true })),
        (
            "report_check",
            json!({ "commit": "side", "name": "tests", "state": "failed" }),
        ),
        look("close_pull"),
        look("reopen_pull"),
        look("catch_up_pull"),
        ("apply_suggestions", json!({ "suggestions": [line] })),
        ("merge_pull", json!({ "how": "squash" })),
        // Made for a tag that is there, because the test takes this back.
        ("make_release", json!({ "tag": "v2", "title": "Two" })),
        look("release_notes"),
        look("unfinished"),
    ];
    let create = json!({ "readme": true });
    let mut sample = Sample {
        kind: "repository",
        create,
        steps,
    };
    let driver = Arc::new(Prepared(driver()));
    let mut found = problems(driver.clone(), vec![sample.clone()]).await;
    // Four work on a release, and the one above was taken back again. Two need a server
    // to answer, and the rest need a workflow. All have tests of their own.
    let later = [
        "remove_secret",
        "run_workflow",
        "run_again",
        "stop_run",
        "update_step",
        "keep_times",
        "change_release",
        "remove_release",
        "add_release_file",
        "remove_release_file",
        "set_mirror",
        "remove_mirror",
    ];
    let known = later.map(|action| format!("repository: no sample uses action {action}"));
    found.retain(|problem| !known.contains(problem));
    assert_eq!(found, Vec::<String>::new());
    // Suggestions are for a line in a commit. Who made it and when is different on
    // the real core, and with that its ID.
    sample
        .steps
        .retain(|(action, _)| *action != "apply_suggestions");
    let mut found = nbk_tree_test::problems(driver, vec![sample]).await;
    found.retain(|problem| !known.contains(problem));
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn made_from_a_bundle() {
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "a", "one");
    work.git(["branch", "feature/x"]);
    work.git(["tag", "v1"]);
    let bundle = lab.at("bundle");
    work.git(["bundle", "create", "-q", bundle.to_str().unwrap(), "--all"]);

    // Saved bytes belong to a node, so this one asks the driver itself.
    let rig = made(Value::Null).await;
    let cx = rig.cx("sam", Level::Write);
    let blob = cx
        .put_blob("bundle", std::fs::read(&bundle).unwrap())
        .await
        .unwrap();
    let folder = cx.folder().await.unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    let input = json!({ "bundle": blob.id }).as_object().unwrap().clone();
    let outcome = driver().create(&cx, input).await.unwrap();
    assert_eq!(outcome.activity[0].values["branches"], 2);
    rig.save_for_test(&cx, outcome).await.unwrap();
    in_line(&rig).await;
    assert_eq!(tips(&rig).len(), 3);
}

#[tokio::test]
async fn files_are_listed_below_a_branch() {
    let rig = start().await;
    let files = json!([
        { "path": "src/main.rs", "text": "fn main() {}\n" },
        { "path": "src/deep/ü b.txt", "text": "x" },
        { "path": "zebra", "text": "" },
    ]);
    act(
        &rig,
        "write_files",
        json!({ "branch": "main", "files": files }),
    )
    .await
    .unwrap();
    act(&rig, "make_branch", json!({ "name": "feature/x" }))
        .await
        .unwrap();
    let cx = rig.cx("sam", Level::Read);
    let list = async |at: &str, after: Option<&str>, limit| {
        let things = driver().list(&cx, at, after, limit).await.unwrap();
        things.into_iter().map(|t| t.path).collect::<Vec<_>>()
    };
    assert_eq!(list("", None, 9).await, ["feature/x", "main"]);
    assert_eq!(list("", Some("feature/x"), 9).await, ["main"]);
    let top = ["feature/x/src", "feature/x/README.md", "feature/x/zebra"];
    assert_eq!(list("feature/x", None, 9).await, top);
    assert_eq!(list("feature/x", Some(top[0]), 1).await, top[1..2]);
    assert_eq!(
        list("main/src/deep", None, 9).await,
        ["main/src/deep/ü b.txt"]
    );

    let read = async |at: &str| driver().read(&cx, at).await;
    let mut text = String::new();
    let mut body = read("feature/x/src/main.rs").await.unwrap();
    tokio::io::AsyncReadExt::read_to_string(&mut body.from, &mut text)
        .await
        .unwrap();
    assert_eq!((text.as_str(), body.bytes), ("fn main() {}\n", Some(13)));
    // At one commit, it stays what it was.
    let old = tips(&rig)[0].1.clone();
    act_at(
        &rig,
        "write_file",
        "main/src/main.rs",
        json!({ "text": "new" }),
    )
    .await
    .unwrap();
    assert_eq!(
        read(&format!("{old}/src/main.rs")).await.unwrap().bytes,
        Some(13)
    );
    assert_eq!(read("main/src/main.rs").await.unwrap().bytes, Some(3));
    for nothing in [
        "",
        "main",
        "main/src",
        "feature",
        "feature/y/src/main.rs",
        "main/../x",
    ] {
        assert!(read(nothing).await.is_err(), "{nothing:?}");
    }
    let at = act_at(
        &rig,
        "write_file",
        &format!("{old}/new"),
        json!({ "text": "x" }),
    )
    .await;
    assert!(matches!(at, Err(Error::BadInput { .. })), "{at:?}");
}

#[tokio::test]
async fn big_files_come_in_parts() {
    let rig = start().await;
    let big = "0123456789".repeat(300_000);
    act_at(&rig, "write_file", "main/big", json!({ "text": big }))
        .await
        .unwrap();
    let cx = rig.cx("sam", Level::Read);
    let mut body = driver().read(&cx, "main/big").await.unwrap();
    let mut text = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut body.from, &mut text)
        .await
        .unwrap();
    assert!(text == big && body.bytes == Some(3_000_000));
}

#[tokio::test]
async fn an_edit_is_a_commit_by_whoever_made_it() {
    let rig = start().await;
    let seen = tips(&rig)[0].1.clone();
    let input = json!({ "text": "hi\n", "message": "Say hi", "seen": seen });
    let reply = act_at(&rig, "write_file", "main/README.md", input.clone())
        .await
        .unwrap();
    let repo = repo(&rig).await;
    let commit = repo.commit(repo.find("main").unwrap()).unwrap();
    assert_eq!(reply["commit"], commit.id.to_string());
    let cx = rig.cx("sam", Level::Write);
    assert_eq!(
        (&commit.author.name, &commit.author.email),
        (&cx.caller.name, &cx.caller.email)
    );
    assert_eq!(commit.title, "Say hi");
    assert_eq!(commit.author.time, rig.now() / 1000);
    in_line(&rig).await;

    // Somebody who still looks at the old text.
    let late = act_at(&rig, "write_file", "main/README.md", input).await;
    assert!(matches!(late, Err(Error::Conflict { .. })), "{late:?}");
    let reading = rig
        .act(
            Level::Read,
            "write_file",
            Some("main/x"),
            json!({ "text": "x" }),
        )
        .await;
    assert!(matches!(reading, Err(Error::NoAccess { .. })));
    assert_eq!(
        rig.activity(),
        ["made the repository", "changed README.md on main"]
    );
}

#[tokio::test]
async fn an_undo_leaves_newer_work_alone() {
    let rig = start().await;
    act_at(&rig, "write_file", "main/a", json!({ "text": "1" }))
        .await
        .unwrap();
    // Pushed, and not written down here yet.
    let repo = repo(&rig).await;
    let tip = repo.find("main").unwrap();
    let person = support::person("Dana");
    let newer = repo.tag("x", tip, Some("newer"), &person).unwrap();
    assert_ne!(newer, tip);
    let commit = |name: &str| ask(&repo, ["rev-parse", name]).parse::<Id>().unwrap();
    let first = commit("main~1");
    repo.change(&[RefChange::branch("main", Some(tip), Some(first))], "x")
        .unwrap();
    let undone = rig.undo_by_driver().await;
    assert!(matches!(undone, Err(Error::Conflict { .. })), "{undone:?}");
    assert_eq!(repo.find("main").unwrap(), first);
}

/// A request the way the core hands it over.
fn request(method: &str, path: &str, query: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Ask {
    Ask {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        headers: headers
            .iter()
            .map(|(n, v)| ((*n).into(), (*v).into()))
            .collect(),
        body: Body::of(body),
    }
}

/// What a push of one new branch to a commit that is there sends.
fn small_push(name: &str, old: Option<&str>, new: Option<&str>) -> Vec<u8> {
    let zeros = "0".repeat(40);
    let (old, there) = (old.unwrap_or(&zeros), new.is_some());
    let line = format!(
        "{old} {} {name}\0 report-status delete-refs",
        new.unwrap_or(&zeros)
    );
    let mut all = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    if there {
        all.extend(b"PACK\0\0\0\x02\0\0\0\0");
        all.extend(
            b"\x02\x9d\x08\x82\x3b\xd8\xa8\xea\xb5\x10\xad\x6a\xc7\x5c\x82\x3c\xfd\x3e\xd3\x1e",
        );
    }
    all
}

async fn push(rig: &Rig, name: &str, old: Option<&str>, new: Option<&str>) -> String {
    let ask = request(
        "POST",
        "git-receive-pack",
        "",
        &[],
        small_push(name, old, new),
    );
    let (status, answer) = rig.ask(Level::Write, ask).await.unwrap();
    assert_eq!(status, 200);
    String::from_utf8_lossy(&answer).into_owned()
}

#[tokio::test]
async fn pushing_needs_write_and_is_written_down() {
    let rig = start().await;
    let tip = tips(&rig)[0].1.clone();
    for (method, path, query) in [
        ("GET", "info/refs", "service=git-receive-pack"),
        ("POST", "git-receive-pack", ""),
        ("SSH", "git-receive-pack", ""),
    ] {
        let refused = rig
            .ask(Level::Read, request(method, path, query, &[], vec![]))
            .await;
        assert!(
            matches!(
                refused,
                Err(Error::NoAccess {
                    needs: Level::Write
                })
            ),
            "{method} {path}"
        );
    }
    for (method, path, query) in [
        ("GET", "info/refs", "service=git-upload-archive"),
        ("GET", "info/refs", ""),
        ("GET", "HEAD", ""),
        ("GET", "objects/info/packs", ""),
        ("POST", "info/refs", "service=git-upload-pack"),
        ("SSH", "git-shell", ""),
    ] {
        assert!(
            driver()
                .answers(&request(method, path, query, &[], vec![]))
                .is_none()
        );
    }
    let (_, greeting) = rig
        .ask(
            Level::Read,
            request("GET", "info/refs", "service=git-upload-pack", &[], vec![]),
        )
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&greeting).contains("refs/heads/main"));

    assert!(
        push(&rig, "refs/heads/new", None, Some(&tip))
            .await
            .contains("ok refs/heads/new")
    );
    in_line(&rig).await;
    assert!(
        push(&rig, "refs/heads/new", Some(&tip), None)
            .await
            .contains("ok refs/heads/new")
    );
    in_line(&rig).await;
    let odd = push(&rig, "refs/secret/x", None, Some(&tip)).await;
    assert!(odd.contains("only branches, tags and notes"), "{odd}");
    assert_eq!(
        rig.activity()[1..],
        ["made the branch new", "removed the branch new"]
    );
    let moved = rig.records("tip")[0].clone();
    assert_eq!(moved.text("name"), "refs/heads/main");
}

/// A protected name that is not there yet can be made, but not from something
/// that nobody has looked at. Whichever way somebody makes it.
#[tokio::test]
async fn a_new_protected_branch_starts_from_a_settled_commit() {
    let rig = start().await;
    let tip = |rig: &Rig, name: &str| {
        let name = format!("refs/heads/{name}");
        let found = tips(rig).into_iter().find(|(tip, _)| *tip == name);
        found.map(|(_, commit)| commit)
    };
    let first = tip(&rig, "main").unwrap();
    act(&rig, "make_branch", json!({ "name": "evil" }))
        .await
        .unwrap();
    let write = json!({ "text": "nobody looked at this" });
    act_at(&rig, "write_file", "evil/a", write).await.unwrap();
    let evil = tip(&rig, "evil").unwrap();
    let rule = json!({ "branches": "release/*", "through_pull": true });
    rig.act(Level::Admin, "add_rule", None, rule).await.unwrap();

    let two = "refs/heads/release/2";
    let said = push(&rig, two, None, Some(&evil)).await;
    assert!(said.contains("has to start from a commit"), "{said}");
    for (action, input) in [
        (
            "make_branch",
            json!({ "name": "release/2", "from": "evil" }),
        ),
        (
            "rename_branch",
            json!({ "name": "evil", "to": "release/2" }),
        ),
    ] {
        let refused = act(&rig, action, input).await;
        assert!(
            matches!(refused, Err(Error::BadInput { .. })),
            "{action}: {refused:?}"
        );
    }
    assert_eq!(
        (tip(&rig, "release/2"), tip(&rig, "evil")),
        (None, Some(evil))
    );

    // From the main branch, and from another release.
    push(&rig, two, None, Some(&first)).await;
    assert_eq!(tip(&rig, "release/2"), Some(first.clone()));
    let three = json!({ "name": "release/3", "from": "release/2" });
    act(&rig, "make_branch", three).await.unwrap();
    // And then it is not removed, to make it again.
    let said = push(&rig, two, Some(&first), None).await;
    assert!(said.contains("release/2 cannot be removed"), "{said}");
    in_line(&rig).await;
}

#[tokio::test]
async fn protected_branches() {
    let rig = start().await;
    let first = tips(&rig)[0].1.clone();
    act_at(&rig, "write_file", "main/a", json!({ "text": "1" }))
        .await
        .unwrap();
    let second = tips(&rig)[0].1.clone();
    let rule = |more: Value| {
        let mut rule = json!({ "branches": "main" });
        rule.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        rule
    };
    let protect = rule(json!({ "keep": true, "keep_history": true }));
    let refused = act(&rig, "add_rule", protect.clone()).await;
    assert!(matches!(
        refused,
        Err(Error::NoAccess {
            needs: Level::Admin
        })
    ));
    rig.act(Level::Admin, "add_rule", None, protect)
        .await
        .unwrap();

    let main = "refs/heads/main";
    let back = push(&rig, main, Some(&second), Some(&first)).await;
    assert!(
        back.contains("this would take commits out of main"),
        "{back}"
    );
    let gone = push(&rig, main, Some(&second), None).await;
    assert!(gone.contains("main cannot be removed"), "{gone}");
    for (action, input) in [
        ("rename_branch", json!({ "name": "main", "to": "x" })),
        ("remove_branch", json!({ "name": "main" })),
    ] {
        let refused = act(&rig, action, input).await;
        assert!(
            matches!(refused, Err(Error::BadInput { .. })),
            "{action}: {refused:?}"
        );
    }
    assert_eq!(tips(&rig), [(main.to_owned(), second.clone())]);
    in_line(&rig).await;
    // Going forward is fine.
    act_at(&rig, "write_file", "main/a", json!({ "text": "2" }))
        .await
        .unwrap();

    let id = rig.records("rule")[0].id.clone();
    let through = rule(json!({ "through_pull": true, "except": ["lee"] }));
    rig.act(Level::Admin, "change_rule", Some(&id), through)
        .await
        .unwrap();
    let direct = act_at(&rig, "write_file", "main/a", json!({ "text": "3" })).await;
    assert!(
        direct
            .unwrap_err()
            .to_string()
            .contains("through a pull request")
    );
    let lee = rig.act_as(
        "lee",
        Level::Write,
        "write_file",
        Some("main/a"),
        json!({ "text": "3" }),
    );
    lee.await.unwrap();

    // A device that was offline cannot lift it, nor say that a branch is
    // elsewhere.
    let gone = Change::Remove {
        kind: "rule".into(),
        id,
    };
    assert!(matches!(
        rig.from_device(gone).await,
        Err(Error::NoAccess { .. })
    ));
    let mut lie = rig.records("tip")[0].clone();
    lie.fields.insert("commit".into(), "1".repeat(40).into());
    assert!(matches!(
        rig.from_device(Change::Put(lie)).await,
        Err(Error::Conflict { .. })
    ));
}

#[tokio::test]
async fn a_push_by_someone_else_carries_their_name() {
    let rig = start().await;
    let folder = rig.cx("sam", Level::Read).folder().await.unwrap();
    let dana = Git::default().open(&folder).unwrap().used_by("dana");
    let tip = dana.find("main").unwrap();
    dana.change(&[RefChange::branch("hers", None, Some(tip))], "push")
        .unwrap();
    // Sam is who the core settles for.
    let outcome = driver().settle(&rig.cx("sam", Level::Write)).await.unwrap();
    assert_eq!(outcome.activity[0].by.as_deref(), Some("dana"));
    let Change::Put(tip) = &outcome.changes[0] else {
        panic!()
    };
    assert_eq!(tip.text("by"), "dana");
    rig.save_for_test(&rig.cx("sam", Level::Write), outcome)
        .await
        .unwrap();
    in_line(&rig).await;
}

#[tokio::test]
async fn thousands_of_branches_are_one_line() {
    let rig = start().await;
    let repo = repo(&rig).await;
    let tip = repo.find("main").unwrap();
    let branch = |n| RefChange::branch(&format!("many/{n}"), None, Some(tip));
    repo.change(&(0..1200).map(branch).collect::<Vec<_>>(), "x")
        .unwrap();
    rig.settle().await.unwrap();
    in_line(&rig).await;
    assert_eq!(rig.activity()[1..], ["changed 1200 branches and tags"]);
}

#[tokio::test]
async fn someone_who_leaves_in_the_middle_of_a_push() {
    // The same one all along, because it knows which pushes are not over yet.
    let driver = Arc::new(driver());
    let input = json!({ "readme": true });
    let rig = Rig::create(driver.clone(), "repository", input)
        .await
        .unwrap();
    let tip = tips(&rig)[0].1.clone();
    for n in 0..5 {
        let name = format!("refs/heads/left{n}");
        let ask = request(
            "POST",
            "git-receive-pack",
            "",
            &[],
            small_push(&name, None, Some(&tip)),
        );
        let cx = rig.cx("sam", Level::Write);
        let answer = driver.answer(&cx, ask).await.unwrap();
        // Everything has arrived, and nobody waits for the answer.
        drop(answer);
        rig.settle().await.unwrap();
        // Whatever Git did, the records know.
        in_line(&rig).await;
    }
    whole(&repo(&rig).await);
}

#[tokio::test]
async fn the_real_git_over_the_drivers_door() {
    let rig = Arc::new(start().await);
    let address = web(Arc::clone(&rig));
    let lab = Lab::new();
    let folder = lab.at("clone");
    let clone = {
        let (at, to) = (lab.at(""), folder.clone());
        run(at, move |git| {
            git.args(["clone", "-q", &address]).arg(to);
        })
        .await;
        Work { folder }
    };
    std::fs::write(clone.folder.join("new"), "x".repeat(2_000_000)).unwrap();
    clone.commit_at("mine", 1_800_000_100);
    let ahead = clone.folder.clone();
    run(ahead, |git| {
        git.args(["push", "-q", "origin", "main", "HEAD:refs/heads/more"]);
    })
    .await;
    in_line(&rig).await;
    let id = clone.id("HEAD").to_string();
    assert!(tips(&rig).iter().all(|(_, commit)| *commit == id));
    let mut lines = rig.activity()[1..].to_vec();
    lines.sort();
    assert_eq!(lines, ["made the branch more", "pushed a commit to main"]);
    whole(&repo(&rig).await);
}

/// Runs someone's Git without holding up the core.
async fn run(
    at: std::path::PathBuf,
    args: impl FnOnce(&mut std::process::Command) + Send + 'static,
) {
    let done = tokio::task::spawn_blocking(move || {
        let mut git = git(&at);
        args(&mut git);
        text(git.output().unwrap())
    });
    done.await.unwrap();
}

/// A rig behind an address.
fn web(rig: Arc<Rig>) -> String {
    let handle = tokio::runtime::Handle::current();
    door::open(move |ask| handle.block_on(rig.ask(Level::Write, ask)).unwrap())
}

#[tokio::test]
async fn tidies_up_after_many_pushes() {
    let rig = start().await;
    let repo = repo(&rig).await;
    let packs = |folder: &Path| {
        let files = std::fs::read_dir(folder.join("objects/pack"))
            .unwrap()
            .flatten();
        files
            .filter(|f| f.path().extension().is_some_and(|e| e == "pack"))
            .count()
    };
    let lab = Lab::new();
    let work = lab.work("work");
    let to = repo.folder().display().to_string();
    let server = "--receive-pack=git -c receive.unpackLimit=1 -c receive.autogc=false receive-pack";
    for n in 0..22 {
        work.save("a", n.to_string(), "x");
        work.git(["push", "-q", server, &to, "main:refs/heads/other"]);
    }
    assert_eq!(packs(repo.folder()), 22);
    rig.settle().await.unwrap();
    rig.run("tidy").await.unwrap();
    assert!(packs(repo.folder()) < 5);
    in_line(&rig).await;
    whole(&repo);
}

#[tokio::test]
async fn an_empty_repository_starts_with_an_edit() {
    let rig = made(Value::Null).await;
    assert_eq!(tips(&rig), []);
    let rule = json!({ "branches": "*", "keep": true, "through_pull": true });
    rig.act(Level::Admin, "add_rule", None, rule).await.unwrap();
    let input = json!({ "text": "hello" });
    assert!(
        act_at(&rig, "write_file", "other/a", input.clone())
            .await
            .is_err()
    );
    act_at(&rig, "write_file", "main/a", input.clone())
        .await
        .unwrap();
    in_line(&rig).await;
    // From now on the rule holds.
    assert!(act_at(&rig, "write_file", "main/a", input).await.is_err());
}

/// Whoever asks the core for the history of a file gets its commits, also across
/// a rename, page after page.
#[tokio::test]
async fn the_past_of_a_file() {
    let rig = start().await;
    let write = async |text: &str, message: &str| {
        let input = json!({ "text": text, "message": message });
        act_at(&rig, "write_file", "main/a.txt", input)
            .await
            .unwrap();
        rig.wait(1000);
    };
    write("one\ntwo\nthree\n", "First").await;
    write("one\ntwo\nthree\nfour\n", "Second").await;
    let input = json!({ "to": "b.txt", "message": "Call it b" });
    act_at(&rig, "move_file", "main/a.txt", input)
        .await
        .unwrap();
    let cx = rig.cx("sam", Level::Read);
    let past = async |at: &str, after: Option<String>, limit| {
        let past = driver().past(&cx, at, after.as_deref(), limit).await;
        past.unwrap()
    };
    let all = past("main/b.txt", None, 10).await;
    let said: Vec<_> = all.iter().map(|past| past.text.as_str()).collect();
    assert_eq!(said, ["Call it b", "Second", "First"]);
    // Nobody is taken for a user because of a name in a commit.
    assert!(all.iter().all(|past| past.who.user.is_none()));
    let page = past("main/b.txt", Some(all[0].id.clone()), 1).await;
    assert_eq!(page, all[1..2]);
    let end = past("main/b.txt", Some(all[2].id.clone()), 5).await;
    assert_eq!(end, []);
    let gone = driver().past(&cx, "gone/b.txt", None, 5).await;
    assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
}

/// The screens are tried on made-up data with this manifest.
#[test]
fn the_manifest_for_the_web_is_this_one() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/web/stand-in/manifest.json");
    let mine = serde_json::to_string_pretty(&driver().manifest()).unwrap() + "\n";
    if std::env::var_os("WRITE_MANIFEST").is_some() {
        std::fs::write(path, &mine).unwrap();
    }
    let there = std::fs::read_to_string(path).unwrap_or_default();
    let how = "run WRITE_MANIFEST=1 cargo test -p nbk-repository --test driver manifest";
    assert!(there == mine, "it is out of date: {how}");
}
