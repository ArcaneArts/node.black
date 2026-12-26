//! A small organization on the real core, with real storage.

#![allow(dead_code, reason = "each test uses some of it")]

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op};
use nbk_driver::{CONTRACT, Driver, Kind, Manifest, Value, json};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::Arc;
use std::time::Duration;

pub const NOW: i64 = 1_798_128_000_000;

/// Folders and people.
struct Basics;

impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        let folder = |id: &str| Kind {
            holds_nodes: true,
            ..Kind::file(id, id)
        };
        Manifest {
            id: "basics".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                folder("folder"),
                folder("person"),
                Kind::file("file", "File"),
            ],
        }
    }
}

pub struct Stage {
    pub tree: Tree,
    /// Runs the organization.
    pub dana: Caller,
    pub sam: Caller,
    pub lee: Caller,
    _folder: tempfile::TempDir,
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

async fn run(tree: &Tree, who: &Caller, id: &str, input: Value) -> nbk_core::Result<Value> {
    let answer = tree.run(who, Op::parse(id, input)?.into()).await?;
    Ok(serde_json::to_value(answer).unwrap())
}

impl Stage {
    pub async fn new() -> Self {
        Self::with(Arc::new(nbk_chat::Chat)).await
    }

    pub async fn with(chat: Arc<dyn Driver>) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let tree = Tree::open(Setup {
            storage: Arc::new(Store::open(folder.path()).unwrap()),
            drivers: vec![Arc::new(Basics), chat],
            kinds: Kinds {
                top: "folder".into(),
                users: "folder".into(),
                user: "person".into(),
                file: "file".into(),
            },
            clock: Arc::new(|| NOW),
            // The computer that runs this may be busy.
            patience: Duration::from_secs(300),
            trouble: Arc::new(|text| println!("trouble: {text}")),
        });
        let tree = tree.unwrap();
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(&tree, &code).await;
        let mut people = Vec::new();
        for name in ["sam", "lee"] {
            let ok = async |op, input| run(&tree, &dana, op, input).await.unwrap();
            ok("add_avatar", json!({ "name": name, "handle": name })).await;
            let code = ok("invite", json!({ "user": name })).await["code"].clone();
            people.push(enter(&tree, code.as_str().unwrap()).await);
        }
        let lee = people.pop().unwrap();
        let sam = people.pop().unwrap();
        Self {
            tree,
            dana,
            sam,
            lee,
            _folder: folder,
        }
    }

    pub async fn run(&self, who: &Caller, op: &str, input: Value) -> nbk_core::Result<Value> {
        run(&self.tree, who, op, input).await
    }

    pub async fn ok(&self, who: &Caller, op: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, op, input).await;
        answer.unwrap_or_else(|e| panic!("{op} {sent}: {e}"))
    }

    pub async fn make(&self, who: &Caller, folder: &str, kind: &str, input: Value) -> String {
        let new = json!({ "in": folder, "name": "talk", "kind": kind, "input": input });
        let made = self.ok(who, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    /// Somebody new signs in to an avatar that nobody does.
    pub async fn comes_to(&self, user: &str) -> Caller {
        let code = self.ok(&self.dana, "invite", json!({ "user": user })).await["code"].clone();
        enter(&self.tree, code.as_str().unwrap()).await
    }

    pub async fn share(&self, who: &Caller, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level });
        self.ok(who, "share", share).await;
    }

    pub async fn all(&self, who: &Caller, at: &str, kind: &str) -> nbk_core::Result<Vec<Value>> {
        let sort = match kind {
            "message" => json!([{ "field": "n" }]),
            _ => json!([]),
        };
        let query = json!({ "kind": kind, "limit": 1000, "sort": sort });
        let found = self.run(who, "query", json!({ "ref": at, "query": query }));
        Ok(found.await?["items"].as_array().unwrap().clone())
    }

    /// Does what happens with nobody asking.
    pub async fn tend(&self) {
        self.tree.tend_once().await.unwrap();
    }

    pub async fn unread(&self, who: &Caller, at: &str) -> u64 {
        let status = self.ok(who, "get_status", json!({ "ref": at })).await;
        status["stats"][0]["count"].as_u64().unwrap()
    }
}

pub fn call(at: &str, action: &str, on: Value, input: Value) -> Value {
    json!({ "ref": at, "action": action, "on": on, "input": input })
}

pub fn send(at: &str, text: &str) -> Value {
    call(at, "send", Value::Null, json!({ "text": text }))
}
