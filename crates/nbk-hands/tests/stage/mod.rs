//! A small organization on real storage, and a real worker for a computer in it. Only
//! the network between them is made up.

use nbk_core::{
    Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op, Request, Result, WayIn,
};
use nbk_dial::{Dials, Session};
use nbk_driver::{Value, json};
use nbk_hands::Hands;
use nbk_link::words::{Hello, what};
use nbk_link::{Code, Heard, Link, Pair, Pipe, Side, link, shake};
use nbk_store::Store;
use nbk_tree::{Kinds, Tree};
use nbk_worker::desktop::Desktop;
use nbk_worker::desktop::stand_in::StandIn;
use nbk_worker::files::Files;
use nbk_worker::terminal::Terminals;
use nbk_worker::{Home, Joined, Worker};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Receiver;
use tokio::task::AbortHandle;

/// How long anything may take. The machine that runs this is busy.
pub const PATIENCE: Duration = Duration::from_secs(60);

pub struct Stage {
    pub hands: Hands,
    dials: Dials,
    /// Admin of everything.
    pub dana: Caller,
    clock: Arc<AtomicI64>,
    folder: tempfile::TempDir,
}

/// The worker of a computer, and its line for as long as there is one.
pub struct Computer {
    /// Its node.
    pub at: String,
    /// Its screens, which are made up.
    pub screen: StandIn,
    worker: Arc<Worker>,
    line: Option<AbortHandle>,
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.hang_up();
    }
}

impl Computer {
    pub fn hang_up(&mut self) {
        if let Some(line) = self.line.take() {
            line.abort();
        }
    }
}

async fn enter(tree: &Tree, code: &str) -> Caller {
    let way = WayIn::with_codes(vec!["kept".into()]);
    let user = tree.accept(code, way).await.unwrap();
    admit(tree, &user.id).await
}

