//! A small organization on real storage. Dana runs it.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op};
use nbk_driver::*;
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Answer = nbk_core::Result<Value>;

pub struct Stage {
    tree: Tree,
    pub dana: Caller,
    clock: Arc<AtomicI64>,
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

fn open(
    folder: &std::path::Path,
    clock: &Arc<AtomicI64>,
    trouble: &Arc<Mutex<Vec<String>>>,
) -> Tree {
    let (clock, trouble) = (clock.clone(), trouble.clone());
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
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        patience: Duration::from_secs(120),
        trouble: Arc::new(move |text| trouble.lock().unwrap().push(text.into())),
    })
    .unwrap()
}

/// Signs somebody in with the code of their invitation.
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
        // Thursday 24 December 2026, 16:00 in UTC.
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let trouble = Arc::default();
        let tree = open(folder.path(), &clock, &trouble);
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(&tree, &code).await;
        Self {
            tree,
            dana,
            clock,
            trouble,
            folder,
        }
    }

    /// Ends the program and starts it again.
    pub fn again(self) -> Self {
        let Self {
            tree,
            dana,
            clock,
            trouble,
            folder,
        } = self;
        drop(tree);
        Self {
            tree: open(folder.path(), &clock, &trouble),
            dana,
            clock,
            trouble,
            folder,
        }
    }

    pub fn trouble(&self) -> Vec<String> {
        self.trouble.lock().unwrap().clone()
    }

    async fn run(&self, id: &str, input: Value) -> Answer {
        self.run_as(&self.dana, id, input).await
    }

    pub async fn run_as(&self, who: &Caller, id: &str, input: Value) -> Answer {
        let answer = self.tree.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    pub async fn ok_as(&self, who: &Caller, id: &str, input: Value) -> Value {
        let answer = self.run_as(who, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id}: {e} {:?}", self.trouble()))
    }

    /// Adds somebody who is signed in, with a calendar in their own folder.
    pub async fn person(&self, name: &str) -> (Caller, String) {
        let user = name.to_lowercase();
        self.ok("add_avatar", json!({ "name": name })).await;
        let link = self.ok("invite", json!({ "user": user })).await;
        let who = enter(&self.tree, link["code"].as_str().unwrap()).await;
        let new = json!({ "in": format!("/avatars/{user}"), "name": "mine", "kind": "calendar" });
        let made = self.ok_as(&who, "create", new).await;
        (who, made["entry"]["ref"].as_str().unwrap().to_owned())
    }

    /// Sends a file, to use in an action.
    pub async fn upload(&self, who: &Caller, text: &str) -> String {
        let bytes = Box::new(std::io::Cursor::new(text.as_bytes().to_vec()));
        let op = Op::parse("upload", json!({ "label": "calendar" })).unwrap();
        let sent = self.tree.send(who, op.into(), bytes);
        let blob = serde_json::to_value(sent.await.unwrap()).unwrap();
        blob["id"].as_str().unwrap().to_owned()
    }

    /// Has a driver answer in a protocol of its own.
    pub async fn answer(
        &self,
        who: &Caller,
        at: &str,
        ask: Ask,
    ) -> nbk_core::Result<nbk_driver::Answer> {
        self.tree.answer(who, &at.parse()?, ask).await
    }

    /// Lets time pass, and what has to happen by then happen.
    pub async fn later(&self, minutes: i64) {
        self.clock.fetch_add(minutes * 60_000, Ordering::SeqCst);
        self.tree.tend_once().await.unwrap();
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
