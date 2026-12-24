//! On the real core: its access rules, its personal records, and what it does
//! when several people send at the same moment.

use nbk_chat::Chat;
use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Level, Limits, Op};
use nbk_driver::{
    CONTRACT, Call, Cx, Driver, Edit, Fields, Kind, Manifest, Outcome, Query, Value, async_trait,
    json,
};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const NOW: i64 = 1_798_128_000_000;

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

/// The chat driver, which holds still the first time somebody sends "Late":
/// after it chose a number, until somebody else's message is saved.
#[derive(Default)]
struct Slow {
    holds: AtomicBool,
}

#[async_trait]
impl Driver for Slow {
    fn manifest(&self) -> Manifest {
        Chat.manifest()
    }
    async fn create(&self, cx: &Cx, input: Fields) -> nbk_driver::Result<Outcome> {
        Chat.create(cx, input).await
    }
    async fn act(&self, cx: &Cx, call: &Call) -> nbk_driver::Result<Outcome> {
        let outcome = Chat.act(cx, call).await;
        if call.input["text"] == "Late" && !self.holds.swap(true, Ordering::SeqCst) {
            while cx.count(&Query::of("message", 0)).await? == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
        outcome
    }
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> nbk_driver::Result<()> {
        Chat.check(cx, edits).await
    }
}

struct Stage {
    tree: Tree,
    /// Runs the organization.
    dana: Caller,
    sam: Caller,
    lee: Caller,
    _folder: tempfile::TempDir,
}

async fn enter(tree: &Tree, code: &str) -> Caller {
    let user = tree.accept(code).await.unwrap();
    let browser = Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await.unwrap();
    tree.enter(&key, None).await.unwrap()
}

async fn run(tree: &Tree, who: &Caller, id: &str, input: Value) -> nbk_core::Result<Value> {
    let answer = tree.run(who, Op::parse(id, input)?.into()).await?;
    Ok(serde_json::to_value(answer).unwrap())
}

impl Stage {
    async fn new() -> Self {
        Self::with(Arc::new(Chat)).await
    }

    async fn with(chat: Arc<dyn Driver>) -> Self {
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
            patience: Duration::from_secs(60),
            trouble: Arc::new(|text| println!("trouble: {text}")),
        });
        let tree = tree.unwrap();
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(&tree, &code).await;
        let mut people = Vec::new();
        for name in ["sam", "lee"] {
            let ok = async |op, input| run(&tree, &dana, op, input).await.unwrap();
            ok("add_user", json!({ "name": name, "handle": name })).await;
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

    async fn run(&self, who: &Caller, op: &str, input: Value) -> nbk_core::Result<Value> {
        run(&self.tree, who, op, input).await
    }

    async fn ok(&self, who: &Caller, op: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, op, input).await;
        answer.unwrap_or_else(|e| panic!("{op} {sent}: {e}"))
    }

    async fn make(&self, who: &Caller, folder: &str, kind: &str, input: Value) -> String {
        let new = json!({ "in": folder, "name": "talk", "kind": kind, "input": input });
        let made = self.ok(who, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    async fn share(&self, who: &Caller, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level });
        self.ok(who, "share", share).await;
    }

    async fn all(&self, who: &Caller, at: &str, kind: &str) -> nbk_core::Result<Vec<Value>> {
        let sort = match kind {
            "message" => json!([{ "field": "n" }]),
            _ => json!([]),
        };
        let query = json!({ "kind": kind, "limit": 1000, "sort": sort });
        let found = self.run(who, "query", json!({ "ref": at, "query": query }));
        Ok(found.await?["items"].as_array().unwrap().clone())
    }

    async fn unread(&self, who: &Caller, at: &str) -> u64 {
        let status = self.ok(who, "get_status", json!({ "ref": at })).await;
        status["stats"][0]["count"].as_u64().unwrap()
    }
}

fn call(at: &str, action: &str, on: Value, input: Value) -> Value {
    json!({ "ref": at, "action": action, "on": on, "input": input })
}

