//! The desktop on the real engine, with real files, and the real tree as its server. Only the way
//! between them is missing: both are in this one process.
#![cfg(unix)]

use nbk_core::op::{Read, Watch};
use nbk_core::{
    Accounts, Admit, Answer, Bytes, Caller, ConnectionKind, Contents, Core, Entry, Error, Event,
    Limits, NodeId, Op, Request,
};
use nbk_desktop::{Away, Engine, FolderState, Glance, Real, Status, arrange, let_go, tray};
use nbk_sync::{Device, Server, Settings};
use nbk_tree::{Kinds, Setup, Tree};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, thread};
use tempfile::TempDir;
use tokio::runtime::Runtime;

/// The tree, as a server that somebody is signed in to.
#[derive(Clone)]
struct Near {
    tree: Tree,
    key: String,
    run: Arc<Runtime>,
}

impl Near {
    /// Who that is, asked each time, as the real server does.
    fn who(&self) -> nbk_core::Result<Caller> {
        self.run.block_on(self.tree.enter(&self.key, None))
    }
    /// The same server with a new key, as after signing in once more.
    fn sign_in(&self) -> Self {
        let user = self.run.block_on(self.tree.account("sam")).unwrap().id;
        let new = Admit {
            name: "Sam's MacBook".into(),
            kind: ConnectionKind::Device,
            limits: Limits::NONE,
            until: None,
        };
        let (_, key) = self.run.block_on(self.tree.admit(&user, new)).unwrap();
        Self {
            key,
            ..self.clone()
        }
    }
    /// What the server does with a key when somebody signs out with it.
    fn end(&self) {
        let id = self.who().unwrap().connection.unwrap();
        let off = json!({ "id": id, "on": false });
        self.run(Op::parse("set_connection", off).unwrap().into())
            .unwrap();
    }
}

impl Server for Near {
    fn run(&self, request: Request) -> nbk_core::Result<Answer> {
        let who = self.who()?;
        self.run.block_on(self.tree.run(&who, request))
    }
    fn send(&self, request: Request, bytes: Bytes) -> nbk_core::Result<Answer> {
        let who = self.who()?;
        self.run.block_on(self.tree.send(&who, request, bytes))
    }
    fn open(&self, read: Read) -> nbk_core::Result<(Contents, Bytes)> {
        let who = self.who()?;
        self.run.block_on(self.tree.open(&who, read))
    }
    fn watch(
        &self,
        watch: Watch,
    ) -> nbk_core::Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        let who = self.who()?;
        let mut events = self.run.block_on(self.tree.watch(&who, watch))?;
        let run = self.run.clone();
        Ok(Box::new(std::iter::from_fn(move || {
            // Now and then it says that nothing happened, like the real one.
            let next = async { tokio::time::timeout(Duration::from_secs(1), events.next()).await };
            run.block_on(next)
                .map_or(Some(None), |event| event.map(Some))
        })))
    }
}

/// One person with one computer.
struct Stage {
    server: Near,
    device: Device,
    engine: Real,
    /// Where they keep their own things.
    home: PathBuf,
    /// Where the app puts what is always synced.
    root: PathBuf,
    _all: TempDir,
}

/// What this computer holds for Sam. Waits until nobody else has it open.
fn open_device(base: &Path, server: &Near) -> Device {
    let settings = Settings {
        name: "Sam's MacBook".into(),
        // So long that a test sees whether anybody says that something changed.
        look_often: Duration::from_secs(3600),
        ..Settings::default()
    };
    let began = Instant::now();
    loop {
        match Device::open(
            &base.join("device"),
            Arc::new(server.clone()),
            settings.clone(),
        ) {
            Err(nbk_sync::Error::InUse { .. }) if began.elapsed() < Duration::from_secs(30) => {
                thread::sleep(Duration::from_millis(50));
            }
            done => return done.unwrap(),
        }
    }
}

impl Stage {
    fn new() -> Self {
        let stage = Self::before_it_looked_around();
        stage.device.start(2);
        stage
    }

