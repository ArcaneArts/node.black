//! Repositories in the real tree and on real storage, with the real Git as the
//! client. What the rig only plays is real here: who may do what, taking turns,
//! undo, and what is left when the program ends.

mod attack;
mod backup;
#[path = "../driver/door.rs"]
mod door;
#[path = "../git/support/mod.rs"]
mod support;

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op, Target};
use nbk_driver::{Ask, Value, json};
use nbk_repository::Repositories;
use nbk_repository::git::{Git, Repo};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{Lab, Work, git, text, whole};
use tokio::io::AsyncReadExt;

/// A small organization with one repository, `/code`.
struct Place {
    tree: Tree,
    store: Arc<Store>,
    dana: Caller,
    folder: tempfile::TempDir,
    trouble: Arc<Mutex<Vec<String>>>,
}

fn open(folder: &Path, trouble: &Arc<Mutex<Vec<String>>>) -> (Tree, Arc<Store>) {
    let clock = AtomicI64::new(1_798_128_000_000);
    let trouble = trouble.clone();
    let store = Arc::new(Store::open(folder).unwrap());
    let tree = Tree::open(Setup {
        storage: store.clone(),
        drivers: vec![
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
            Arc::new(Repositories::default()),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: Arc::new(move || clock.fetch_add(1000, Ordering::SeqCst)),
        patience: Duration::from_secs(60),
        trouble: Arc::new(move |text| trouble.lock().unwrap().push(text.into())),
    });
    (tree.unwrap(), store)
}

async fn enter(tree: &Tree, code: &str) -> Caller {
    let user = tree
        .accept(code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
        .await
        .unwrap();
    let browser = Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await.unwrap();
    nbk_core::Caller {
        // They did that a moment ago.
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}

impl Place {
    async fn new() -> Self {
        let (folder, trouble) = (tempfile::tempdir().unwrap(), Arc::default());
        let (tree, store) = open(folder.path(), &trouble);
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let place = Self {
            dana: enter(&tree, &code).await,
            tree,
            store,
            folder,
            trouble,
        };
        let new = json!({
            "in": "/", "name": "code", "kind": "repository", "input": { "readme": true },
        });
        place.ok(&place.dana, "create", new).await;
        place
    }

    /// Ends the program and starts it again.
    fn again(self) -> Self {
        drop((self.tree, self.store));
        let (tree, store) = open(self.folder.path(), &self.trouble);
        Self {
            tree,
            store,
            ..self
        }
    }

    async fn run(&self, who: &Caller, id: &str, input: Value) -> nbk_core::Result<Value> {
        let answer = self.tree.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    async fn call(&self, who: &Caller, action: &str, input: Value) -> nbk_core::Result<Value> {
        let call = json!({ "ref": "/code", "action": action, "input": input });
        self.run(who, "call", call).await
    }

    /// A person who may do this much with the repository.
    async fn person(&self, name: &str, level: Option<&str>) -> Caller {
        let user = name.to_lowercase();
        self.ok(&self.dana, "add_avatar", json!({ "name": name }))
            .await;
        let code = self.ok(&self.dana, "invite", json!({ "user": user })).await["code"].clone();
        if let Some(level) = level {
            let share = json!({ "ref": "/code", "user": user, "level": level });
            self.ok(&self.dana, "share", share).await;
        }
        enter(&self.tree, code.as_str().unwrap()).await
    }

    /// An address where Git gets what this person gets.
    fn address(&self, who: &Caller) -> String {
        let (tree, who) = (self.tree.clone(), who.clone());
        let at: Target = "/code".parse().unwrap();
        let handle = tokio::runtime::Handle::current();
        door::open(move |ask: Ask| {
            handle.block_on(async {
                let mut answer = match tree.answer(&who, &at, ask).await {
                    Ok(answer) => answer,
                    Err(Error::NoAccess { .. }) => return (403, vec![]),
                    Err(e) => return (500, e.to_string().into_bytes()),
                };
                let mut bytes = Vec::new();
                answer.body.from.read_to_end(&mut bytes).await.unwrap();
                (answer.status, bytes)
            })
        })
    }

    async fn node(&self) -> String {
        let entry = self.ok(&self.dana, "get", json!({ "ref": "/code" })).await;
        entry["ref"].as_str().unwrap().replace("node:", "")
    }

    /// Where storage keeps the repository.
    async fn disk(&self) -> PathBuf {
        let folder = self.folder.path().join("folders").join(self.node().await);
        assert!(folder.is_dir(), "looked in the wrong place: {folder:?}");
        folder
    }

    async fn repo(&self) -> Repo {
        Git::default().open(&self.disk().await).unwrap()
    }

    /// What the records say about branches and tags.
    async fn tips(&self) -> Vec<(String, String)> {
        let query = json!({ "ref": "/code", "query": { "kind": "tip", "limit": 1000 } });
        let found = self.ok(&self.dana, "query", query).await;
        let field = |it: &Value, name: &str| it["fields"][name].as_str().unwrap().to_owned();
        let all = found["items"].as_array().unwrap().iter();
        let mut all: Vec<_> = all
            .map(|it| (field(it, "name"), field(it, "commit")))
            .collect();
        all.sort();
        all
    }

    /// The records and the folder say the same.
    async fn in_line(&self) {
        let there = self.repo().await.refs().unwrap().into_iter();
        let there: Vec<_> = there.map(|(name, id)| (name, id.to_string())).collect();
        assert_eq!(self.tips().await, there);
    }

    async fn main(&self) -> String {
        let tips = self.tips().await;
        let main = tips.iter().find(|(name, _)| name == "refs/heads/main");
        main.unwrap().1.clone()
    }

    /// Everything that happened to it, newest first: the number, who, and what.
    async fn history(&self) -> Vec<(Value, String, String)> {
        let history = json!({ "ref": "/code", "limit": 200 });
        let history = self.ok(&self.dana, "history", history).await;
        let all = history["items"].as_array().unwrap().iter();
        all.flat_map(|it| {
            let lines = it["said"].as_array().unwrap().iter();
            lines.map(|said| {
                // Two pushes at the same moment can be one step.
                let who = said.get("who").unwrap_or(&it["who"]);
                let who = who["user"]["name"].as_str().unwrap_or_default();
                let what = said["id"].as_str().unwrap();
                (it["change"].clone(), who.to_owned(), what.to_owned())
            })
        })
        .collect()
    }

    async fn undo(&self, who: &Caller, change: &Value) -> Value {
        self.ok(who, "undo", json!({ "changes": [change] })).await
    }
}

/// Runs somebody's Git without holding up the core.
async fn run<const N: usize>(at: &Path, args: [&str; N]) -> Output {
    let (at, args) = (at.to_owned(), args.map(str::to_owned));
    let done = tokio::task::spawn_blocking(move || git(&at).args(args).output().unwrap());
    done.await.unwrap()
}

async fn clone(lab: &Lab, name: &str, address: &str) -> Work {
    let folder = lab.at(name);
    let to = folder.display().to_string();
    text(run(&lab.at(""), ["clone", "-q", address, &to]).await);
    Work { folder }
}

fn refused(output: &Output, why: &str) {
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success() && said.contains(why), "{said}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_is_in_the_history_and_can_be_taken_back() {
    let place = Place::new().await;
    let sam = place.person("Sam", Some("write")).await;
    let first = place.main().await;
    let lab = Lab::new();
    let work = clone(&lab, "sam", &place.address(&sam)).await;
    let mine = work.save("a", "one", "mine").to_string();
    text(run(&work.folder, ["push", "-q", "origin", "main"]).await);

    // Right when Git is done, everybody knows, and who it was.
    assert_eq!(place.main().await, mine);
    let (pushed, who, what) = place.history().await[0].clone();
    assert_eq!((&*who, &*what), ("Sam", "pushed_one"));

    let undone = place.undo(&place.dana, &pushed).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(place.main().await, first);
    place.in_line().await;
    text(run(&work.folder, ["fetch", "-q"]).await);
    assert_eq!(work.id("origin/main").to_string(), first);

    // And that can be taken back as well.
    let undone = place.undo(&place.dana, &undone["by"][0]).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(place.main().await, mine);
    place.in_line().await;

    // Not if somebody has built on it.
    work.save("b", "two", "more");
    text(run(&work.folder, ["push", "-q", "origin", "main"]).await);
    let undone = place.undo(&place.dana, &pushed).await;
    let why = undone["skipped"][0]["why"]["why"].clone();
    assert_eq!(why, "changed_since", "{undone}");
    assert_eq!(place.main().await, work.id("main").to_string());
    whole(&place.repo().await);
    assert_eq!(place.trouble.lock().unwrap().as_slice(), [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn git_gets_what_a_person_gets() {
    let place = Place::new().await;
    let sam = place.person("Sam", None).await;
    let lee = place.person("Lee", Some("read")).await;
    let lab = Lab::new();
    let closed = place.address(&sam);
    refused(&run(&lab.at(""), ["ls-remote", &closed]).await, "403");

    let work = clone(&lab, "lee", &place.address(&lee)).await;
    work.save("a", "one", "mine");
    let push = ["push", "-q", "origin", "main"];
    refused(&run(&work.folder, push).await, "403");
    let share = json!({ "ref": "/code", "user": "lee", "level": "write" });
    place.ok(&place.dana, "share", share).await;
    text(run(&work.folder, push).await);
    place.in_line().await;

    let off = json!({ "user": "lee", "on": false });
    place.ok(&place.dana, "turn_avatar", off).await;
    refused(&run(&work.folder, ["fetch", "-q"]).await, "500");
}

/// What nobody may do to a branch, undo may not do either.
#[tokio::test(flavor = "multi_thread")]
async fn undo_does_not_get_around_what_is_protected() {
    let place = Place::new().await;
    let sam = place.person("Sam", Some("write")).await;
    let lab = Lab::new();
    let work = clone(&lab, "sam", &place.address(&sam)).await;
    let first = place.main().await;
    let mine = work.save("a", "one", "mine").to_string();
    text(run(&work.folder, ["push", "-q", "origin", "main"]).await);
    let pushed = place.history().await[0].0.clone();
    let rule = json!({ "branches": "main", "keep_history": true });
    let rule = place.call(&place.dana, "add_rule", rule).await.unwrap()["change"].clone();

    text(run(&work.folder, ["reset", "-q", "--hard", &first]).await);
    let force = run(&work.folder, ["push", "-q", "-f", "origin", "main"]).await;
    refused(&force, "this would take commits out of main");
    let undone = place.undo(&sam, &pushed).await;
    assert_eq!(undone["skipped"][0]["why"]["why"], "cannot_be_undone");
    let undone = place.undo(&sam, &rule).await;
    assert_eq!(undone["skipped"][0]["why"]["why"], "no_access");
    assert_eq!(place.main().await, mine);
    place.in_line().await;

    let undone = place.undo(&place.dana, &rule).await;
    assert_eq!(undone["skipped"], json!([]));
    let undone = place.undo(&sam, &pushed).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(place.main().await, first);
    place.in_line().await;
}

/// Whoever may write can give the main branch another name, and take that back.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_name_for_the_main_branch_can_be_taken_back() {
    let place = Place::new().await;
    let sam = place.person("Sam", Some("write")).await;
    let to = json!({ "name": "main", "to": "trunk" });
    let renamed = place.call(&sam, "rename_branch", to).await.unwrap();
    let main = async || place.repo().await.default_branch().unwrap();
    assert_eq!(main().await, "trunk");
    let undone = place.undo(&sam, &renamed["change"]).await;
    assert_eq!(undone["skipped"], json!([]));
    assert_eq!(main().await, "main");
    place.in_line().await;
}

/// The program can end at any moment.
#[tokio::test(flavor = "multi_thread")]
async fn what_nobody_heard_of_is_found_at_the_start() {
    let place = Place::new().await;
    let old = json!({ "name": "old", "from": "main" });
    place.call(&place.dana, "make_branch", old).await.unwrap();
    let new = json!({ "in": "/", "name": "bare", "kind": "repository", "input": {} });
    let bare = place.ok(&place.dana, "create", new).await["entry"]["ref"].clone();
    let (disk, lab) = (place.disk().await, Lab::new());
    let work = clone(&lab, "work", &disk.display().to_string()).await;
    let late = work.save("a", "one", "late").to_string();
    // Past the tree, as if it had ended before it could write this down.
    text(run(&work.folder, ["push", "-q", "origin", "main"]).await);
    // This was somebody who has left since.
    let mut left = git(&work.folder);
    left.env("GIT_COMMITTER_NAME", "node.black");
    left.env("GIT_COMMITTER_EMAIL", "n0longer");
    text(
        left.args(["push", "-q", "origin", "main:old"])
            .output()
            .unwrap(),
    );
    // This one was made, and then nothing was put in it.
    let bare = disk.with_file_name(bare.as_str().unwrap().replace("node:", ""));
    std::fs::remove_dir_all(&bare).unwrap();
    std::fs::create_dir(&bare).unwrap();
    assert_ne!(place.main().await, late);

    let place = place.again();
    let tree = place.tree.clone();
    let tending = tokio::spawn(async move { tree.tend().await });
    let ready = async {
        while place.main().await != late || !bare.join("HEAD").exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let ready = tokio::time::timeout(Duration::from_secs(60), ready).await;
    let trouble = place.trouble.lock().unwrap().clone();
    ready.unwrap_or_else(|_| panic!("it was not settled at the start: {trouble:?}"));
    tending.abort();
    place.in_line().await;
    let history = place.history().await.into_iter();
    let mut said: Vec<_> = history.map(|(_, who, what)| (what, who)).collect();
    said.retain(|(what, _)| what == "pushed_one");
    said.sort();
    // One is nobody that anybody here knows.
    let line = |who: &str| ("pushed_one".to_owned(), who.to_owned());
    assert_eq!(said, [line(""), line("Someone who left")]);
    let write = json!({
        "ref": "/bare/main/a", "action": "write_file", "input": { "text": "one" },
    });
    place.ok(&place.dana, "call", write).await;
    assert_eq!(place.trouble.lock().unwrap().as_slice(), [""; 0]);
}

/// Several people push and use the app at once. Nothing is lost, and each push
/// has the right name on it.
#[tokio::test(flavor = "multi_thread")]
async fn many_at_once() {
    const ROUNDS: usize = 4;
    let place = Arc::new(Place::new().await);
    let lab = Arc::new(Lab::new());
    let mut all = Vec::new();
    for name in ["Sam", "Lee", "Kim"] {
        let who = place.person(name, Some("write")).await;
        let (place, lab) = (place.clone(), lab.clone());
        all.push(tokio::spawn(async move {
            let work = clone(&lab, name, &place.address(&who)).await;
            let to = format!("main:refs/heads/{name}");
            for round in 0..ROUNDS {
                work.save("a", format!("{round}"), &format!("{name} {round}"));
                text(run(&work.folder, ["push", "-q", "origin", &to]).await);
                let tip = (format!("refs/heads/{name}"), work.id("main").to_string());
                assert!(place.tips().await.contains(&tip), "{name} {round}");
            }
        }));
    }
    let dana = place.dana.clone();
    let app = place.clone();
    all.push(tokio::spawn(async move {
        for round in 0..ROUNDS {
            let write = json!({
                "ref": format!("/code/main/{round}"),
                "action": "write_file",
                "input": { "text": "from the app" },
            });
            let done = app.ok(&dana, "call", write).await;
            if round % 2 == 0 {
                let undone = app.undo(&dana, &done["change"]).await;
                assert_eq!(undone["skipped"], json!([]));
            }
            app.call(&dana, "commits", json!({})).await.unwrap();
        }
    }));
    for one in all {
        one.await.unwrap();
    }
    place.in_line().await;
    whole(&place.repo().await);
    let history = place.history().await;
    for name in ["Sam", "Lee", "Kim"] {
        let theirs = history.iter().filter(|(_, who, what)| {
            who == name && (what.starts_with("pushed") || what == "made_branch")
        });
        assert_eq!(theirs.count(), ROUNDS, "{name}: {history:#?}");
    }
    assert_eq!(place.trouble.lock().unwrap().as_slice(), [""; 0]);
}

/// Somebody who may only read can review, and that is a change.
#[tokio::test(flavor = "multi_thread")]
async fn a_pull_request_from_a_push_to_the_merge() {
    let place = Place::new().await;
    let sam = place.person("Sam", Some("write")).await;
    let lee = place.person("Lee", Some("read")).await;
    let lab = Lab::new();
    let work = clone(&lab, "sam", &place.address(&sam)).await;
    let first = place.main().await;
    work.save("a", "one", "mine");
    let push = ["push", "-q", "origin", "main:side"];
    text(run(&work.folder, push).await);
    let open = json!({ "title": "Side", "from": "side" });
    let pull = place.call(&sam, "open_pull", open).await.unwrap()["reply"]["id"].clone();
    let on = |action: &str, input: Value| json!({ "ref": "/code", "action": action, "on": pull, "input": input });
    let review = on("review", json!({ "says": "approved", "text": "good" }));
    let reviewed = place.ok(&lee, "call", review).await;
    assert!(reviewed["change"].is_number(), "{reviewed}");
    let merge = || on("merge_pull", json!({ "how": "squash" }));
    let no = place.run(&lee, "call", merge()).await;
    assert!(matches!(no, Err(Error::NoAccess { .. })), "{no:?}");
    let merged = place.ok(&sam, "call", merge()).await;
    assert_ne!(place.main().await, first);
    place.in_line().await;

    let undone = place.undo(&sam, &merged["change"]).await;
    assert_eq!(undone["skipped"], json!([]), "{undone}");
    assert_eq!(place.main().await, first);
    place.in_line().await;
}

/// Somebody brings a repository along as one file.
#[tokio::test(flavor = "multi_thread")]
async fn one_is_made_from_an_uploaded_bundle() {
    let place = Place::new().await;
    let lab = Lab::new();
    let work = lab.work("work");
    work.save("a", "a", "one");
    work.git(["branch", "feature/x"]);
    work.git(["tag", "v1"]);
    let bundle = lab.at("bundle");
    work.git(["bundle", "create", "-q", bundle.to_str().unwrap(), "--all"]);

    let bytes = std::io::Cursor::new(std::fs::read(&bundle).unwrap());
    let op = Op::parse("upload", json!({})).unwrap();
    let blob = place.tree.send(&place.dana, op.into(), Box::new(bytes));
    let blob = serde_json::to_value(blob.await.unwrap()).unwrap();
    let make = |name: &str, bundle: &Value| json!({ "in": "/", "name": name, "kind": "repository", "input": { "bundle": bundle } });
    let made = place.ok(&place.dana, "create", make("old", &blob["id"]));
    let made = made.await["entry"]["ref"].clone();
    let query = json!({ "ref": made, "query": { "kind": "tip", "limit": 9 } });
    let tips = place.ok(&place.dana, "query", query).await["items"].clone();
    assert_eq!(tips.as_array().unwrap().len(), 3, "{tips:#}");

    // Somebody else cannot use what they did not upload.
    let sam = place.person("Sam", None).await;
    let theirs = json!({ "in": "/avatars/sam", "name": "x", "kind": "repository", "input": { "bundle": blob["id"] } });
    let refused = place.run(&sam, "create", theirs).await;
    assert_eq!(refused, Err(Error::bad_input("blob", "upload it first")));
}
