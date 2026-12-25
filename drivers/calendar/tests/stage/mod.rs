//! A small organization on real storage, with one person in it.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op};
use nbk_driver::*;
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Answer = nbk_core::Result<Value>;

pub struct Stage {
    tree: Tree,
    dana: Caller,
    trouble: Arc<Mutex<Vec<String>>>,
    folder: tempfile::TempDir,
}

/// Folders and people.
struct Basics;

impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        let holds = |id: &str| Kind {
            holds_nodes: true,
            ..Kind::records(id, id)
        };
        let kinds = vec![holds("folder"), holds("person"), Kind::file("file", "File")];
        Manifest {
            id: "basics".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds,
        }
    }
}

fn open(folder: &std::path::Path, trouble: &Arc<Mutex<Vec<String>>>) -> Tree {
    let trouble = trouble.clone();
    let named = |s: &str| s.to_owned();
    Tree::open(Setup {
        storage: Arc::new(Store::open(folder).unwrap()),
        drivers: vec![
            Arc::new(Basics),
            Arc::new(nbk_calendar::Calendars::default()),
        ],
        kinds: Kinds {
            top: named("folder"),
            users: named("folder"),
            user: named("person"),
            file: named("file"),
        },
        clock: Arc::new(|| 1_798_128_000_000),
        patience: Duration::from_secs(120),
        trouble: Arc::new(move |text| trouble.lock().unwrap().push(text.into())),
    })
    .unwrap()
}

impl Stage {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let trouble = Arc::default();
        let tree = open(folder.path(), &trouble);
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let user = tree.accept(&code).await.unwrap();
        let browser = Admit {
            name: "A browser".into(),
            kind: ConnectionKind::Browser,
            limits: Limits::NONE,
            until: None,
        };
        let (_, key) = tree.admit(&user.id, browser).await.unwrap();
        let dana = tree.enter(&key, None).await.unwrap();
        Self {
            tree,
            dana,
            trouble,
            folder,
        }
    }

    /// Ends the program and starts it again.
    pub fn again(self) -> Self {
        let Self {
            tree,
            dana,
            trouble,
            folder,
        } = self;
        drop(tree);
        Self {
            tree: open(folder.path(), &trouble),
            dana,
            trouble,
            folder,
        }
    }

    pub fn trouble(&self) -> Vec<String> {
        self.trouble.lock().unwrap().clone()
    }

    async fn run(&self, id: &str, input: Value) -> Answer {
        let answer = self
            .tree
            .run(&self.dana, Op::parse(id, input)?.into())
            .await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    pub async fn ok(&self, id: &str, input: Value) -> Value {
        self.run(id, input)
            .await
            .unwrap_or_else(|e| panic!("{id}: {e} {:?}", self.trouble()))
    }

    pub async fn calendar(&self, name: &str) -> String {
        let made = self
            .ok(
                "create",
                json!({ "in": "/", "name": name, "kind": "calendar" }),
            )
            .await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    /// Takes in a calendar file that is somewhere in the tree.
    pub async fn take_in(&self, at: &str, text: &str) -> Value {
        let new = json!({ "in": "/", "name": "from elsewhere", "kind": "file", "text": text });
        let made = self.ok("create", new).await;
        let file = json!({ "file": made["entry"]["ref"] });
        self.act(at, "receive", None, file).await
    }

    pub async fn try_act(&self, at: &str, action: &str, on: Option<&str>, input: Value) -> Answer {
        let mut call = json!({ "ref": at, "action": action, "input": input });
        if let Some(on) = on {
            call["on"] = on.into();
        }
        Ok(self.run("call", call).await?["reply"].clone())
    }

    pub async fn act(&self, at: &str, action: &str, on: Option<&str>, input: Value) -> Value {
        let done = self.try_act(at, action, on, input).await;
        done.unwrap_or_else(|e| panic!("{action}: {e} {:?}", self.trouble()))
    }

    pub async fn seen(&self, at: &str, from: &str, to: &str) -> Vec<String> {
        let found = self
            .act(
                at,
                "look",
                None,
                json!({ "from": from, "to": to, "zone": "Europe/Amsterdam" }),
            )
            .await;
        let show = |e: &Value| {
            format!(
                "{} {}",
                &e["from"].as_str().unwrap()[..16],
                e["title"].as_str().unwrap()
            )
        };
        found["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(show)
            .collect()
    }
}
