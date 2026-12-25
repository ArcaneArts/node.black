//! Real devices on the real tree: what they keep, and what they do by themselves
//! when two people did something different.

use crate::ground::*;
use nbk_core::op::{Answer, Read as ReadOp, Watch};
use nbk_core::{
    Accounts, Admit, Bytes, Contents, Core, Error, Event, Limits, Op, Request, Time, UserId,
};
use nbk_driver::{Value, json};
use nbk_sync::{Clock, Device, Ran, Server, Settings, Step};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::block_in_place;

/// The way from a device to the tree. Like the real door, it looks at the key
/// each time.
struct Wire {
    tree: nbk_tree::Tree,
    key: String,
    on: AtomicBool,
    rt: Handle,
}

impl Wire {
    fn enter(&self) -> Result<nbk_core::Caller> {
        if !self.on.load(SeqCst) {
            let what = "the server".into();
            return Err(Error::Unavailable { what });
        }
        self.rt.block_on(self.tree.enter(&self.key, None))
    }
}

impl Server for Wire {
    fn run(&self, request: Request) -> Result<Answer> {
        let me = self.enter()?;
        self.rt.block_on(self.tree.run(&me, request))
    }
    fn send(&self, request: Request, bytes: Bytes) -> Result<Answer> {
        let me = self.enter()?;
        self.rt.block_on(self.tree.send(&me, request, bytes))
    }
    fn open(&self, read: ReadOp) -> Result<(Contents, Bytes)> {
        let me = self.enter()?;
        self.rt.block_on(self.tree.open(&me, read))
    }
    fn watch(&self, _: Watch) -> Result<Box<dyn Iterator<Item = Event> + Send>> {
        Ok(Box::new(std::iter::empty()))
    }
}

struct Clocks(Arc<AtomicI64>, AtomicU64);

impl Clock for Clocks {
    fn now(&self) -> Time {
        self.0.load(SeqCst)
    }
    fn running(&self) -> Duration {
        Duration::from_millis(self.1.load(SeqCst))
    }
}

/// Somebody's laptop.
struct Laptop {
    device: Device,
    wire: Arc<Wire>,
    clocks: Arc<Clocks>,
    folder: tempfile::TempDir,
    connection: String,
}

impl Laptop {
    async fn new(ground: &Ground, of: &UserId) -> Self {
        let admit = Admit {
            name: "A laptop".into(),
            kind: nbk_core::ConnectionKind::Device,
            limits: Limits::NONE,
            until: None,
        };
        let (connection, key) = ground.tree.admit(of, admit).await.unwrap();
        let wire = Arc::new(Wire {
            tree: ground.tree.clone(),
            key,
            on: AtomicBool::new(true),
            rt: Handle::current(),
        });
        let clocks = Arc::new(Clocks(ground.clock.clone(), AtomicU64::new(1)));
        let folder = tempfile::tempdir().unwrap();
        let settings = Settings {
            name: "a laptop".into(),
            ..Settings::default()
        };
        let device =
            Device::open_with(folder.path(), wire.clone(), settings, clocks.clone()).unwrap();
        let connection = connection.id.to_string();
        let laptop = Self {
            device,
            wire,
            clocks,
            folder,
            connection,
        };
        laptop.catch_up();
        laptop
    }

    /// Lets it do everything there is to do, however long it waits in between.
    fn catch_up(&self) {
        self.device.nudge();
        for _ in 0..20_000 {
            match block_in_place(|| self.device.step()).unwrap() {
                Step::Did => {}
                Step::Idle(None) => return,
                Step::Idle(Some(wait)) => {
                    if wait > Duration::from_secs(120) {
                        return;
                    }
                    let wait = wait.as_millis() as u64 + 1;
                    self.clocks.1.fetch_add(wait, SeqCst);
                }
            }
        }
        panic!("it never gets done: {:?}", self.device.status());
    }

    fn go_away(&self) {
        self.wire.on.store(false, SeqCst);
    }

    fn come_back(&self) {
        self.wire.on.store(true, SeqCst);
        self.catch_up();
    }

    fn run(&self, op: &str, input: Value) -> Result<Value> {
        let request = Request::from(Op::parse(op, input)?);
        match block_in_place(|| self.device.run(request))? {
            Ran::Done(answer) => Ok(serde_json::to_value(answer).unwrap()),
            Ran::Waits(id) => Ok(json!({ "waits": id })),
        }
    }

