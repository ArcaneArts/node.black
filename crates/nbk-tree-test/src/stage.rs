//! An organization with four people, to try a node on.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op, Request, Result};
use nbk_driver::{CONTRACT, Driver, Kind, Level, Manifest, Value, json};
use nbk_search::Index;
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The same moment as in the other half of the test, because samples have times
/// in them.
const START: i64 = 1_798_128_000_000;
/// What samples link to. They cannot know the ID of anything.
const LINKED: &str = "node:k29x";

pub struct Stage {
    pub tree: Tree,
    /// Admin of everything.
    pub dana: Caller,
    /// Write.
    pub sam: Caller,
    /// Read.
    pub lee: Caller,
    /// Nothing.
    pub nora: Caller,
    /// A file that links can point at, by its ref.
    other: String,
    driver: Arc<dyn Driver>,
    clock: Arc<AtomicI64>,
    trouble: Arc<Mutex<Vec<String>>>,
    folder: tempfile::TempDir,
}

/// Folders and people, with names that no driver has.
struct Basics;

impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        let holds = |id: &str| Kind {
            holds_nodes: true,
            ..Kind::file(id, id)
        };
        Manifest {
            id: "kit".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                holds("kit_folder"),
                holds("kit_person"),
                Kind::file("kit_file", "File"),
            ],
        }
    }
}

fn open(
    folder: &Path,
    driver: &Arc<dyn Driver>,
    clock: &Arc<AtomicI64>,
    trouble: &Arc<Mutex<Vec<String>>>,
) -> Result<Tree> {
    let (clock, trouble) = (clock.clone(), trouble.clone());
    let broken = |e: String| Error::broken(e);
    let store = Store::open(&folder.join("store")).map_err(|e| broken(e.to_string()))?;
    let tree = Tree::open(Setup {
        storage: Arc::new(store),
        drivers: vec![Arc::new(Basics), driver.clone()],
        kinds: Kinds {
            top: "kit_folder".into(),
            users: "kit_folder".into(),
            user: "kit_person".into(),
            file: "kit_file".into(),
        },
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        patience: Duration::from_secs(60),
        trouble: Arc::new(move |text| {
            let mut all = trouble.lock().unwrap_or_else(|e| e.into_inner());
            all.push(text.to_owned());
        }),
    })?;
    tree.search_with(Index::open(&folder.join("search.db"))?)?;
    Ok(tree)
}

async fn come_in(tree: &Tree, code: &str) -> Result<Caller> {
    let way = nbk_core::WayIn::with_codes(vec!["kept".into()]);
    let user = tree.accept(code, way).await?;
    let browser = Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await?;
    Ok(Caller {
        // They did that a moment ago.
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await?
    })
}

impl Stage {
    pub async fn new(driver: Arc<dyn Driver>) -> Result<Self> {
        let folder = tempfile::tempdir().map_err(|e| Error::broken(e.to_string()))?;
        let clock = Arc::new(AtomicI64::new(START));
        let trouble = Arc::default();
        let tree = open(folder.path(), &driver, &clock, &trouble)?;
        let code = tree.found("Tidewater", "Dana").await?.code;
        let dana = come_in(&tree, &code).await?;
        let mut others = Vec::new();
        for (name, level) in [
            ("sam", Some(Level::Write)),
            ("lee", Some(Level::Read)),
            ("nora", None),
        ] {
            run(&tree, &dana, "add_avatar", json!({ "name": name })).await?;
            let made = run(&tree, &dana, "invite", json!({ "user": name })).await?;
            others.push(come_in(&tree, made["code"].as_str().unwrap_or_default()).await?);
            if let Some(level) = level {
                let share = json!({ "ref": "/", "user": name, "level": level });
                run(&tree, &dana, "share", share).await?;
            }
        }
        // Drivers may connect to servers that a test starts.
        let set = json!({ "servers": ["127.0.0.1"] });
        run(&tree, &dana, "allow_servers", set).await?;
        let new = json!({ "in": "/", "name": "Notes.txt", "kind": "kit_file" });
        let other = run(&tree, &dana, "create", new).await?;
        let other = other["entry"]["ref"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let mut others = others.into_iter();
        let mut next = || others.next().ok_or_else(|| Error::broken("nobody came"));
        Ok(Self {
            sam: next()?,
            lee: next()?,
            nora: next()?,
            tree,
            dana,
            other,
            driver,
            clock,
            trouble,
            folder,
        })
    }

    /// Ends the program and starts it again.
    pub fn again(self) -> Result<Self> {
        let Self {
            tree,
            driver,
            clock,
            trouble,
            folder,
            ..
        } = self;
        drop(tree);
        Ok(Self {
            tree: open(folder.path(), &driver, &clock, &trouble)?,
            driver,
            clock,
            trouble,
            folder,
            ..self
        })
    }

    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        run(&self.tree, who, id, input).await
    }

    /// Whoever has a level, and somebody who does not.
    pub fn people(&self, level: Level) -> (&Caller, &Caller) {
        match level {
            Level::Read => (&self.lee, &self.nora),
            Level::Write => (&self.sam, &self.lee),
            Level::Admin => (&self.dana, &self.sam),
        }
    }

    /// Somebody else who can open the node.
    pub fn another(&self, who: &Caller) -> &Caller {
        match who.user == self.dana.user {
            true => &self.lee,
            false => &self.dana,
        }
    }

    /// What a sample says, with links that lead somewhere.
    pub fn linked(&self, input: &Value) -> Value {
        let text = input.to_string().replace(LINKED, &self.other);
        text.parse().unwrap_or_default()
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    /// What whoever runs the server was told since the last time.
    pub fn trouble(&self) -> Vec<String> {
        let mut all = self.trouble.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *all)
    }
}

/// Does an operation the way a door does, from JSON to JSON.
async fn run(tree: &Tree, who: &Caller, id: &str, input: Value) -> Result<Value> {
    let request = Request {
        op: Op::parse(id, input)?,
        id: None,
    };
    let answer = tree.run(who, request).await?;
    let wrong = |e| Error::broken(format!("an answer cannot be written: {e}"));
    serde_json::to_value(answer).map_err(wrong)
}
