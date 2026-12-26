//! A small organization on real storage, which may connect to this computer.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op, Request, Result};
use nbk_driver::*;
use nbk_mount::Folders;
use nbk_reach::{Reach, Roots};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct World {
    pub tree: Tree,
    /// Admin of everything.
    pub dana: Caller,
    clock: Arc<AtomicI64>,
    /// Where the driver was the last time that it was asked something.
    pub last: Arc<Mutex<Option<Cx>>>,
    pub trouble: Arc<Mutex<Vec<String>>>,
    folder: tempfile::TempDir,
}

/// The driver, which remembers what it was given to work with.
struct Watched {
    folders: Folders,
    last: Arc<Mutex<Option<Cx>>>,
}

impl Watched {
    fn see(&self, cx: &Cx) {
        *self.last.lock().unwrap() = Some(cx.clone());
    }
}

impl Driver for Watched {
    fn manifest(&self) -> Manifest {
        self.folders.manifest()
    }
    fn elsewhere(&self) -> Option<&dyn Elsewhere> {
        Some(self)
    }
}

#[async_trait]
impl Elsewhere for Watched {
    async fn meet(&self, cx: &Cx, settings: Fields) -> nbk_driver::Result<Fields> {
        self.folders.meet(cx, settings).await
    }
    fn promises(&self, settings: &Value) -> Promises {
        self.folders.promises(settings)
    }
    fn place(&self, settings: &Value) -> String {
        self.folders.place(settings)
    }
    async fn list(&self, cx: &Cx, at: &str, next: Option<&str>) -> nbk_driver::Result<Listed> {
        self.see(cx);
        Elsewhere::list(&self.folders, cx, at, next).await
    }
    async fn look(&self, cx: &Cx, at: &str) -> nbk_driver::Result<Option<There>> {
        self.folders.look(cx, at).await
    }
    async fn read(&self, cx: &Cx, at: &str, v: &str, from: u64) -> nbk_driver::Result<Body> {
        Elsewhere::read(&self.folders, cx, at, v, from).await
    }
    async fn write(&self, cx: &Cx, put: Put) -> nbk_driver::Result<There> {
        self.folders.write(cx, put).await
    }
    async fn make_folder(&self, cx: &Cx, at: &str) -> nbk_driver::Result<()> {
        self.folders.make_folder(cx, at).await
    }
    async fn rename(&self, cx: &Cx, a: &str, b: &str, w: Seen<'_>) -> nbk_driver::Result<()> {
        self.folders.rename(cx, a, b, w).await
    }
    async fn remove(&self, cx: &Cx, at: &str, what: Seen<'_>) -> nbk_driver::Result<()> {
        self.folders.remove(cx, at, what).await
    }
}

/// Folders, people and files.
struct Basics;

impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        let holds = |id: &str| Kind {
            holds_nodes: true,
            ..Kind::file(id, id)
        };
        let text = Kind {
            extensions: vec!["txt".into(), "md".into()],
            ..Kind::file("text", "Text")
        };
        Manifest {
            id: "basics".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                holds("folder"),
                holds("person"),
                text,
                Kind::file("file", "File"),
            ],
        }
    }
}

impl World {
    pub async fn new(roots: Roots) -> Self {
        Self::with(Reach::new().roots(roots)).await
    }

    pub async fn with(reach: Reach) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let (time, trouble, last) = (
            clock.clone(),
            Arc::<Mutex<Vec<String>>>::default(),
            Arc::default(),
        );
        let heard = trouble.clone();
        let tree = Tree::open(Setup {
            storage: Arc::new(Store::open(folder.path()).unwrap()),
            drivers: vec![
                Arc::new(Basics),
                Arc::new(Watched {
                    folders: Folders::default().hurried(Duration::from_secs(5)),
                    last: Arc::clone(&last),
                }),
            ],
            kinds: Kinds {
                top: "folder".into(),
                users: "folder".into(),
                user: "person".into(),
                file: "file".into(),
            },
            clock: Arc::new(move || time.load(Ordering::SeqCst)),
            patience: Duration::from_secs(20),
            trouble: Arc::new(move |text| heard.lock().unwrap().push(text.into())),
        });
        let tree = tree.unwrap();
        tree.reach_through(reach).unwrap();
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(&tree, &code).await;
        let world = Self {
            tree,
            dana,
            clock,
            last,
            trouble,
            folder,
        };
        let servers = json!({ "servers": ["127.0.0.1"] });
        world.ok("allow_servers", servers).await;
        world
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        let answer = self.tree.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    /// The same as Dana, for what has to work.
    pub async fn ok(&self, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(&self.dana, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    /// Does something that can be taken back by this name.
    pub async fn named(&self, request: &str, id: &str, input: Value) {
        let request = Request {
            op: Op::parse(id, input).unwrap(),
            id: Some(request.into()),
        };
        self.tree.run(&self.dana, request).await.unwrap();
    }

    pub async fn connect(&self, settings: Value) -> Result<Value> {
        let new = json!({ "in": "/", "name": "far", "kind": "mount", "input": settings });
        self.run(&self.dana, "create", new).await
    }

    /// Adds a person who is signed in.
    pub async fn person(&self, name: &str) -> Caller {
        self.ok("add_avatar", json!({ "name": name })).await;
        let user = json!({ "user": name.to_lowercase() });
        let code = self.ok("invite", user).await["code"].clone();
        enter(&self.tree, code.as_str().unwrap()).await
    }

    pub async fn names(&self, who: &Caller, at: &str) -> Vec<String> {
        let page = self.run(who, "list", json!({ "ref": at })).await.unwrap();
        let all = page["items"].as_array().unwrap().iter();
        all.map(|it| it["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub async fn text(&self, at: &str) -> String {
        let read = self.ok("read", json!({ "ref": at })).await;
        read["text"].as_str().unwrap_or("(none)").to_owned()
    }

    /// Looks at everything over there, some time later.
    pub async fn look(&self) {
        self.wait(60_000);
        let looked = self.tree.look_everywhere().await;
        // A server that says no is told where people see it.
        if let Err(e) = looked {
            assert!(!matches!(e, nbk_core::Error::Broken { .. }), "{e}");
        }
    }

    /// Carries over everything, however often it has to be tried.
    pub async fn carry(&self) {
        for _ in 0..20 {
            self.wait(11 * 60 * 1000);
            if self.tree.carry_everything().await.unwrap() {
                return;
            }
        }
        panic!("something is never carried over: {:?}", self.trouble);
    }

    /// Every byte that is saved, to look for something that must not be there.
    pub fn saved(&self) -> Vec<u8> {
        fn add(folder: &std::path::Path, out: &mut Vec<u8>) {
            for one in std::fs::read_dir(folder).unwrap().flatten() {
                match one.file_type().unwrap().is_dir() {
                    true => add(&one.path(), out),
                    false => out.extend(std::fs::read(one.path()).unwrap_or_default()),
                }
            }
        }
        let mut out = Vec::new();
        add(self.folder.path(), &mut out);
        out
    }
}

async fn enter(tree: &Tree, code: &str) -> Caller {
    let way = nbk_core::WayIn::with_codes(vec!["kept".into()]);
    let user = tree.accept(code, way).await.unwrap();
    let browser = Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await.unwrap();
    Caller {
        // They just did.
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}