    #[track_caller]
    fn ok(&self, op: &str, input: Value) -> Value {
        let sent = input.to_string();
        let done = self.run(op, input);
        done.unwrap_or_else(|e| panic!("{op} {sent}: {e}"))
    }

    fn always(&self, at: &str) {
        let at = serde_json::from_value(json!(at)).unwrap();
        block_in_place(|| self.device.always(&at, true)).unwrap();
        self.catch_up();
    }
}

/// The files in a folder that have a word in them.
fn with_word(folder: &Path, word: &str) -> Vec<String> {
    let mut out = Vec::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            out.extend(with_word(&path, word));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            if bytes.windows(word.len()).any(|at| at == word.as_bytes()) {
                out.push(path.display().to_string());
            }
        }
    }
    out
}

/// Everything somebody can read below a folder, as one text.
async fn all_text(ground: &Ground, who: &nbk_core::Caller, folder: &str) -> String {
    let mut out = String::new();
    let mut left = vec![folder.to_owned()];
    while let Some(at) = left.pop() {
        let list = ground.ok(who, "list", json!({ "ref": at })).await;
        for entry in list["items"].as_array().unwrap() {
            if entry["level"].is_null() {
                continue;
            }
            let (at, name) = (entry["ref"].as_str().unwrap(), &entry["name"]);
            if entry["holds_nodes"] == true {
                out += &format!("{name}/ ");
                left.push(at.to_owned());
            } else if !entry["hash"].is_null() {
                let read = ground.ok(who, "read", json!({ "ref": at })).await;
                out += &format!("{name}: {} ", read["text"]);
            }
        }
    }
    out
}

/// Sam and Kim work in `/team`. In it is something that is closed to everybody
/// but Sam.
async fn team(closed: &str, kind: &str) -> (Ground, nbk_core::Caller, nbk_core::Caller) {
    let ground = Ground::new().await;
    let (sam, kim) = (ground.person("Sam").await, ground.person("Kim").await);
    ground.make("/", "team", "folder").await;
    ground.share("/team", "sam", "write").await;
    ground.share("/team", "kim", "write").await;
    if kind == "file" {
        ground.text("/team", closed, "the first words").await;
    } else {
        ground.make("/team", closed, kind).await;
    }
    let at = format!("/team/{closed}");
    let limit = json!({ "ref": at, "on": true });
    ground.ok(&ground.dana, "limit", limit).await;
    ground.share(&at, "sam", "write").await;
    assert_eq!(ground.level(&kim, &at).await, None);
    (ground, sam, kim)
}

/// Sam's laptop was offline, and Sam and Dana both changed a file that is closed
/// to Kim. "Both stay." Kim must not get to read either.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_version_of_something_closed_is_closed_too() {
    let (ground, sam, kim) = team("plan.txt", "file").await;
    let laptop = Laptop::new(&ground, &sam.user).await;
    laptop.always("/team");
    laptop.go_away();
    let write = json!({ "ref": "/team/plan.txt", "text": "a zebra, says Sam" });
    laptop.ok("write", write);
    let write = json!({ "ref": "/team/plan.txt", "text": "a lion, says Dana" });
    ground.ok(&ground.dana, "write", write).await;
    laptop.come_back();
    let kept = all_text(&ground, &sam, "/team").await;
    let closed = kept.contains("zebra") && kept.contains("lion");
    assert!(closed || laptop.device.status().unwrap().notes.len() == 1, "{kept}");
    let told = all_text(&ground, &kim, "/team").await;
    assert!(!told.contains("zebra"), "Kim reads: {told}");
}

/// The same with a folder that Dana threw away while Sam changed something in it.
/// "It comes back in a folder with the old name."
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_comes_back_is_as_closed_as_before() {
    let (ground, sam, kim) = team("closed", "folder").await;
    ground.text("/team/closed", "plan.txt", "the first").await;
    let laptop = Laptop::new(&ground, &sam.user).await;
    laptop.always("/team");
    laptop.go_away();
    let write = json!({ "ref": "/team/closed/plan.txt", "text": "a zebra, says Sam" });
    laptop.ok("write", write);
    let new = json!({ "in": "/team/closed", "name": "new.txt", "text": "a new zebra" });
    laptop.ok("create", new);
    let trash = json!({ "ref": "/team/closed" });
    ground.ok(&ground.dana, "trash", trash).await;
    laptop.come_back();
    let told = all_text(&ground, &kim, "/team").await;
    assert!(!told.contains("zebra"), "Kim reads: {told}");
}