fn send(at: &str, text: &str) -> Value {
    call(at, "send", Value::Null, json!({ "text": text }))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn nobody_is_refused_when_everybody_sends_at_once() {
    let stage = Arc::new(Stage::new().await);
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    stage.share(&stage.dana, &at, "lee", "write").await;
    let mut writers = Vec::new();
    for w in 0..6 {
        let (stage, at) = (stage.clone(), at.clone());
        writers.push(tokio::spawn(async move {
            let who = [&stage.dana, &stage.sam, &stage.lee][w % 3].clone();
            let mut refused = Vec::new();
            for i in 0..20 {
                let sent = stage
                    .run(&who, "call", send(&at, &format!("{w}: {i}")))
                    .await;
                refused.extend(sent.err().map(|e| e.to_string()));
            }
            refused
        }));
    }
    let mut refused = Vec::new();
    for writer in writers {
        refused.extend(writer.await.unwrap());
    }
    assert_eq!(refused, Vec::<String>::new());
    let all = stage.all(&stage.dana, &at, "message").await.unwrap();
    let numbers: Vec<_> = all
        .iter()
        .filter_map(|m| m["fields"]["n"].as_i64())
        .collect();
    assert_eq!(numbers, (1..=120).collect::<Vec<_>>());
    // What each of them wrote stays in the order they wrote it.
    for w in 0..6 {
        let texts = all.iter().filter_map(|m| m["fields"]["text"].as_str());
        let mine: Vec<_> = texts.filter(|t| t.starts_with(&format!("{w}: "))).collect();
        let sent: Vec<_> = (0..20).map(|i| format!("{w}: {i}")).collect();
        assert_eq!(mine, sent);
    }
}

/// Somebody else is faster, after a number was chosen and before it was checked.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_comes_second_gets_the_next_number() {
    let slow = Arc::new(Slow::default());
    let stage = Arc::new(Stage::with(slow.clone()).await);
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    let late = tokio::spawn({
        let (stage, at) = (stage.clone(), at.clone());
        async move { stage.run(&stage.sam, "call", send(&at, "Late")).await }
    });
    while !slow.holds.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    stage.ok(&stage.dana, "call", send(&at, "Early")).await;
    let late = late.await.unwrap().expect("Late was refused");
    assert_eq!(late["reply"]["n"], 2);
    let all = stage.all(&stage.dana, &at, "message").await.unwrap();
    let said: Vec<_> = all.iter().map(|m| m["fields"]["text"].clone()).collect();
    assert_eq!(said, ["Early", "Late"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_message_is_closed_to_whoever_runs_the_organization() {
    let stage = Stage::new().await;
    let people = json!({ "people": ["lee"] });
    let at = stage.make(&stage.sam, "/users/sam", "direct", people).await;
    stage.share(&stage.sam, &at, "lee", "write").await;
    stage
        .ok(&stage.sam, "call", send(&at, "Just between us"))
        .await;
    stage.ok(&stage.lee, "call", send(&at, "Yes")).await;
    assert_eq!(
        stage.all(&stage.lee, &at, "message").await.unwrap().len(),
        2
    );
    let needs = Level::Read;
    let refused = stage.all(&stage.dana, &at, "message").await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    let refused = stage.run(&stage.dana, "call", send(&at, "Hello")).await;
    assert!(refused.is_err(), "{refused:?}");

    // A limited folder would not do: Admins from above still come in.
    let limited = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &limited, "sam", "admin").await;
    let limit = json!({ "ref": limited, "on": true });
    stage.ok(&stage.sam, "limit", limit).await;
    stage
        .ok(&stage.sam, "call", send(&limited, "Not so private"))
        .await;
    assert_eq!(
        stage
            .all(&stage.dana, &limited, "message")
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn marks_and_messages_for_later_are_private() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "sam", "write").await;
    stage.share(&stage.dana, &at, "lee", "read").await;
    for text in ["One", "Two", "Three"] {
        stage.ok(&stage.sam, "call", send(&at, text)).await;
    }
    let read = call(&at, "read", Value::Null, json!({ "to": 2 }));
    stage.ok(&stage.lee, "call", read).await;
    let unread = [
        stage.unread(&stage.sam, &at).await,
        stage.unread(&stage.lee, &at).await,
        stage.unread(&stage.dana, &at).await,
    ];
    assert_eq!(unread, [0, 1, 3]);
    let later = json!({ "text": "A surprise for Lee", "at": NOW + 60_000 });
    let later = call(&at, "later", Value::Null, later);
    stage.ok(&stage.sam, "call", later).await;
    for kind in ["later", "read"] {
        let seen = stage.all(&stage.dana, &at, kind).await.unwrap();
        assert_eq!(seen, Vec::<Value>::new(), "{kind}");
    }
    assert_eq!(stage.all(&stage.sam, &at, "later").await.unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_follower_reacts_and_does_not_write() {
    let stage = Stage::new().await;
    let at = stage.make(&stage.dana, "/", "channel", json!({})).await;
    stage.share(&stage.dana, &at, "lee", "read").await;
    let sent = stage
        .ok(&stage.dana, "call", send(&at, "We are open"))
        .await;
    let id = sent["reply"]["id"].clone();
    let react = call(&at, "react", id.clone(), json!({ "emoji": "🎉" }));
    stage.ok(&stage.lee, "call", react).await;
    let needs = Level::Write;
    let refused = stage.run(&stage.lee, "call", send(&at, "Hi")).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    // Not in somebody else's name either, with the changes of a device.
    stage.share(&stage.dana, &at, "lee", "write").await;
    let forged = json!({ "from": stage.dana.user, "at": NOW, "n": 2, "line": 2, "text": "I quit" });
    let put = json!({ "put": { "kind": "message", "id": "forged00", "fields": forged } });
    let merge = json!({ "ref": at, "base": 0, "changes": [put] });
    let refused = stage.run(&stage.lee, "merge", merge).await.unwrap_err();
    assert!(refused.to_string().contains("must be you"), "{refused}");
}
