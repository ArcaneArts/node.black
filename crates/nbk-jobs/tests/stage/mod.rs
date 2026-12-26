//! A small organization on real storage, and computers that do what a test tells
//! them.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op, Result, WayIn};
use nbk_dial::Dials;
use nbk_driver::*;
use nbk_jobs::Jobs;
use nbk_link::words::jobs::{Ask, Ended, Put, Said, Spec};
use nbk_link::words::{Facts, Gives, Having, Hello};
use nbk_link::{Code, Heard, Link, Pair, Piece, Pipe, Public, Side, Stream, shake};
use nbk_store::Store;
use nbk_tree::{Kinds, Tree};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use tokio::sync::mpsc::Receiver;
use tokio::task::AbortHandle;
use tokio::time::timeout;

/// How long to wait for a computer that vanished, by the clock of the test.
pub const GRACE: i64 = 90_000;
/// How long anything may really take. The machine that runs this is busy.
const PATIENCE: Duration = Duration::from_secs(30);

/// What goes on by itself, until this is dropped.
struct Tending(Vec<AbortHandle>);

impl Drop for Tending {
    fn drop(&mut self) {
        self.0.iter().for_each(AbortHandle::abort);
    }
}

pub struct Stage {
    pub jobs: Jobs,
    pub dials: Dials,
    pub dana: Caller,
    clock: Arc<AtomicI64>,
    tending: Tending,
    folder: tempfile::TempDir,
}