async fn admit(tree: &Tree, user: &nbk_core::UserId) -> Caller {
    let browser = Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(user, browser).await.unwrap();
    Caller {
        // They just did.
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}

impl Stage {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let now = clock.clone();
        let now: Arc<dyn Fn() -> i64 + Send + Sync> = Arc::new(move || now.load(Ordering::SeqCst));
        let trouble = Arc::new(|text: &str| eprintln!("trouble: {text}"));
        let tree = Tree::open(nbk_tree::Setup {
            storage: Arc::new(Store::open(&folder.path().join("server")).unwrap()),
            drivers: vec![
                Arc::new(nbk_files::Files::default()),
                Arc::new(nbk_users::Users),
                Arc::new(nbk_computer::Computers),
            ],
            kinds: Kinds {
                top: "folder".into(),
                users: "folder".into(),
                user: "user".into(),
                file: "file".into(),
            },
            clock: now.clone(),
            patience: Duration::from_secs(20),
            trouble: trouble.clone(),
        });
        let tree = tree.unwrap();
        let setup = nbk_dial::Setup {
            core: Arc::new(tree.clone()),
            tree,
            clock: now.clone(),
            trouble,
        };
        let dials = Dials::open(setup, &folder.path().join("programs.db")).unwrap();
        let hands = Hands::new(nbk_hands::Setup {
            core: Arc::new(dials.clone()),
            dials: dials.clone(),
            clock: now,
            folder: folder.path().join("hands"),
        });
        let hands = hands.unwrap();
        let code = dials.tree().found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(dials.tree(), &code).await;
        let stage = Self {
            hands,
            dials,
            dana,
            clock,
            folder,
        };
        let work = json!({ "in": "/", "name": "work", "kind": "folder" });
        stage.ok(&stage.dana, "create", work).await;
        stage
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        self.run_as(who, id, input, None).await
    }

    /// The same, with an ID that says that this is the same request.
    pub async fn run_as(
        &self,
        who: &Caller,
        id: &str,
        input: Value,
        request: Option<&str>,
    ) -> Result<Value> {
        let mut ask = Request::from(Op::parse(id, input)?);
        ask.id = request.map(str::to_owned);
        let answer = self.hands.run(who, ask).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    pub async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    pub async fn person(&self, name: &str) -> Caller {
        let new = json!({ "name": name });
        self.ok(&self.dana, "add_avatar", new).await;
        let user = json!({ "user": name.to_lowercase() });
        let code = self.ok(&self.dana, "invite", user).await["code"].clone();
        enter(self.dials.tree(), code.as_str().unwrap()).await
    }

    /// Somebody new signs in to an avatar that nobody does.
    pub async fn comes_to(&self, user: &str) -> Caller {
        let code = self.ok(&self.dana, "invite", json!({ "user": user })).await["code"].clone();
        enter(self.dials.tree(), code.as_str().unwrap()).await
    }

    /// The same person at another device.
    pub async fn device(&self, who: &Caller) -> Caller {
        admit(self.dials.tree(), &who.user).await
    }

    pub async fn share(&self, user: &str, level: &str) {
        let share = json!({ "ref": "/work", "user": user, "level": level });
        self.ok(&self.dana, "share", share).await;
    }

    pub async fn unshare(&self, user: &str) {
        let share = json!({ "ref": "/work", "user": user });
        self.ok(&self.dana, "unshare", share).await;
    }

    /// A computer in `/work` that has just joined, and does nothing by itself.
    pub async fn join(&self) -> (String, Pair, Link, Receiver<Heard>) {
        let new = json!({ "in": "/work", "name": "workshop", "kind": "computer" });
        let at = self.ok(&self.dana, "create", new).await["entry"]["ref"].clone();
        let at = at.as_str().unwrap().to_owned();
        let code = json!({ "ref": at });
        let code = self.ok(&self.dana, "join_code", code).await["code"].clone();
        let (code, me) = (
            Code::parse(code.as_str().unwrap()).unwrap(),
            Pair::new().unwrap(),
        );
        let shaken = shake::join(self.dial(), &me, &code).await.unwrap();
        let (link, mut heard) = link::start(shaken, Side::Computer, 16);
        link.say(&Hello::default()).await.unwrap();
        heard.recv().await.expect("a welcome");
        (at, me, link, heard)
    }

    /// A computer with these settings, in `/work`.
    pub async fn computer(&self, settings: &str) -> Computer {
        let (at, me, link, _) = self.join().await;
        let key = link.them();
        drop(link);
        let home = Home::open(&self.path("worker")).unwrap();
        std::fs::write(home.settings(), settings).unwrap();
        let joined = Joined {
            server: "http://localhost:1".into(),
            key,
            me,
        };
        home.set_joined(&joined).unwrap();
        let terminals = Terminals::open(&home, std::env::current_exe().unwrap()).unwrap();
        let worker = Worker::open(&home, Arc::new(|_: &str| {})).unwrap();
        let bin = self.path("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let files = Files::with_trash(Arc::new(move |path| {
            let name = path.file_name().unwrap_or_default();
            std::fs::rename(path, bin.join(name)).map_err(|e| e.to_string())
        }));
        let worker = worker
            .giving(what::TERMINAL, Arc::new(terminals))
            .giving(what::FILES, Arc::new(files));
        let screen = StandIn::default();
        let desktop = Desktop::with(Arc::new(screen.clone()));
        let worker = worker.giving(what::DESKTOP, Arc::new(desktop));
        let mut computer = Computer {
            at,
            screen,
            worker: Arc::new(worker),
            line: None,
        };
        // What joined was only there for that.
        self.is_here(&computer, false).await;
        self.connect(&mut computer).await;
        computer
    }

    /// Waits until a computer is there, or is not.
    pub async fn is_here(&self, computer: &Computer, here: bool) {
        let ask = json!({ "ref": computer.at });
        soon(async || self.ok(&self.dana, "programs", ask.clone()).await[0]["here"] == here).await;
    }

    fn dial(&self) -> Pipe {
        let (here, there) = Pipe::pair();
        let dials = self.dials.clone();
        tokio::spawn(async move { dials.came(there, || {}).await });
        here
    }

    /// Lets a computer dial, and waits until it is there.
    pub async fn connect(&self, computer: &mut Computer) {
        let (worker, pipe) = (computer.worker.clone(), self.dial());
        let line = tokio::spawn(async move {
            let _ = worker.on(pipe).await;
        });
        computer.line = Some(line.abort_handle());
        self.is_here(computer, true).await;
    }

    /// Reads a file, or a part of it.
    pub async fn read(&self, who: &Caller, input: Value) -> Result<Vec<u8>> {
        let read = serde_json::from_value(input).unwrap();
        let (_, mut bytes) = Core::open(&self.hands, who, read).await?;
        let read = tokio::task::spawn_blocking(move || {
            let mut all = Vec::new();
            let read = std::io::Read::read_to_end(&mut bytes, &mut all);
            read.map(|_| all).map_err(|e| Error::refused(e.to_string()))
        });
        read.await.unwrap()
    }

    /// Does something with contents next to it.
    pub async fn send(&self, who: &Caller, id: &str, input: Value, all: Vec<u8>) -> Result<Value> {
        let ask = Request::from(Op::parse(id, input)?);
        let bytes = Box::new(std::io::Cursor::new(all));
        let answer = self.hands.send(who, ask, bytes).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    pub async fn open(&self, who: &Caller, at: &str, ask: Value) -> Result<Session> {
        let node = at.parse().unwrap();
        self.hands.open(who, &node, what::TERMINAL, ask).await
    }
}

/// Waits until something is so.
pub async fn soon(what: impl AsyncFn() -> bool) {
    let since = Instant::now();
    while !what().await {
        assert!(since.elapsed() < PATIENCE, "it never happened");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