    /// The moment after signing in. The device knows nothing of the server yet.
    fn before_it_looked_around() -> Self {
        let all = tempfile::tempdir().unwrap();
        // The system's temporary folder is behind a link on a Mac.
        let base = all.path().canonicalize().unwrap();
        let run = Arc::new(Runtime::new().unwrap());
        let tree = Tree::open(Setup {
            storage: Arc::new(nbk_store::Store::open(&base.join("server")).unwrap()),
            drivers: vec![
                Arc::new(nbk_files::Files::default()),
                Arc::new(nbk_users::Users),
            ],
            kinds: Kinds {
                top: "folder".into(),
                users: "folder".into(),
                user: "user".into(),
                file: "file".into(),
            },
            clock: Arc::new(|| {
                let since = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
                i64::try_from(since.as_millis()).unwrap()
            }),
            patience: Duration::from_secs(20),
            trouble: Arc::new(|text| eprintln!("the tree: {text}")),
        })
        .unwrap();
        let key = run.block_on(async {
            let code = tree.found("Tidewater", "Sam").await.unwrap().code;
            let way = nbk_core::WayIn::with_codes(vec!["kept".into()]);
            let sam = tree.accept(&code, way).await.unwrap();
            let new = Admit {
                name: "Sam's MacBook".into(),
                kind: ConnectionKind::Device,
                limits: Limits::NONE,
                until: None,
            };
            tree.admit(&sam.id, new).await.unwrap().1
        });
        let server = Near { tree, key, run };
        let device = open_device(&base, &server);
        let engine = Real::new(device.clone(), |at| at.to_string());
        let (home, root) = (base.join("home"), base.join("home/node.black"));
        fs::create_dir_all(&home).unwrap();
        Self {
            server,
            device,
            engine,
            home,
            root,
            _all: all,
        }
    }

    /// Sam signs in once more on the same computer, with the program started anew.
    fn sign_in_again(mut self) -> Self {
        self.device.stop();
        let server = self.server.sign_in();
        let base = self._all.path().canonicalize().unwrap();
        // Whoever holds on to the old one has to let go of it first.
        let elsewhere = tempfile::tempdir().unwrap();
        let other = Device::open(
            elsewhere.path(),
            Arc::new(server.clone()),
            Settings::default(),
        );
        self.device = other.unwrap();
        self.engine = Real::new(self.device.clone(), |at| at.to_string());
        self.device = open_device(&base, &server);
        self.engine = Real::new(self.device.clone(), |at| at.to_string());
        self.server = server;
        self.device.start(2);
        self
    }

    /// Does something on the server, as if on another computer.
    fn ask(&self, op: &str, input: Value) -> Result<Value, Error> {
        let answer = self.server.run(Op::parse(op, input).unwrap().into())?;
        Ok(serde_json::to_value(answer).unwrap())
    }
    fn text(&self, path: &str) -> Option<String> {
        let read = self.ask("read", json!({ "ref": path })).ok()?;
        read["text"].as_str().map(str::to_owned)
    }
    fn make(&self, within: &str, name: &str, text: Option<&str>) -> Entry {
        let mut input = json!({ "in": within, "name": name });
        match text {
            Some(text) => input["text"] = text.into(),
            None => input["kind"] = "folder".into(),
        }
        let made = self.ask("create", input).unwrap();
        serde_json::from_value(made["entry"].clone()).unwrap()
    }