/// Sam has Write in the folder, and only Read on one closed file in it. What Sam
/// does to it anyway "stays on this device until we may write there".
#[tokio::test(flavor = "multi_thread")]
async fn a_change_to_what_one_may_only_read_shows_it_to_nobody() {
    let (ground, sam, kim) = team("plan.txt", "file").await;
    ground.share("/team/plan.txt", "sam", "read").await;
    let laptop = Laptop::new(&ground, &sam.user).await;
    laptop.always("/team");
    let write = json!({ "ref": "/team/plan.txt", "text": "the first words, and a zebra" });
    let _ = laptop.run("write", write);
    laptop.catch_up();
    let told = all_text(&ground, &kim, "/team").await;
    assert!(!told.contains("zebra"), "Kim reads: {told}");
}

/// "Took our access away: the device lets go of everything." In every way there
/// is to take it, while the device was away.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_lets_go_of_what_was_taken() {
    let mut wrong = Vec::new();
    for how in [
        "unshare",
        "time",
        "limited",
        "moved",
        "trashed",
        "deleted",
        "turned off",
        "cut off",
    ] {
        let ground = Ground::new().await;
        let sam = ground.person("Sam").await;
        ground.make("/", "work", "folder").await;
        ground.make("/", "closed", "folder").await;
        ground.make("/work", "deep", "folder").await;
        let board = ground.make("/work/deep", "board", "board").await;
        ground.text("/work/deep", "plan.txt", "a zebra").await;
        let add = json!({ "ref": board, "action": "add", "input": { "title": "an okapi" } });
        ground.ok(&ground.dana, "call", add).await;
        let end = (how == "time").then(|| ground.now() + 100_000);
        let share = json!({ "ref": "/work", "user": "sam", "level": "read", "until": end });
        ground.ok(&ground.dana, "share", share).await;
        let laptop = Laptop::new(&ground, &sam.user).await;
        laptop.always("/work");
        let query = json!({ "ref": board, "query": { "kind": "note" } });
        laptop.run("query", query.clone()).unwrap();
        laptop.catch_up();
        let has = |word: &str| with_word(laptop.folder.path(), word);
        assert!(!has("zebra").is_empty() && !has("okapi").is_empty());

        laptop.go_away();
        let dana = &ground.dana;
        match how {
            "unshare" => ground.unshare("/work", "sam").await,
            "limited" => {
                let limit = json!({ "ref": "/work/deep", "on": true });
                ground.ok(dana, "limit", limit).await;
            }
            "moved" => {
                let away = json!({ "ref": "/work/deep", "to": "/closed" });
                ground.ok(dana, "move", away).await;
            }
            "trashed" => {
                ground.ok(dana, "trash", json!({ "ref": "/work" })).await;
            }
            "deleted" => {
                let work = ground.ok(dana, "get", json!({ "ref": "/work" })).await;
                let work = json!({ "ref": work["ref"] });
                ground.ok(dana, "trash", work.clone()).await;
                ground.ok(dana, "delete", work).await;
            }
            "turned off" => {
                let off = json!({ "user": "sam", "on": false });
                ground.ok(dana, "turn_user", off).await;
            }
            "cut off" => {
                let off = json!({ "id": laptop.connection, "on": false });
                ground.ok(&sam, "set_connection", off).await;
            }
            _ => ground.wait(100_000),
        }
        laptop.come_back();
        // It asks again now and then.
        laptop.catch_up();
        if laptop.run("get", json!({ "ref": board })).is_ok() {
            wrong.push(format!("{how}: the board still opens"));
        }
        if let Ok(read) = laptop.run("read", json!({ "ref": "/work/deep/plan.txt" })) {
            wrong.push(format!("{how}: the file still opens: {}", read["text"]));
        }
        if let Ok(found) = laptop.run("query", query) {
            wrong.push(format!("{how}: the records are still there: {found}"));
        }
        for word in ["zebra", "okapi"] {
            for file in with_word(laptop.folder.path(), word) {
                wrong.push(format!("{how}: {word} is still in {file}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
