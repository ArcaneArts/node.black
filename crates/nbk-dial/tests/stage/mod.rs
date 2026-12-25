//! A small organization on real storage, with a door for programs.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op, Result, WayIn};
use nbk_dial::{Dials, Setup};
use nbk_driver::{Value, json};
use nbk_store::Store;
use nbk_tree::{Kinds, Tree};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

pub struct Stage {
    pub dials: Dials,
    /// Admin of everything.
    pub dana: Caller,
    clock: Arc<AtomicI64>,
    folder: tempfile::TempDir,
}

fn open(folder: &Path, clock: &Arc<AtomicI64>) -> Dials {
    let clock = clock.clone();
    let clock: Arc<dyn Fn() -> i64 + Send + Sync> = Arc::new(move || clock.load(Ordering::SeqCst));
    let trouble = Arc::new(|text: &str| panic!("trouble: {text}"));
    let tree = Tree::open(nbk_tree::Setup {
        storage: Arc::new(Store::open(folder).unwrap()),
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
        clock: clock.clone(),
        patience: Duration::from_secs(5),
        trouble: trouble.clone(),
    });
    let tree = tree.unwrap();
    let setup = Setup {
        core: Arc::new(tree.clone()),
        tree,
        clock,
        trouble,
    };
    Dials::open(setup, &folder.join("programs.db")).unwrap()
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
    // The door says that they showed who they are just now.
    Caller {
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}

impl Stage {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let dials = open(folder.path(), &clock);
        let code = dials.tree().found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(dials.tree(), &code).await;
        let stage = Self {
            dials,
            dana,
            clock,
            folder,
        };
        stage.make("/", "work", "folder").await;
        stage
    }

    /// Ends the server and starts it again.
    pub async fn again(self) -> Self {
        let Self {
            dials,
            dana,
            clock,
            folder,
        } = self;
        drop(dials);
        // Whatever still ran has let go of the files by then.
        tokio::time::sleep(Duration::from_millis(200)).await;
        Self {
            dials: open(folder.path(), &clock),
            dana,
            clock,
            folder,
        }
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        let answer = self.dials.run(who, Op::parse(id, input)?.into()).await?;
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
        enter(self.dials.tree(), code.as_str().unwrap()).await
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

    pub async fn unshare(&self, at: &str, user: &str) {
        self.ok(&self.dana, "unshare", json!({ "ref": at, "user": user }))
            .await;
    }
}