    /// Waits until something is so. The engine waits for a folder to be quiet before it reads it.
    fn until(&self, what: &str, so: impl Fn(&Status) -> bool) -> Status {
        let began = Instant::now();
        loop {
            let now = self.engine.status().unwrap();
            if so(&now) {
                return now;
            }
            assert!(
                began.elapsed() < Duration::from_secs(60),
                "never {what}: {now:#?}"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn in_step(&self) -> Status {
        self.until("in step", |now| {
            let calm = |one: &nbk_desktop::Folder| one.state == FolderState::Fine && one.left == 0;
            now.online && now.waiting + now.coming == 0 && now.folders.iter().all(calm)
        })
    }
    fn arrange(&self) {
        assert_eq!(arrange(&self.engine, &self.root).unwrap(), [""; 0]);
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.device.stop();
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut all: Vec<String> = fs::read_dir(folder)
        .map(|all| {
            all.map(|one| one.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    // Ours, and nobody looks for it.
    all.retain(|name| !name.starts_with('.'));
    all.sort();
    all
}

#[test]
fn a_folder_somebody_has_goes_into_the_tree_and_stays_where_it_is() {
    let stage = Stage::new();
    let photos = stage.home.join("Harbor photos");
    fs::create_dir_all(photos.join("boats")).unwrap();
    fs::write(photos.join("list.txt"), "dusk, dawn").unwrap();
    fs::write(photos.join("boats/ropes.txt"), "long ones").unwrap();

    let brought = stage.engine.bring(&photos, None).unwrap();
    assert!(brought.mine);
    assert_eq!(brought.name, "Harbor photos");
    stage.until("on the server", |_| {
        stage
            .text(&format!("{}/boats/ropes.txt", brought.place))
            .as_deref()
            == Some("long ones")
    });
    let now = stage.in_step();
    assert_eq!(now.folders[0].path, photos);
    assert_eq!(names(&photos), ["boats", "list.txt"]);
    let shown = tray(&now, None, Some(&stage.home));
    assert_eq!(
        (shown.glance, shown.folders[0].place.as_str()),
        (Glance::InStep, "~/Harbor photos")
    );

    // And both ways from here on.
    fs::write(photos.join("list.txt"), "dusk, dawn, noon").unwrap();
    let list = format!("{}/list.txt", brought.place);
    stage.until("changed on the server", |_| {
        stage.text(&list).as_deref() == Some("dusk, dawn, noon")
    });
    stage.make(&brought.place, "from elsewhere.txt", Some("hello"));
    let there = photos.join("from elsewhere.txt");
    stage.until("on the disk", |_| {
        fs::read_to_string(&there).is_ok_and(|text| text == "hello")
    });
}

/// The first thing somebody does after signing in for the first time.
#[test]
fn a_folder_can_be_the_very_first_thing() {
    let stage = Stage::before_it_looked_around();
    let photos = stage.home.join("photos");
    fs::create_dir(&photos).unwrap();
    fs::write(photos.join("a.txt"), "a").unwrap();
    let brought = stage.engine.bring(&photos, None).unwrap();
    stage.device.start(2);
    let there = format!("{}/a.txt", brought.place);
    stage.until("on the server", |_| stage.text(&there).is_some());
    stage.in_step();
    let mine = stage.ask("list", json!({ "ref": "/avatars/sam" })).unwrap();
    assert_eq!(mine["items"].as_array().unwrap().len(), 1, "{mine}");
}

/// What most people have after the first start: their own folder is always here, and a folder from
/// Finder goes into it in the tree. On this computer it is there once, where they had it.
#[test]
fn a_folder_somebody_has_is_not_there_twice() {
    let stage = Stage::new();
    let sam = stage.ask("get", json!({ "ref": "/avatars/sam" })).unwrap();
    let sam: Entry = serde_json::from_value(sam).unwrap();
    stage.make("/avatars/sam", "diary.txt", Some("monday"));
    stage.engine.always(&sam.r#ref.node, true).unwrap();
    stage.until("in a folder", |_| {
        stage.arrange();
        stage.root.join("sam/diary.txt").exists()
    });

    let photos = stage.home.join("Harbor photos");
    fs::create_dir(&photos).unwrap();
    fs::write(photos.join("list.txt"), "dusk").unwrap();
    let brought = stage.engine.bring(&photos, None).unwrap();
    assert_eq!(brought.place, "/avatars/sam/Harbor photos");
    let list = "/avatars/sam/Harbor photos/list.txt";
    stage.until("on the server", |_| {
        stage.text(list).as_deref() == Some("dusk")
    });
    stage.in_step();
    assert_eq!(names(&stage.root.join("sam")), ["diary.txt"]);

    // Both go on, each in its place.
    fs::write(photos.join("list.txt"), "dawn").unwrap();
    fs::write(stage.root.join("sam/diary.txt"), "tuesday").unwrap();
    stage.until("changed on the server", |_| {
        stage.text(list).as_deref() == Some("dawn")
            && stage.text("/avatars/sam/diary.txt").as_deref() == Some("tuesday")
    });
    stage.arrange();
    let now = stage.in_step();
    assert_eq!(now.folders.len(), 2, "{:?}", now.folders);
    assert_eq!(names(&stage.root.join("sam")), ["diary.txt"]);
    assert_eq!(names(&photos), ["list.txt"]);
}

/// If it cannot be synced, nothing of it is left behind in the tree.
#[test]
fn a_folder_that_cannot_be_synced_leaves_nothing_behind() {
    let stage = Stage::new();
    let photos = stage.home.join("photos");
    fs::create_dir_all(photos.join("boats")).unwrap();
    stage.engine.bring(&photos, None).unwrap();
    stage.in_step();
    // It is inside of one that is synced already.
    assert!(stage.engine.bring(&photos.join("boats"), None).is_err());
    let mine = stage.ask("list", json!({ "ref": "/avatars/sam" })).unwrap();
    assert_eq!(mine["items"].as_array().unwrap().len(), 1, "{mine}");
}

#[test]
fn it_can_go_into_any_place_in_the_tree() {
    let stage = Stage::new();
    let projects = stage.make("/", "projects", None);
    let plans = stage.home.join("plans");
    fs::create_dir(&plans).unwrap();
    fs::write(plans.join("a.txt"), "a").unwrap();
    let brought = stage
        .engine
        .bring(&plans, Some(&projects.r#ref.node))
        .unwrap();
    assert_eq!(
        (brought.place.as_str(), brought.mine),
        ("/projects/plans", false)
    );
    stage.until("on the server", |_| {
        stage.text("/projects/plans/a.txt").is_some()
    });
}

#[test]
fn what_is_always_synced_stands_in_a_folder_of_its_name() {
    let stage = Stage::new();
    let mut both: Vec<NodeId> = vec![];
    for within in ["sketches", "archive"] {
        stage.make("/", within, None);
        let api = stage.make(&format!("/{within}"), "api", None);
        stage.make(&format!("/{within}/api"), "from.txt", Some(within));
        both.push(api.r#ref.node);
    }
    // Something of theirs has the plain name already.
    fs::create_dir_all(stage.root.join("api")).unwrap();
    fs::write(stage.root.join("api/mine.txt"), "mine").unwrap();
    for node in &both {
        stage.engine.always(node, true).unwrap();
    }
    stage.arrange();
    let (one, two) = (
        stage.root.join("api (sketches)"),
        stage.root.join("api (archive)"),
    );
    stage.until("on the disk", |_| {
        [(&one, "sketches"), (&two, "archive")]
            .iter()
            .all(|(folder, text)| {
                fs::read_to_string(folder.join("from.txt")).is_ok_and(|it| it == *text)
            })
    });
    stage.in_step();
    // Once is enough.
    stage.arrange();
    assert_eq!(
        names(&stage.root),
        ["api", "api (archive)", "api (sketches)"]
    );
    assert_eq!(names(&stage.root.join("api")), ["mine.txt"]);
}

/// Signing out ends the key on the server, and whoever still asks with it hears that it was cut
/// off. The engine was still asking, took that for somebody locking out this Mac, and emptied the
/// folders. After that they stayed away for good, also for whoever had just signed in again.
#[test]
fn signing_out_and_in_again_leaves_every_folder_in_step() {
    let stage = Stage::new();
    let sam = stage.ask("get", json!({ "ref": "/avatars/sam" })).unwrap();
    let sam: Entry = serde_json::from_value(sam).unwrap();
    stage.make("/avatars/sam", "diary.txt", Some("monday"));
    stage.engine.always(&sam.r#ref.node, true).unwrap();
    let diary = stage.root.join("sam/diary.txt");
    stage.until("on the disk", |_| {
        stage.arrange();
        diary.exists()
    });
    let plans = stage.home.join("Sail plans");
    fs::create_dir(&plans).unwrap();
    fs::write(plans.join("jib.txt"), "small").unwrap();
    stage.engine.bring(&plans, None).unwrap();
    stage.in_step();

    // Somebody signs out, and everything that still asks hears no.
    stage.device.sign_out();
    stage.server.end();
    assert!(matches!(stage.ask("me", json!({})), Err(Error::CutOff)));
    for _ in 0..20 {
        let _ = stage.device.step();
    }
    assert_eq!(fs::read_to_string(&diary).unwrap(), "monday");
    fs::write(&diary, "tuesday, signed out").unwrap();
    fs::write(plans.join("main.txt"), "large").unwrap();

    let stage = stage.sign_in_again();
    stage.until("it goes on", |_| {
        stage.text("/avatars/sam/diary.txt").as_deref() == Some("tuesday, signed out")
            && stage.text("/avatars/sam/Sail plans/main.txt").as_deref() == Some("large")
    });
    stage.arrange();
    let now = stage.in_step();
    assert_eq!(now.folders.len(), 2, "{:?}", now.folders);
    assert_eq!(names(&stage.root), ["sam"]);
    assert_eq!(names(&plans), ["jib.txt", "main.txt"]);
}

/// Somebody took the access away and gave it back, and this person wants the folder here again. The
/// folder that was lost kept its place for good once, and nothing came.
#[test]
fn a_folder_that_was_closed_can_come_again() {
    let stage = Stage::new();
    let api = stage.make("/", "api", None);
    stage.make("/api", "plan.txt", Some("the plan"));
    stage.engine.always(&api.r#ref.node, true).unwrap();
    stage.arrange();
    let plan = stage.root.join("api/plan.txt");
    stage.until("on the disk", |_| plan.exists());
    stage.in_step();
    stage.ask("trash", json!({ "ref": "/api" })).unwrap();
    stage.until("lost", |now| {
        now.folders.iter().all(|one| one.state == FolderState::Lost)
    });
    assert!(!plan.exists());

    let back = json!({ "ref": format!("node:{}", api.r#ref.node) });
    stage.ask("restore", back).unwrap();
    stage.until("there again", |_| {
        // Whether it is still chosen is not what this is about.
        let _ = stage.engine.always(&api.r#ref.node, true);
        stage.arrange();
        fs::read_to_string(&plan).is_ok_and(|text| text == "the plan")
    });
    assert_eq!(names(&stage.root), ["api"]);
}

/// Switching "Always sync" off takes files from the disk, so this is where one could be lost.
#[test]
fn what_leaves_this_computer_is_only_what_the_server_has() {
    let stage = Stage::new();
    let api = stage.make("/", "api", None);
    stage.make("/api", "plan.txt", Some("the plan"));
    stage.engine.always(&api.r#ref.node, true).unwrap();
    stage.arrange();
    let folder = stage.root.join("api");
    stage.until("on the disk", |_| folder.join("plan.txt").exists());
    stage.in_step();

    // One is saved right before, and one the server never gets.
    fs::write(folder.join("last words.txt"), "a moment ago").unwrap();
    std::os::unix::fs::symlink("/etc/hosts", folder.join("hosts")).unwrap();
    stage.engine.always(&api.r#ref.node, false).unwrap();
    stage.arrange();
    let away = |now: &Status| matches!(now.folders[0].state, FolderState::PutAway { .. });
    let now = stage.until("put away", away);
    assert_eq!(names(&folder), ["hosts"]);
    assert_eq!(stage.text("/api/plan.txt").as_deref(), Some("the plan"));
    assert_eq!(
        stage.text("/api/last words.txt").as_deref(),
        Some("a moment ago")
    );

    // The tray says that something stayed, and it is still there after that was read.
    let need = tray(&now, None, Some(&stage.home)).needs.remove(0);
    assert!(need.why.contains("stayed in ~/node.black/api"), "{need:?}");
    let_go(&stage.engine, now.folders[0].id).unwrap();
    stage.arrange();
    assert_eq!(names(&stage.root), ["api"]);
    assert_eq!(names(&folder), ["hosts"]);
    assert!(stage.engine.status().unwrap().folders.is_empty());
}

/// The one that matters: nothing goes anywhere, and nothing comes back by itself.
#[test]
fn a_folder_that_is_let_go_stays_as_it_is() {
    let stage = Stage::new();
    let photos = stage.home.join("photos");
    fs::create_dir(&photos).unwrap();
    fs::write(photos.join("a.txt"), "a").unwrap();
    let brought = stage.engine.bring(&photos, None).unwrap();
    let there = format!("{}/a.txt", brought.place);
    stage.until("on the server", |_| stage.text(&there).is_some());
    let folder = stage.in_step().folders[0].id;

    let_go(&stage.engine, folder).unwrap();
    stage.arrange();
    assert_eq!(names(&photos), ["a.txt"]);
    assert_eq!(names(&stage.root), [""; 0]);
    assert!(stage.engine.status().unwrap().folders.is_empty());
    assert!(stage.engine.chosen().unwrap().is_empty());

    // Neither side hears of the other any more.
    fs::remove_file(photos.join("a.txt")).unwrap();
    thread::sleep(Duration::from_secs(3));
    assert_eq!(stage.text(&there).as_deref(), Some("a"));
}

#[test]
fn a_folder_that_was_moved_removes_nothing_and_can_be_found_again() {
    let stage = Stage::new();
    let photos = stage.home.join("photos");
    fs::create_dir(&photos).unwrap();
    for n in 0..5 {
        fs::write(photos.join(format!("{n}.txt")), "here").unwrap();
    }
    let brought = stage.engine.bring(&photos, None).unwrap();
    let first = format!("{}/0.txt", brought.place);
    stage.until("on the server", |_| stage.text(&first).is_some());
    let folder = stage.in_step().folders[0].id;

    let elsewhere = stage.home.join("old photos");
    fs::rename(&photos, &elsewhere).unwrap();
    stage.device.look_now(folder);
    let now = stage.until("away", |now| {
        now.folders[0].state == FolderState::Away(Away::Missing)
    });
    let shown = tray(&now, None, Some(&stage.home));
    assert_eq!(shown.glance, Glance::Stuck);
    assert!(
        shown.needs[0]
            .why
            .contains("Nothing was removed on the server.")
    );
    let listed = stage.ask("list", json!({ "ref": brought.place })).unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 5);

    stage.engine.moved(folder, &elsewhere).unwrap();
    fs::write(elsewhere.join("0.txt"), "found").unwrap();
    stage.until("in step again", |_| {
        stage.text(&first).as_deref() == Some("found")
    });
    stage.in_step();
}

#[test]
fn what_changed_last_is_about_what_is_kept_here() {
    let stage = Stage::new();
    let plans = stage.make("/", "plans", None);
    stage.make("/", "elsewhere.md", Some("one"));
    stage.engine.always(&plans.r#ref.node, true).unwrap();
    stage.make("/plans", "launch.md", Some("one"));
    // The server is asked at most every fifteen seconds.
    let now = stage.until("told", |now| {
        now.lately.iter().any(|one| one.name == "launch.md")
    });
    let launch = now
        .lately
        .iter()
        .find(|one| one.name == "launch.md")
        .unwrap();
    assert_eq!((launch.did.as_str(), &launch.who), ("added it", &None));
    assert!(
        !now.lately.iter().any(|one| one.name == "elsewhere.md"),
        "{:?}",
        now.lately
    );
}
