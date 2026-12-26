//! An organization on real storage with the real drivers, and imports around it.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Import, ImportState, Limits, Op};
use nbk_core::{Error, Request, Result, op};
use nbk_driver::{Value, json};
use nbk_formats::Apart;
use nbk_import::Importing;
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

/// 1 January 2027, long after everything in the samples.
pub const NOW: i64 = 1_798_761_600_000;

pub struct Stage {
    pub core: Importing,
    tree: Tree,
    /// Admin of everything.
    pub dana: Caller,
    folder: tempfile::TempDir,
}

fn open(folder: &Path) -> (Tree, Importing) {
    let tree = Tree::open(Setup {
        storage: Arc::new(Store::open(&folder.join("store")).unwrap()),
        drivers: vec![
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
            Arc::new(nbk_chat::Chat),
            Arc::new(nbk_table::Tables),
            Arc::new(nbk_notes::Notes),
            Arc::new(nbk_mail::Mail::new(nbk_mail::Reader::Apart(
                Apart::this_program().unwrap(),
            ))),
            Arc::new(nbk_calendar::Calendars::default()),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: Arc::new(|| NOW),
        patience: Duration::from_secs(60),
        trouble: Arc::new(|text| eprintln!("trouble: {text}")),
    })
    .unwrap();
    let formats = Apart::this_program().unwrap();
    let core = Arc::new(tree.clone());
    let imports = folder.join("imports");
    let core = Importing::new(core, &formats, imports, Arc::new(|| NOW)).unwrap();
    (tree, core)
}

/// Waits until nobody has the store open.
async fn closed(folder: &Path) {
    for _ in 0..400 {
        if Store::open(&folder.join("store")).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("somebody still has the store");
}

/// What this program is asked with to be the one that gets killed.
pub const LIFE: &str = "life";

/// The program that gets killed. It says how far it is until then.
pub async fn live(folder: &Path, user: &str, connection: &str, id: &str) {
    let (_tree, core) = open(folder);
    let caller = Caller {
        user: user.parse().unwrap(),
        connection: Some(connection.to_owned()),
        really: None,
        zone: None,
        proved: None,
    };
    let run = op::RunImport {
        id: id.to_owned(),
        to: None,
        name: None,
        without: vec![],
        closed: false,
    };
    let mut import = nbk_core::ask(&core, &caller, run).await.unwrap();
    while import.state == ImportState::Running {
        println!("{}", import.done);
        tokio::time::sleep(Duration::from_millis(1)).await;
        let ask = op::Imports {
            id: Some(id.to_owned()),
        };
        import = nbk_core::ask(&core, &caller, ask).await.unwrap().remove(0);
    }
    println!("{:?} {:?}", import.state, import.why);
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

impl Stage {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (tree, core) = open(folder.path());
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(&tree, &code).await;
        let it = Self {
            core,
            tree,
            dana,
            folder,
        };
        it.make("/", "shared", "folder").await;
        it
    }

    /// Goes on with an import in a program of its own, and kills that once more
    /// than so many steps are done. Nothing gets to say goodbye, as when somebody
    /// pulls the plug. Then it starts again here.
    pub async fn killed(self, id: &str, more_than: u64) -> Self {
        let Self {
            core,
            tree,
            dana,
            folder,
        } = self;
        drop((core, tree));
        closed(folder.path()).await;
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([LIFE.as_ref(), folder.path().as_os_str()])
            .args([dana.user.as_str(), dana.connection.as_deref().unwrap(), id])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let said = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut last = String::new();
        for line in said.map_while(std::result::Result::ok) {
            last = line;
            if last.parse::<u64>().is_ok_and(|done| done > more_than) {
                break;
            }
        }
        assert!(last.parse::<u64>().is_ok(), "it ended by itself: {last}");
        child.kill().unwrap();
        child.wait().unwrap();
        closed(folder.path()).await;
        let (tree, core) = open(folder.path());
        Self {
            core,
            tree,
            dana,
            folder,
        }
    }

    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        let answer = self.core.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    pub async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    pub async fn person(&self, name: &str) -> Caller {
        self.ok(&self.dana, "add_avatar", json!({ "name": name }))
            .await;
        let user = json!({ "user": name.to_lowercase() });
        let code = self.ok(&self.dana, "invite", user).await["code"].clone();
        enter(&self.tree, code.as_str().unwrap()).await
    }

    /// An AI on somebody's account.
    pub async fn ai(&self, who: &Caller) -> Caller {
        let new = json!({ "name": "Claude", "kind": "mcp" });
        let made = self.ok(who, "connect", new).await;
        let key = made["key"].as_str().unwrap();
        self.tree.enter(key, None).await.unwrap()
    }

    /// A key that has less than whoever made it.
    pub async fn key(&self, who: &Caller, level: &str) -> Caller {
        let new = json!({ "name": "A script", "kind": "key", "level": level });
        let made = self.ok(who, "connect", new).await;
        let key = made["key"].as_str().unwrap();
        self.tree.enter(key, None).await.unwrap()
    }

    pub async fn make(&self, folder: &str, name: &str, kind: &str) -> String {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = self.ok(&self.dana, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    pub async fn share(&self, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level });
        self.ok(&self.dana, "share", share).await;
    }

    /// Puts a file somewhere. Returns its ref.
    pub async fn put(&self, who: &Caller, folder: &str, name: &str, bytes: Vec<u8>) -> String {
        let new = json!({ "in": folder, "name": name });
        let request = Request::from(Op::parse("create", new).unwrap());
        let bytes = Box::new(std::io::Cursor::new(bytes));
        let made = self.core.send(who, request, bytes).await.unwrap();
        let made = serde_json::to_value(made).unwrap();
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    pub async fn import(&self, who: &Caller, id: &str) -> Import {
        let all = self.ok(who, "imports", json!({ "id": id })).await;
        serde_json::from_value(all[0].clone()).unwrap()
    }

    /// Waits until an import does nothing any more.
    pub async fn wait(&self, who: &Caller, id: &str) -> Import {
        for _ in 0..12_000 {
            let import = self.import(who, id).await;
            if !matches!(import.state, ImportState::Reading | ImportState::Running) {
                return import;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the import never ends: {:?}", self.import(who, id).await);
    }

    /// The same for one that may take an hour, and says how far it is.
    pub async fn wait_long(&self, who: &Caller, id: &str) -> Import {
        let start = std::time::Instant::now();
        let mut told = 0;
        while start.elapsed().as_secs() < 3600 {
            let import = self.import(who, id).await;
            if !matches!(import.state, ImportState::Reading | ImportState::Running) {
                return import;
            }
            let now = start.elapsed().as_secs() / 20;
            if now > told {
                told = now;
                println!("{} of {} after {} s", import.done, import.total, now * 20);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        panic!("the import never ends: {:?}", self.import(who, id).await);
    }

    /// Looks into a file, and waits for the answer.
    pub async fn look(&self, who: &Caller, file: &str) -> Import {
        let import = self.ok(who, "read_export", json!({ "ref": file })).await;
        self.wait(who, import["id"].as_str().unwrap()).await
    }

    /// Brings it in, and waits for the end.
    pub async fn bring(&self, who: &Caller, id: &str, to: &str, more: Value) -> Import {
        let mut ask = json!({ "id": id, "to": to });
        if let (Some(ask), Value::Object(more)) = (ask.as_object_mut(), more) {
            ask.extend(more);
        }
        self.ok(who, "run_import", ask).await;
        self.wait(who, id).await
    }

    /// The names in a folder.
    pub async fn names(&self, who: &Caller, at: &str) -> Vec<String> {
        let page = self.ok(who, "list", json!({ "ref": at })).await;
        let all = page["items"].as_array().unwrap().iter();
        all.map(|it| it["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Every record of a type, in the order of a field.
    pub async fn records(&self, who: &Caller, at: &str, kind: &str, by: &str) -> Vec<Value> {
        let mut out: Vec<Value> = Vec::new();
        let mut query = nbk_driver::Query::of(kind, 500).up(by);
        loop {
            let ask = json!({ "ref": at, "query": query });
            let page = self.ok(who, "query", ask).await;
            let page: Vec<nbk_driver::Record> =
                serde_json::from_value(page["items"].clone()).unwrap();
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == query.limit;
            out.extend(page.into_iter().map(|record| {
                let mut fields = record.fields;
                fields.insert("id".into(), record.id.into());
                Value::from(fields)
            }));
            if !full {
                return out;
            }
        }
    }

    /// The messages in a channel as `name: text`.
    pub async fn talk(&self, who: &Caller, at: &str) -> Vec<String> {
        let all = self.records(who, at, "message", "n").await;
        all.iter()
            .map(|m| {
                let name = m["brought"]["name"].as_str().unwrap_or("(here)");
                format!("{name}: {}", m["text"].as_str().unwrap())
            })
            .collect()
    }

    pub async fn refused(&self, who: &Caller, id: &str, input: Value) -> Error {
        match self.run(who, id, input.clone()).await {
            Err(e) => e,
            Ok(answer) => panic!("{id} {input} was not refused: {answer}"),
        }
    }
}
