//! A server and several computers in one room, all in this one program. The way
//! between the computers is the real one, over addresses that only this computer has.

use nbk_core::op::{Read, Watch};
use nbk_core::{
    Accounts, Admit, Answer, Bytes, Caller, ConnectionKind, Contents, Core, Error, Event, Limits,
    NodeId, Op, Request, Result, WayIn,
};
use nbk_direct::{Direct, Place, Setup};
use nbk_near::Nears;
use nbk_sync::{Device, Server, Settings};
use nbk_tree::{Kinds, Tree};
use serde_json::{Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

/// The server, with Dana, who is Admin of everything.
pub struct Office {
    pub run: Arc<Runtime>,
    pub tree: Tree,
    pub nears: Nears,
    pub dana: NodeId,
    browser: OnceLock<Caller>,
    folder: tempfile::TempDir,
}

/// The way of one computer to the server.
pub struct Line {
    run: Arc<Runtime>,
    tree: Tree,
    nears: Nears,
    key: String,
    pub is: Arc<Is>,
}

/// How the line is.
#[derive(Default)]
pub struct Is {
    /// How many bytes of contents came this way.
    pub read: AtomicU64,
    /// How many bytes a second fit through. 0 is as many as there are.
    pub pace: AtomicU64,
    /// Nothing gets through.
    pub cut: AtomicBool,
}

impl Office {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let run = Arc::new(Runtime::new().unwrap());
        let tree = Tree::open(nbk_tree::Setup {
            storage: Arc::new(nbk_store::Store::open(&folder.path().join("store")).unwrap()),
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
                since.as_millis() as i64
            }),
            patience: Duration::from_secs(30),
            trouble: Arc::new(|text| eprintln!("the tree says: {text}")),
        })
        .unwrap();
        let dana = run.block_on(async {
            let code = tree.found("Tidewater", "Dana").await.unwrap().code;
            let way = WayIn::with_codes(vec!["kept".into()]);
            tree.accept(&code, way).await.unwrap().id
        });
        let nears = Nears::new(Arc::new(tree.clone()), tree.clone()).unwrap();
        let office = Self {
            run,
            tree,
            nears,
            dana,
            browser: OnceLock::new(),
            folder,
        };
        office.ok(
            "create",
            json!({ "in": "/", "name": "Work", "kind": "folder" }),
        );
        office
    }

    fn key(&self, user: &NodeId) -> String {
        let new = Admit {
            name: "a computer".into(),
            kind: ConnectionKind::Device,
            limits: Limits::NONE,
            until: None,
        };
        let made = self.run.block_on(self.tree.admit(user, new));
        made.unwrap().1
    }

    /// Does something as Dana.
    #[track_caller]
    pub fn ok(&self, id: &str, input: Value) -> Value {
        // As in a browser, right after they showed who they are.
        let who = self.browser.get_or_init(|| {
            let key = self.key(&self.dana);
            let who = self.run.block_on(self.tree.enter(&key, None)).unwrap();
            Caller {
                proved: Some(Duration::ZERO),
                ..who
            }
        });
        let op = Op::parse(id, input).unwrap();
        let done = self.run.block_on(self.nears.run(who, op.into()));
        serde_json::to_value(done.unwrap_or_else(|e| panic!("{id}: {e}"))).unwrap()
    }

    /// Somebody new, who can read what is in `/Work`.
    pub fn person(&self, name: &str) -> NodeId {
        let user = self.ok("add_avatar", json!({ "name": name }));
        let code = self.ok("invite", json!({ "user": user["id"] }));
        let code = code["code"].as_str().unwrap().to_owned();
        let way = WayIn::with_codes(vec![name.to_owned()]);
        let user = self.run.block_on(self.tree.accept(&code, way)).unwrap().id;
        self.ok(
            "share",
            json!({ "ref": "/Work", "user": user, "level": "read" }),
        );
        user
    }

    /// A film in `/Work` that comes from somewhere else.
    pub fn film(&self, name: &str, film: &[u8]) -> NodeId {
        let line = self.line(&self.dana);
        let input = json!({ "in": "/Work", "name": name });
        let bytes = Box::new(io::Cursor::new(film.to_vec()));
        let create = Op::parse("create", input).unwrap();
        match line.send(create.into(), bytes).unwrap() {
            Answer::Create(made) => made.entry.r#ref.node,
            other => panic!("{other:?}"),
        }
    }

    pub fn line(&self, user: &NodeId) -> Arc<Line> {
        Arc::new(Line {
            run: self.run.clone(),
            tree: self.tree.clone(),
            nears: self.nears.clone(),
            key: self.key(user),
            is: Arc::default(),
        })
    }

    pub fn place(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }
}

impl Line {
    fn who(&self) -> Result<Caller> {
        if self.is.cut.load(Ordering::Relaxed) {
            let what = "the server".into();
            return Err(Error::Unavailable { what });
        }
        self.run.block_on(self.tree.enter(&self.key, None))
    }

    /// Somebody cuts this computer off.
    pub fn cut_off(&self) {
        let id = self.who().unwrap().connection.unwrap();
        let off = json!({ "id": id, "on": false });
        self.run(Op::parse("set_connection", off).unwrap().into())
            .unwrap();
    }

    pub fn came(&self) -> u64 {
        self.is.read.load(Ordering::Relaxed)
    }
}