fn open(folder: &Path, clock: &Arc<AtomicI64>) -> (Dials, Jobs) {
    let clock = clock.clone();
    let clock: Arc<dyn Fn() -> i64 + Send + Sync> = Arc::new(move || clock.load(Ordering::SeqCst));
    let trouble = Arc::new(|text: &str| eprintln!("trouble: {text}"));
    let tree = Tree::open(nbk_tree::Setup {
        storage: Arc::new(Store::open(folder).unwrap()),
        drivers: vec![
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
            Arc::new(nbk_computer::Computers),
            Arc::new(Robots),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: clock.clone(),
        patience: Duration::from_secs(20),
        trouble: trouble.clone(),
    });
    let tree = tree.unwrap();
    let dials = nbk_dial::Setup {
        core: Arc::new(tree.clone()),
        tree,
        clock: clock.clone(),
        trouble: trouble.clone(),
    };
    let dials = Dials::open(dials, &folder.join("programs.db")).unwrap();
    let jobs = nbk_jobs::Setup {
        core: Arc::new(dials.clone()),
        dials: dials.clone(),
        clock,
        trouble,
        grace: Some(GRACE),
    };
    let jobs = Jobs::open(jobs, &folder.join("jobs")).unwrap();
    (dials, jobs)
}

async fn enter(tree: &Tree, code: &str) -> Caller {
    let user = tree
        .accept(code, WayIn::with_codes(vec!["kept".into()]))
        .await
        .unwrap();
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

impl Stage {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let (dials, jobs) = open(folder.path(), &clock);
        let code = dials.tree().found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(dials.tree(), &code).await;
        let mut stage = Self {
            jobs,
            dials,
            dana,
            clock,
            tending: Tending(vec![]),
            folder,
        };
        stage.tend();
        stage.make("/", "work", "folder").await;
        stage
    }

    fn tend(&mut self) {
        let jobs = self.jobs.clone();
        let tree = self.dials.tree().clone();
        self.tending = Tending(vec![
            tokio::spawn(async move { jobs.tend().await }).abort_handle(),
            tokio::spawn(async move { tree.tend().await }).abort_handle(),
        ]);
    }

    /// Ends the server and starts it again.
    pub async fn again(self) -> Self {
        let Self {
            jobs,
            dials,
            dana,
            clock,
            tending,
            folder,
        } = self;
        drop(tending);
        for here in dials.all_here() {
            here.link.hang_up();
        }
        drop((jobs, dials));
        // Whatever still ran has let go of the files by then.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let (dials, jobs) = open(folder.path(), &clock);
        let mut stage = Self {
            jobs,
            dials,
            dana,
            clock,
            tending: Tending(vec![]),
            folder,
        };
        stage.tend();
        stage
    }

    pub fn path(&self) -> &Path {
        self.folder.path()
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        let answer = self.jobs.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    #[track_caller]
    pub fn ok(&self, who: &Caller, id: &str, input: Value) -> impl Future<Output = Value> {
        let at = std::panic::Location::caller();
        async move {
            let sent = input.to_string();
            let answer = self.run(who, id, input).await;
            answer.unwrap_or_else(|e| panic!("{at}: {id} {sent}: {e}"))
        }
    }

    pub async fn person(&self, name: &str) -> Caller {
        self.ok(&self.dana, "add_avatar", json!({ "name": name }))
            .await;
        let user = json!({ "user": name.to_lowercase() });
        let code = self.ok(&self.dana, "invite", user).await["code"].clone();
        enter(self.dials.tree(), code.as_str().unwrap()).await
    }

    /// Somebody new signs in to an avatar that nobody does.
    pub async fn comes_to(&self, user: &str) -> Caller {
        let code = self.ok(&self.dana, "invite", json!({ "user": user })).await["code"].clone();
        enter(self.dials.tree(), code.as_str().unwrap()).await
    }

    /// An AI on somebody's avatar.
    pub async fn ai(&self, who: &Caller) -> Caller {
        let new = json!({ "name": "Claude", "kind": "mcp" });
        let key = self.ok(who, "connect", new).await["key"].clone();
        let tree = self.dials.tree();
        tree.enter(key.as_str().unwrap(), None).await.unwrap()
    }

    pub async fn make_as(&self, who: &Caller, folder: &str, name: &str, kind: &str) -> String {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = self.ok(who, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    pub async fn make(&self, folder: &str, name: &str, kind: &str) -> String {
        self.make_as(&self.dana, folder, name, kind).await
    }

    pub async fn share(&self, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level });
        self.ok(&self.dana, "share", share).await;
    }

    pub async fn unshare(&self, at: &str, user: &str) {
        self.ok(&self.dana, "unshare", json!({ "ref": at, "user": user }))
            .await;
    }

    /// Starts a job, and gives its ID.
    pub async fn start(&self, who: &Caller, mut job: Value) -> String {
        if job["ref"].is_null() {
            job["ref"] = "/work".into();
        }
        let job = self.ok(who, "start_job", job).await;
        job["id"].as_str().unwrap().to_owned()
    }

    pub async fn job(&self, id: &str) -> Value {
        self.ok(&self.dana, "get_job", json!({ "id": id })).await
    }

    /// Waits until a job is as it should be.
    #[track_caller]
    pub fn soon(&self, id: &str, fine: impl Fn(&Value) -> bool) -> impl Future<Output = Value> {
        let at = std::panic::Location::caller();
        async move {
            let since = std::time::Instant::now();
            loop {
                let job = self.job(id).await;
                if fine(&job) {
                    return job;
                }
                assert!(
                    since.elapsed() < PATIENCE,
                    "{at}: it stays like this: {job:#}"
                );
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }

    /// Everything a job printed the last time.
    pub async fn printed(&self, who: &Caller, id: &str) -> String {
        let ask = json!({ "id": id });
        self.ok(who, "job_output", ask).await["text"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// A computer that is there, with a place in the tree.
    pub async fn computer(&self, folder: &str, name: &str, hello: Hello) -> Computer {
        self.computer_of(&self.dana, folder, name, hello).await
    }

    pub async fn computer_of(
        &self,
        who: &Caller,
        folder: &str,
        name: &str,
        hello: Hello,
    ) -> Computer {
        let at = self.make_as(who, folder, name, "computer").await;
        self.joins_at(who, at, hello).await
    }

    /// Another program joins at a computer, in place of the one before.
    pub async fn joins_at(&self, who: &Caller, at: String, hello: Hello) -> Computer {
        let code = self.ok(who, "join_code", json!({ "ref": at })).await;
        let code = Code::parse(code["code"].as_str().unwrap()).unwrap();
        let key = Pair::new().unwrap();
        let shaken = shake::join(self.dial(), &key, &code).await.unwrap();
        let server = shaken.them;
        Computer::new(at, key, server, shaken, hello).await
    }

    fn dial(&self) -> Pipe {
        let (here, there) = Pipe::pair();
        let dials = self.dials.clone();
        tokio::spawn(async move { dials.came(there, || {}).await });
        here
    }

    /// Somebody pulls the plug of a computer. Comes back once the server knows.
    pub async fn vanishes(&self, computer: Computer) -> Gone {
        computer.link.hang_up();
        loop {
            let now = self
                .ok(&self.dana, "programs", json!({ "ref": computer.at }))
                .await;
            if now[0]["here"] == false {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // Whoever attends to a job there notices a moment later, and counts from then.
        // The clock of the test must not jump before that.
        tokio::time::sleep(Duration::from_secs(1)).await;
        Gone {
            at: computer.at,
            key: computer.key,
            server: computer.server,
            hello: computer.hello,
        }
    }

    /// The same computer dials in again, and says what it still has.
    pub async fn back(&self, gone: Gone, jobs: Vec<Having>) -> Computer {
        let Gone {
            at,
            key,
            server,
            hello,
        } = gone;
        let shaken = shake::come_back(self.dial(), &key, &server).await.unwrap();
        Computer::new(at, key, server, shaken, Hello { jobs, ..hello }).await
    }
}

/// What a computer says that takes everything.
pub fn hello(cores: u32) -> Hello {
    Hello {
        program: "0.0.0".into(),
        facts: Facts {
            system: "linux".into(),
            processor: "arm64".into(),
            cores,
            memory: 16 << 30,
            containers: "docker 27.4.0".into(),
            ..Facts::default()
        },
        gives: Gives {
            cores,
            memory: 8 << 30,
            commands: true,
            tags: vec![],
            to: [("jobs".to_owned(), vec!["*".to_owned()])].into(),
        },
        jobs: vec![],
    }
}

/// A computer that does what a test tells it.
pub struct Computer {
    pub at: String,
    key: Pair,
    server: Public,
    pub link: Link,
    heard: Receiver<Heard>,
    hello: Hello,
}

/// One that went away.
pub struct Gone {
    pub at: String,
    key: Pair,
    server: Public,
    hello: Hello,
}

/// A job that a computer has.
pub struct Have {
    pub which: Having,
    pub spec: Spec,
    pub who: String,
    pub files: Vec<(String, Vec<u8>)>,
    pub stream: Stream,
}

impl Computer {
    async fn new(
        at: String,
        key: Pair,
        server: Public,
        shaken: nbk_link::Shaken,
        hello: Hello,
    ) -> Self {
        let (link, mut heard) = nbk_link::link::start(shaken, Side::Computer, 64);
        link.say(&hello).await.unwrap();
        let Some(Heard::Said(_)) = heard.recv().await else {
            panic!("no welcome: {:?}", link.over().await);
        };
        Self {
            at,
            key,
            server,
            link,
            heard,
            hello,
        }
    }

    /// The next thing the server wants, if it wants something soon.
    pub async fn asked(&mut self, soon: Duration) -> Option<(String, Ask, Stream)> {
        match timeout(soon, self.heard.recv()).await.ok()? {
            Some(Heard::Opened(open, stream)) => {
                let ask = serde_json::from_value(open.ask).unwrap();
                Some((open.who.handle, ask, stream))
            }
            _ => None,
        }
    }

    /// Whether nothing comes for a while.
    pub async fn is_idle(&mut self) -> bool {
        self.asked(Duration::from_millis(2500)).await.is_none()
    }

    /// Takes the next job, with its files.
    #[track_caller]
    pub fn take(&mut self) -> impl Future<Output = Have> {
        let at = std::panic::Location::caller();
        async move {
            let Some((who, ask, mut stream)) = self.asked(PATIENCE).await else {
                panic!("{at}: no job came");
            };
            let Ask::Start { job, turn, spec } = ask else {
                panic!("{at}: {ask:?}");
            };
            stream.out.note(&Said::Yes).await.unwrap();
            let mut files: Vec<(String, Vec<u8>)> = Vec::new();
            loop {
                match stream.into.next().await.unwrap() {
                    Piece::Bytes(bytes) => files.last_mut().unwrap().1.extend(bytes),
                    Piece::Note(note) => match serde_json::from_value(note).unwrap() {
                        Put::File { path, .. } => files.push((path, vec![])),
                        Put::Go => break,
                        Put::Kept => panic!("too soon"),
                    },
                    Piece::End => panic!("{at}: it ended"),
                }
            }
            Have {
                which: Having { job, turn },
                spec: *spec,
                who,
                files,
                stream,
            }
        }
    }

    /// Goes on with a job from before. Gives how much of it the server has.
    pub async fn go_on(&mut self) -> (u64, Stream) {
        let (_, ask, stream) = self.asked(PATIENCE).await.expect("nobody asks for it");
        let Ask::Attach { have, .. } = ask else {
            panic!("{ask:?}");
        };
        stream.out.note(&Said::Yes).await.unwrap();
        (have, stream)
    }
}

/// Says how a job ended, and waits until the server has kept it.
pub async fn end(stream: &mut Stream, code: i32) {
    let ended = Ended {
        code: Some(code),
        ..Ended::default()
    };
    stream.out.note(&Said::Over(ended)).await.unwrap();
    stream.out.note(&Said::Done).await.unwrap();
    assert_eq!(stream.into.note::<Put>().await, Ok(Some(Put::Kept)));
}

impl Have {
    pub async fn print(&self, text: &str) {
        self.stream.out.send(text.as_bytes()).await.unwrap();
    }

    pub async fn end(mut self, code: i32) {
        end(&mut self.stream, code).await;
    }
}

/// A kind that starts jobs with nobody asking, as an automation would.
fn timer() -> Kind {
    let places = FieldDef::new("places", "Places", Holds::Many(Box::new(Holds::Node)));
    Kind {
        records: vec![RecordDef::new("rule", vec![])],
        acts_by: vec!["rule".into()],
        actions: vec![
            ActionDef::new("on", "On").input(vec![places]).stands(),
            ActionDef::new("off", "Off").stands(),
            ActionDef::new("now", "Now"),
        ],
        runners: vec![RunnerDef::new("tick", When::Asked)],
        ..Kind::records("timer", "Timer")
    }
}

/// A kind that starts jobs by itself, as a repository would.
struct Robots;

#[async_trait]
impl Driver for Robots {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        Manifest {
            id: "robots".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                timer(),
                Kind {
                    records: vec![RecordDef::new(
                        "went",
                        vec![
                            text("state"),
                            text("why"),
                            FieldDef::new("code", "code", Holds::Number),
                        ],
                    )],
                    actions: vec![
                        ActionDef::new("go", "Go").input(vec![
                            text("run").required(),
                            FieldDef::new("token", "Token", Holds::Secret),
                            FieldDef::new("fail", "Fail", Holds::Bool),
                        ]),
                        ActionDef::new("look", "Look").needs(Level::Read),
                    ],
                    runners: vec![RunnerDef::new("over", When::Asked)],
                    ..Kind::records("robot", "Robot")
                },
            ],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> nbk_driver::Result<Outcome> {
        match call.action.as_str() {
            "on" => {
                let places = call.input["places"].as_array().into_iter().flatten();
                let places: Vec<String> = places
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                let behind = Stand::Behind {
                    places,
                    changes: vec![],
                    avatar: None,
                };
                return Ok(Outcome::default()
                    .put(Record::new("rule", "it"))
                    .stand(behind));
            }
            "off" => return Ok(Outcome::default().stand(Stand::Down)),
            "now" => return Ok(Outcome::default().wake("tick", cx.now)),
            _ => {}
        }
        let run = call.input.get("run").and_then(Value::as_str).unwrap_or("x");
        let file = cx.put_blob("inputs", b"from the robot".to_vec()).await?;
        let mut job = JobAsk::new(cx.new_id(), "Robot at work")
            .in_image("alpine:3", run)
            .then("over");
        job.files = vec![JobFile {
            to: "in.txt".into(),
            blob: file.id,
        }];
        if let Some(token) = cx.secret("token").await? {
            job.secrets.insert("TOKEN".into(), token);
        }
        let mut went = Record::new("went", &job.id);
        went.fields.insert("state".into(), "asked".into());
        let out = Outcome::default().put(went).reply(json!(job.id)).job(job);
        match call.input.get("fail") {
            // Everything it wanted goes with it.
            Some(Value::Bool(true)) => Err(nbk_driver::Error::bad_input("fail", "as you wish")),
            _ => Ok(out),
        }
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> nbk_driver::Result<Outcome> {
        if runner == "tick" {
            let job = JobAsk::new(cx.new_id(), "By itself").in_image("alpine:3", "tick");
            return Ok(Outcome::default().job(job));
        }
        let Ok(over) = serde_json::from_value::<JobOver>(memo) else {
            return Ok(Outcome::default());
        };
        let mut went = Record::new("went", &over.id);
        went.fields.insert("state".into(), json!(over.state));
        went.fields.insert("why".into(), json!(over.why));
        went.fields.insert("code".into(), json!(over.code));
        Ok(Outcome::default().patch(went))
    }
}
