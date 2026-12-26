//! Mail in the demo, over the real mail server of the demo and the real driver:
//! what is in the inboxes, and that a letter arrives.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op};
use nbk_demo::{Clock, Demo, Size};
use nbk_driver::{Value, json};
use nbk_mail::{Mail, Reader};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::Arc;
use std::time::Duration;

fn open(demo: &Demo) -> Tree {
    let store = Store::open(demo.folder()).unwrap();
    grow(Arc::new(store), demo.clock()).unwrap()
}

fn grow(storage: Arc<Store>, clock: &Clock) -> nbk_core::Result<Tree> {
    Tree::open(Setup {
        storage,
        drivers: vec![
            Arc::new(nbk_automation::Automations),
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
            Arc::new(nbk_domain::Domains::default()),
            Arc::new(Mail::new(Reader::Here)),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: clock.tells(),
        // The computer that runs this may be busy.
        patience: Duration::from_secs(300),
        trouble: Arc::new(|text| println!("trouble: {text}")),
    })
}

/// Fills it, unless that was done before, and opens it.
async fn start(demo: &mut Demo) -> Tree {
    let clock = demo.clock().clone();
    let filled = demo.fill(|store| grow(store, &clock), str::to_owned).await;
    filled.unwrap();
    open(demo)
}

async fn enter(tree: &Tree, who: &str) -> Caller {
    let user = tree.account(who).await.unwrap();
    let browser = Admit {
        name: "A test".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await.unwrap();
    tree.enter(&key, None).await.unwrap()
}

async fn ok(tree: &Tree, who: &Caller, op: &str, input: Value) -> Value {
    let sent = input.to_string();
    let answer = tree.run(who, Op::parse(op, input).unwrap().into()).await;
    let answer = answer.unwrap_or_else(|e| panic!("{op} {sent}: {e}"));
    serde_json::to_value(answer).unwrap()
}

async fn records(tree: &Tree, who: &Caller, at: &str, kind: &str) -> Vec<Value> {
    let query = json!({ "ref": at, "query": { "kind": kind, "limit": 100 } });
    let found = ok(tree, who, "query", query).await["items"].clone();
    let found = found.as_array().unwrap().iter();
    found.map(|record| record["fields"].clone()).collect()
}

/// Waits until an inbox has a conversation with this subject.
async fn arrives(tree: &Tree, who: &Caller, at: &str, subject: &str) {
    for _ in 0..600 {
        let all = records(tree, who, at, "thread").await;
        if all.iter().any(|thread| thread["subject"] == subject) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("{subject} never arrived at {at}");
}

#[tokio::test(flavor = "multi_thread")]
async fn letters_are_there_and_new_ones_arrive() {
    let folder = tempfile::tempdir().unwrap();
    let mut demo = Demo::open(folder.path(), Size::Tiny, &[]).unwrap();
    demo.open_mail().await.unwrap();
    let tree = start(&mut demo).await;
    let [dana, sam, lee, jo] = [
        enter(&tree, "dana").await,
        enter(&tree, "sam").await,
        enter(&tree, "lee").await,
        enter(&tree, "jo").await,
    ];

    // The shared inbox: some of it is somebody's, and one letter from Claude
    // still waits, so that somebody can say no.
    let threads = records(&tree, &jo, "/support", "thread").await;
    let about = |subject: &str| {
        let found = threads.iter().find(|thread| thread["subject"] == subject);
        found.unwrap_or_else(|| panic!("no {subject} in {threads:?}"))
    };
    let kit = about("Building the kit in a living room");
    assert_eq!((&kit["count"], &kit["unread"]), (&json!(5), &json!(1)));
    let school = about("A class of 24 and one boat");
    assert_eq!(school["assigned"], json!(lee.user));
    let waiting = records(&tree, &jo, "/support", "outgoing").await;
    assert_eq!(waiting.len(), 1);
    assert_eq!(
        (&waiting[0]["state"], &waiting[0]["ai"]),
        (&json!("waiting"), &json!(true))
    );
    // Dana's own inbox is nobody else's business, and that of Tidewater is.
    let own = json!({ "ref": "/avatars/sam/mail" });
    let own = Op::parse("get", own).unwrap().into();
    assert!(tree.run(&dana, own).await.is_err());

    // The boat has an address on its own domain, and no account anywhere.
    let boat = records(&tree, &jo, "/launch/hello", "thread").await;
    let asks = boat
        .iter()
        .find(|it| it["subject"] == "Can I row one before I buy it?");
    assert_eq!(asks.expect("a question about the boat")["count"], 2);
    let is_junk = |it: &&Value| it["folders"] == json!(["spam"]);
    assert_eq!(boat.iter().filter(is_junk).count(), 1);
    assert!(
        records(&tree, &jo, "/launch/hello", "account")
            .await
            .is_empty()
    );

    // Sam writes to Lee, and Lee has it.
    let runs = tree.clone();
    let runs = tokio::spawn(async move { runs.tend().await });
    let letter = json!({
        "to": ["lee@tidewater.example"], "subject": "The blue gloves", "text": "I have them.",
        "at": 0,
    });
    let send = json!({ "ref": "/avatars/sam/mail", "action": "send", "input": letter });
    ok(&tree, &sam, "call", send).await;
    arrives(&tree, &lee, "/avatars/lee/mail", "The blue gloves").await;
    // Jo answers from the boat. It goes out through the server of the demo.
    let letter = json!({
        "to": ["tamsin@vale.example"], "subject": "Come on Saturday", "text": "There is parking.",
        "at": 0,
    });
    let send = json!({ "ref": "/launch/hello", "action": "send", "input": letter });
    ok(&tree, &jo, "call", send).await;
    arrives(&tree, &jo, "/launch/hello", "Come on Saturday").await;
    let out = records(&tree, &jo, "/launch/hello", "outgoing").await;
    assert_eq!(out, [Value::Null; 0]);
    // Nobody outside can be reached, and Sam is told.
    let letter = json!({
        "to": ["somebody@example.com"], "subject": "Hello out there", "text": "?", "at": 0,
    });
    let send = json!({ "ref": "/avatars/sam/mail", "action": "send", "input": letter });
    ok(&tree, &sam, "call", send).await;
    let mut state = Value::Null;
    for _ in 0..600 {
        let all = records(&tree, &sam, "/avatars/sam/mail", "outgoing").await;
        let one = all.iter().find(|out| out["subject"] == "Hello out there");
        state = one.map(|out| out["state"].clone()).unwrap_or_default();
        if state == "failed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(state, "failed");
    runs.abort();
    let _ = runs.await;

    // After a restart it is all still there, on both sides.
    drop(tree);
    drop(demo);
    let mut demo = Demo::open(folder.path(), Size::Tiny, &[]).unwrap();
    demo.open_mail().await.unwrap();
    let tree = start(&mut demo).await;
    let runs = tree.clone();
    let runs = tokio::spawn(async move { runs.tend().await });
    let lee = enter(&tree, "lee").await;
    let check = json!({ "ref": "/avatars/lee/mail", "action": "check_now" });
    ok(&tree, &lee, "call", check).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let all = records(&tree, &lee, "/avatars/lee/mail", "thread").await;
    assert!(
        all.iter()
            .any(|thread| thread["subject"] == "The blue gloves")
    );
    runs.abort();
}