impl Server for Line {
    fn run(&self, request: Request) -> Result<Answer> {
        let who = self.who()?;
        self.run.block_on(self.nears.run(&who, request))
    }
    fn send(&self, request: Request, bytes: Bytes) -> Result<Answer> {
        let who = self.who()?;
        self.run.block_on(self.nears.send(&who, request, bytes))
    }
    fn open(&self, read: Read) -> Result<(Contents, Bytes)> {
        let who = self.who()?;
        let (contents, from) = self.run.block_on(self.nears.open(&who, read))?;
        Ok((
            contents,
            Box::new(Slow {
                from,
                of: self.is.clone(),
            }),
        ))
    }
    fn watch(&self, watch: Watch) -> Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        let who = self.who()?;
        let mut events = self.run.block_on(self.nears.watch(&who, watch))?;
        let run = self.run.clone();
        Ok(Box::new(std::iter::from_fn(move || {
            let next = async { tokio::time::timeout(Duration::from_secs(1), events.next()).await };
            run.block_on(next)
                .map_or(Some(None), |event| event.map(Some))
        })))
    }
}

/// Contents on their way over a slow line.
struct Slow {
    from: Bytes,
    of: Arc<Is>,
}

impl io::Read for Slow {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.of.cut.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::ConnectionReset.into());
        }
        let most = into.len().min(64 << 10);
        let read = self.from.read(&mut into[..most])?;
        self.of.read.fetch_add(read as u64, Ordering::Relaxed);
        match self.of.pace.load(Ordering::Relaxed) {
            0 => {}
            pace => sleep(Duration::from_secs_f64(read as f64 / pace as f64)),
        }
        Ok(read)
    }
}

/// One computer, with a real folder that is kept in step with `/Work`.
pub struct Computer {
    pub line: Arc<Line>,
    pub direct: Arc<Direct>,
    pub device: Device,
    pub folder: PathBuf,
    /// The networks it is in.
    pub at: Arc<Mutex<Vec<Place>>>,
}

impl Computer {
    /// A computer that is not in step with anything yet.
    pub fn new(office: &Office, name: &str, user: &NodeId, on: bool) -> Self {
        let line = office.line(user);
        let at = Arc::new(Mutex::new(vec![Place::loopback()]));
        let places = at.clone();
        let direct = Direct::new(Setup {
            server: line.clone(),
            runtime: office.run.handle().clone(),
            on,
            networks: Arc::new(move || places.lock().unwrap().clone()),
            least: 1000,
            port: 0,
            often: Duration::from_secs(30),
            tell: Arc::new(|_| {}),
        });
        let direct = Arc::new(direct.unwrap());
        let settings = Settings {
            name: name.into(),
            look_often: Duration::from_millis(500),
            ..Settings::default()
        };
        let state = office.place(&format!("{name}-state"));
        let device = Device::open(&state, direct.clone(), settings).unwrap();
        if std::env::var("NBK_TRACE").is_ok() {
            let (heard, name, began) = (device.hear(), name.to_owned(), Instant::now());
            std::thread::spawn(move || {
                for it in heard {
                    eprintln!("{:?} {name}: {it:?}", began.elapsed());
                }
            });
        }
        device.start(2);
        let folder = office.place(name);
        std::fs::create_dir(&folder).unwrap();
        Self {
            line,
            direct,
            device,
            folder: folder.canonicalize().unwrap(),
            at,
        }
    }

    /// Keeps `/Work` in step from now on.
    pub fn follow(&self) {
        let to = "/Work".parse().unwrap();
        let done = self
            .device
            .connect(&to, &self.folder, nbk_sync::Connect::Existing);
        done.unwrap();
    }

    pub fn has(&self, name: &str, film: &[u8]) -> bool {
        std::fs::read(self.folder.join(name)).is_ok_and(|bytes| bytes == film)
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.device.stop();
    }
}

/// Everybody hears of everybody. A device says where it is every half minute, and here
/// nobody wants to wait for that.
pub fn meet(all: &[&Computer]) {
    wait("they know of each other", || {
        for one in all {
            // Asks at once.
            one.direct.turn(one.direct.state().on);
        }
        sleep(Duration::from_millis(100));
        all.iter()
            .all(|one| !one.direct.state().on || !one.direct.state().listens.is_empty())
    });
    for one in all {
        one.direct.turn(one.direct.state().on);
    }
    sleep(Duration::from_millis(200));
}

#[track_caller]
pub fn wait(what: &str, mut is: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is() {
        assert!(began.elapsed() < Duration::from_secs(120), "never: {what}");
        sleep(Duration::from_millis(20));
    }
}

/// Bytes that are nowhere the same.
pub fn film(long: usize) -> Vec<u8> {
    let mut dice = long as u64 | 1;
    let mut out = Vec::with_capacity(long + 8);
    while out.len() < long {
        dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        out.extend((dice >> 8).to_le_bytes());
    }
    out.truncate(long);
    out
}

/// Whether some bytes of a film are anywhere in a folder.
pub fn is_in(folder: &Path, some: &[u8]) -> bool {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let path = entry.path();
            match path.is_dir() {
                true => is_in(&path, some),
                false => std::fs::read(&path)
                    .is_ok_and(|all| all.windows(some.len()).any(|at| at == some)),
            }
        })
}
