//! Automations on the real core and real storage, between a real inbox, table,
//! channel and folder.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op, WayIn};
use nbk_driver::{
    ActionDef, CONTRACT, Call, Cx, Driver, Kind, Level, Manifest, Outcome, RecordDef, Value,
    async_trait, json,
};
use nbk_mail::{Mail, Reader};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;

type Answer = nbk_core::Result<Value>;

/// A step that takes as long as a test wants, so that something can happen in the
/// middle of a run.
struct Doors;
static ARRIVED: Semaphore = Semaphore::const_new(0);
static OPEN: Semaphore = Semaphore::const_new(0);

#[async_trait]
impl Driver for Doors {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "doors".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![RecordDef::new("nothing", vec![])],
                // It only looks, so it is not refused when it is done. What comes after it is
                // what this is about.
                actions: vec![ActionDef::new("knock", "Knock").needs(Level::Read)],
                ..Kind::records("door", "Door")
            }],
        }
    }

    async fn act(&self, _cx: &Cx, _call: &Call) -> nbk_driver::Result<Outcome> {
        ARRIVED.add_permits(1);
        OPEN.acquire().await.unwrap().forget();
        Ok(Outcome::default())
    }
}

struct Stage {
    tree: Tree,
    dana: Caller,
    /// May change the folder with the automation, and cannot open the places it
    /// works in.
    jo: Caller,
    clock: Arc<AtomicI64>,
    trouble: Arc<Mutex<Vec<String>>>,
    folder: tempfile::TempDir,
}

fn open(folder: &Path, clock: &Arc<AtomicI64>, trouble: &Arc<Mutex<Vec<String>>>) -> Tree {
    let (clock, trouble) = (clock.clone(), trouble.clone());
    Tree::open(Setup {
        storage: Arc::new(Store::open(folder).unwrap()),
        drivers: vec![
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_users::Users),
            Arc::new(Mail::new(Reader::Here)),
            Arc::new(nbk_chat::Chat),
            Arc::new(nbk_table::Tables),
            Arc::new(nbk_automation::Automations),
            Arc::new(Doors),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "user".into(),
            file: "file".into(),
        },
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        patience: Duration::from_secs(30),
        trouble: Arc::new(move |text| trouble.lock().unwrap().push(text.into())),
    })
    .unwrap()
}

/// Lets what runs all the time begin. The inbox listens for mail that way, and
/// whoever waits for everything that is due would wait for that as well.
async fn begin(tree: &Tree) {
    let _ = tokio::time::timeout(Duration::from_millis(200), tree.tend_once()).await;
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
        proved: Some(Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}

/// A mail with a PDF, as it comes from a server.
fn letter(subject: &str, id: &str) -> String {
    [
        "From: Ada Nord <ada@nord.example>",
        "To: support@tidewater.example",
        &format!("Subject: {subject}"),
        &format!("Message-ID: <{id}@nord.example>"),
        "Date: Thu, 24 Dec 2026 23:00:00 +0000",
        "MIME-Version: 1.0",
        "Content-Type: multipart/mixed; boundary=xx",
        "",
        "--xx",
        "Content-Type: text/plain",
        "",
        "It drips. {row.ref} @everyone",
        "--xx",
        "Content-Type: application/pdf",
        "Content-Disposition: attachment; filename=\"hull 7.pdf\"",
        "",
        "%PDF-1.4 not really",
        "--xx--",
        "",
    ]
    .join("\r\n")
}

impl Stage {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let trouble = Arc::default();
        let tree = open(folder.path(), &clock, &trouble);
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = enter(&tree, &code).await;
        let mut stage = Self {
            jo: dana.clone(),
            tree,
            dana,
            clock,
            trouble,
            folder,
        };
        stage.ok("add_avatar", json!({ "name": "Jo" })).await;
        let code = stage.ok("invite", json!({ "user": "jo" })).await["code"].clone();
        stage.jo = enter(&stage.tree, code.as_str().unwrap()).await;
        for (name, kind, input) in [
            ("shared", "folder", json!({})),
            ("inbox", "folder", json!({})),
            ("support", "inbox", json!({})),
            ("team", "channel", json!({})),
            ("bugs", "table", json!({ "template": "empty" })),
        ] {
            let new = json!({ "in": "/", "name": name, "kind": kind, "input": input });
            stage.ok("create", new).await;
        }
        let share = json!({ "ref": "/shared", "user": "jo", "level": "write" });
        stage.ok("share", share).await;
        let new = json!({ "in": "/shared", "name": "Mail to bugs", "kind": "automation" });
        stage.ok("create", new).await;
        begin(&stage.tree).await;
        stage
    }

    async fn again(self) -> Self {
        let Self {
            tree,
            dana,
            jo,
            clock,
            trouble,
            folder,
        } = self;
        // Whatever runs is cut off, wherever it is.
        let _ = tokio::time::timeout(Duration::from_millis(50), tree.tend()).await;
        drop(tree);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let tree = open(folder.path(), &clock, &trouble);
        begin(&tree).await;
        Self {
            tree,
            dana,
            jo,
            clock,
            trouble,
            folder,
        }
    }

    async fn run_as(&self, who: &Caller, id: &str, input: Value) -> Answer {
        let answer = self.tree.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    async fn ok(&self, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run_as(&self.dana, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    /// Uses an action of the automation. Turning it on takes saying what they have
    /// seen, and here everybody has seen the latest.
    async fn act_as(&self, who: &Caller, action: &str, input: Value) -> Answer {
        let at = "/shared/Mail to bugs";
        let mut call = json!({ "ref": at, "action": action, "input": input });
        if ["save", "turn_on"].contains(&action) {
            let seen = self.ok("describe", json!({ "ref": at })).await;
            call["base"] = json!(seen["entry"]["inside"].as_i64().unwrap_or(0));
        }
        Ok(self.run_as(who, "call", call).await?["reply"].clone())
    }

    async fn call(&self, at: &str, action: &str, input: Value) -> Value {
        let call = json!({ "ref": at, "action": action, "input": input });
        self.ok("call", call).await["reply"].clone()
    }

    async fn records(&self, at: &str, kind: &str) -> Vec<Value> {
        let query = json!({ "ref": at, "query": { "kind": kind, "limit": 1000 } });
        self.ok("query", query).await["items"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn runs(&self) -> Vec<Value> {
        self.records("/shared/Mail to bugs", "run").await
    }

    async fn arrives(&self, subject: &str, id: &str) -> String {
        let mail = json!({ "text": letter(subject, id) });
        let reply = self.call("/support", "bring_in", mail).await;
        reply["id"].as_str().unwrap().to_owned()
    }

    async fn tend(&self) {
        for _ in 0..4 {
            self.clock.fetch_add(1500, Ordering::SeqCst);
            self.tree.tend_once().await.unwrap();
        }
    }

    async fn names(&self, at: &str) -> Vec<String> {
        let page = self.ok("list", json!({ "ref": at })).await;
        let all = page["items"].as_array().unwrap().iter();
        all.map(|it| it["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn start() -> Value {
    json!({ "when": "happens", "at": "/support", "what": "added", "record": "message",
            "only": [{ "what": "{start.attached}", "is": "filled" }] })
}

/// The sentence from the brief: a row, the file, and a message to the team.
fn steps() -> Value {
    json!([
        { "id": "row", "title": "Add a row", "does": "call", "at": "/bugs", "action": "add",
          "input": { "title": "{start.subject}", "text": "From {start.from}: {start|link}" } },
        { "id": "files", "does": "for_each", "over": "{start.attached}", "steps": [
            { "id": "file", "title": "Keep the file", "does": "create", "at": "/inbox",
              "name": "{each.name}", "file": "{each}" },
        ] },
        { "id": "tell", "title": "Tell the team", "does": "call", "at": "/team", "action": "send",
          "input": { "text": "New bug: {row|link}, with {start.attached|count} file" } },
    ])
}

fn all(on: bool) -> Value {
    json!({ "start": start(), "steps": steps(), "on": on })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mail_becomes_a_row_a_file_and_a_message() {
    let stage = Stage::new().await;
    stage.act_as(&stage.dana, "save", all(true)).await.unwrap();
    let mail = stage.arrives("Boat leaks", "m1").await;
    stage.tend().await;

    let runs = stage.runs().await;
    assert_eq!(runs.len(), 1, "{:?}", stage.trouble.lock());
    assert_eq!(runs[0]["fields"]["state"], "done", "{}", runs[0]);
    let because = runs[0]["fields"]["because"].as_str().unwrap();
    assert!(because.ends_with(&format!("#message/{mail}")), "{because}");

    let rows = stage.records("/bugs", "row").await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["fields"]["title"], "Boat leaks");
    assert_eq!(stage.names("/inbox").await, ["hull 7.pdf"]);
    let file = stage
        .ok("read", json!({ "ref": "/inbox/hull 7.pdf" }))
        .await;
    assert_eq!(file["text"], "%PDF-1.4 not really");
    let said = stage.records("/team", "message").await;
    let (text, row) = (said[0]["fields"]["text"].as_str().unwrap(), &rows[0]["id"]);
    let link = format!("#row/{}), with 1 file", row.as_str().unwrap());
    assert!(
        text.starts_with("New bug: [Boat leaks](node:") && text.ends_with(&link),
        "{text}"
    );

    // It is signed, and counts as an AI: what an AI does to a mail has to wait.
    let by = &said[0]["fields"];
    assert_eq!(
        (&by["ai"], &by["through"]),
        (&json!(true), &json!("Mail to bugs"))
    );

    // All of the run is taken back in one request, by whoever may do that.
    let changes = runs[0]["fields"]["changes"].clone();
    assert_eq!(changes.as_array().unwrap().len(), 3);
    let undone = stage.ok("undo", json!({ "changes": changes })).await;
    assert_eq!(undone["skipped"], json!([]), "{undone}");
    assert_eq!(stage.records("/bugs", "row").await.len(), 0);
    assert_eq!(stage.names("/inbox").await.len(), 0);
}

/// Jo may change the automation, and cannot open the bugs. Whatever Jo does with
/// it, nothing arrives there and nothing of it reaches Jo.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_changes_it_gets_nothing_that_is_not_theirs() {
    let stage = Stage::new().await;
    stage.act_as(&stage.dana, "save", all(true)).await.unwrap();
    let shown = stage.act_as(&stage.jo, "show", json!({})).await.unwrap();
    let mut steps = shown["steps"].clone();
    // Everything that arrives should be copied to where Jo can read it.
    let steal = json!({ "does": "create", "at": "/shared", "name": "stolen.txt",
                        "text": "{start.subject}" });
    steps.as_array_mut().unwrap().push(steal);
    let new = json!({ "start": shown["start"], "steps": steps });
    stage.act_as(&stage.jo, "save", new.clone()).await.unwrap();
    stage.arrives("Secret", "m1").await;
    stage.tend().await;
    assert_eq!(
        (stage.runs().await.len(), stage.names("/shared").await.len()),
        (0, 1)
    );

    // Jo turns it on, by itself and while saving, and as somebody Jo is not.
    let on = |with: Value| {
        let mut new = new.clone();
        new["on"] = json!(true);
        new["avatar"] = with;
        new
    };
    for (action, input) in [
        ("turn_on", json!({})),
        ("turn_on", json!({ "avatar": "dana" })),
        ("save", on(json!(null))),
        ("save", on(json!("dana"))),
    ] {
        let refused = stage.act_as(&stage.jo, action, input).await;
        let fine = matches!(
            refused,
            Err(Error::BadInput { .. } | Error::NoAccess { .. })
        );
        assert!(fine, "{action}: {refused:?}");
    }
    // Trying it shows only what Jo can open.
    let item = json!({ "item": "/support" });
    assert!(stage.act_as(&stage.jo, "try", item).await.is_err());

    // Dana hears once why it stopped, and turns on what is there now.
    let notices = stage.ok("notices", json!({ "unseen": true })).await;
    let texts: Vec<_> = notices["items"].as_array().unwrap().iter().collect();
    let about = texts
        .iter()
        .filter(|it| it["said"]["id"] == "changed")
        .count();
    assert_eq!(about, 1, "{notices}");
    stage
        .act_as(&stage.dana, "turn_on", json!({}))
        .await
        .unwrap();
    stage.arrives("Now it is Dana who said so", "m2").await;
    stage.tend().await;
    assert_eq!(stage.names("/shared").await.len(), 2);
}

/// Somebody finds better words for a step. It goes on, and nobody hears of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_title_stops_nothing() {
    let stage = Stage::new().await;
    stage.act_as(&stage.dana, "save", all(true)).await.unwrap();
    let shown = stage.act_as(&stage.jo, "show", json!({})).await.unwrap();
    let (start, mut steps) = (shown["start"].clone(), shown["steps"].clone());
    steps[0]["title"] = json!("Write it down");
    steps[1]["title"] = json!("Every file");
    let new = json!({ "start": start, "steps": steps });
    let reply = stage.act_as(&stage.jo, "save", new.clone()).await.unwrap();
    assert_eq!(reply["on"], true);
    let shown = stage.act_as(&stage.dana, "show", json!({})).await.unwrap();
    assert_eq!(shown["steps"], new["steps"]);
    assert_eq!(shown["behind"]["stopped"], Value::Null);
    stage.arrives("Boat leaks", "m1").await;
    stage.tend().await;
    assert_eq!(stage.records("/bugs", "row").await.len(), 1);
    let notices = stage.ok("notices", json!({ "unseen": true })).await;
    let mut all = notices["items"].as_array().unwrap().iter();
    assert!(all.all(|it| it["said"]["id"] != "changed"), "{notices}");

    // One other letter in what it does, and it stops.
    let mut steps = new["steps"].clone();
    steps[0]["input"]["title"] = json!("{start.subject}!");
    let reply = stage.act_as(&stage.jo, "save", json!({ "start": start, "steps": steps }));
    assert_eq!(reply.await.unwrap()["on"], false);
    stage.arrives("Mast broke", "m2").await;
    stage.tend().await;
    assert_eq!(stage.records("/bugs", "row").await.len(), 1);
}

/// The button does no more than whoever presses it could.
#[tokio::test(flavor = "multi_thread")]
async fn by_hand_it_works_for_those_who_could_do_it_themselves() {
    let stage = Stage::new().await;
    let id = stage.arrives("Boat leaks", "m1").await;
    let support = stage.ok("get", json!({ "ref": "/support" })).await["ref"].clone();
    let item = json!({ "item": format!("{}#message/{id}", support.as_str().unwrap()) });
    let off = stage.act_as(&stage.dana, "run", item.clone()).await;
    assert!(matches!(off, Err(Error::BadInput { .. })), "{off:?}");
    stage.act_as(&stage.dana, "save", all(true)).await.unwrap();
    assert!(stage.act_as(&stage.jo, "run", item.clone()).await.is_err());
    // Without a word about what it is for, it cannot open it either.
    stage.act_as(&stage.jo, "run", json!({})).await.unwrap();
    stage.tend().await;
    let failed = stage.runs().await;
    assert_eq!(failed[0]["fields"]["state"], "failed", "{}", failed[0]);
    assert_eq!(stage.records("/bugs", "row").await.len(), 0);

    stage.act_as(&stage.dana, "run", item).await.unwrap();
    stage.tend().await;
    assert_eq!(stage.records("/bugs", "row").await.len(), 1);
}

/// It says what it would do, with the real values, and does nothing.
#[tokio::test(flavor = "multi_thread")]
async fn trying_it_changes_nothing() {
    let stage = Stage::new().await;
    let id = stage.arrives("Boat leaks", "m1").await;
    let support = stage.ok("get", json!({ "ref": "/support" })).await["ref"].clone();
    let item = format!("{}#message/{id}", support.as_str().unwrap());
    let mut plan = all(false);
    plan.as_object_mut().unwrap().remove("on");
    plan["item"] = json!(item);
    let before = stage.ok("changes", json!({})).await["last"].clone();
    let tried = stage
        .act_as(&stage.dana, "try", plan.clone())
        .await
        .unwrap();
    assert_eq!(stage.ok("changes", json!({})).await["last"], before);
    assert_eq!(tried["starts"], true);
    let steps = tried["steps"].as_array().unwrap();
    assert!(steps.iter().all(|step| step["wrong"].is_null()), "{tried}");
    assert_eq!(steps[0]["would"]["input"]["input"]["title"], "Boat leaks");
    assert_eq!(steps[2]["would"]["input"]["name"], "hull 7.pdf");
    assert_eq!(
        steps[3]["would"]["input"]["input"]["text"],
        "New bug: [(Add a row)]((Add a row)), with 1 file"
    );

    // What would go wrong is said before it does.
    plan["steps"] = json!([{ "does": "call", "at": "/bugs", "action": "fly" },
                           { "does": "call", "at": "/bugs", "action": "add",
                             "input": { "wings": 2 } }]);
    let tried = stage.act_as(&stage.dana, "try", plan).await.unwrap();
    let wrong = |n: usize| tried["steps"][n]["wrong"].as_str().unwrap().to_owned();
    assert!(
        wrong(0).contains("no action fly") && wrong(1).contains("wings"),
        "{tried}"
    );
}

/// The program ends in the middle of a pause, and once more right after a step.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_loses_nothing_and_repeats_nothing() {
    let stage = Stage::new().await;
    let mut plan = all(true);
    let wait = json!({ "id": "pause", "does": "wait", "n": 1, "unit": "hours" });
    plan["steps"].as_array_mut().unwrap().insert(1, wait);
    stage.act_as(&stage.dana, "save", plan).await.unwrap();
    stage.arrives("Boat leaks", "m1").await;
    stage.tend().await;
    let stage = stage.again().await;
    stage.tend().await;
    assert_eq!(stage.runs().await[0]["fields"]["state"], "waiting");
    assert_eq!(stage.records("/bugs", "row").await.len(), 1);
    assert_eq!(stage.records("/team", "message").await.len(), 0);
    // Something arrives, and the program ends before anybody looked.
    stage.arrives("Mast broke", "m2").await;
    stage.clock.fetch_add(3_700_000, Ordering::SeqCst);
    let stage = stage.again().await;
    stage.tend().await;
    stage.clock.fetch_add(3_700_000, Ordering::SeqCst);
    let stage = stage.again().await;
    stage.tend().await;
    let runs = stage.runs().await;
    let states: Vec<_> = runs.iter().map(|run| &run["fields"]["state"]).collect();
    assert_eq!(states, ["done", "done"]);
    assert_eq!(stage.records("/bugs", "row").await.len(), 2);
    assert_eq!(stage.records("/team", "message").await.len(), 2);
}

/// The life of an automation on the real core: with people of every level, undo, a
/// restart and the trash.
#[tokio::test(flavor = "multi_thread")]
async fn it_lives_like_every_other_node() {
    // The core of this test knows one other node, and it is called `node:k29x`.
    let steps = json!([{ "title": "Say so", "does": "comment", "at": "node:k29x",
                         "text": "It is {run.at|day}" }]);
    let sample = nbk_tree_test::Sample {
        kind: "automation",
        create: Value::Null,
        steps: vec![
            (
                "save",
                json!({ "start": { "when": "hand" }, "steps": steps }),
            ),
            ("turn_on", json!({})),
            ("show", json!({})),
            ("try", json!({})),
            ("run", json!({})),
            ("turn_off", json!({})),
        ],
    };
    let driver = Arc::new(nbk_automation::Automations);
    let found = nbk_tree_test::problems(driver, vec![sample]).await;
    assert_eq!(found, Vec::<String>::new());
}

/// Somebody connects an inbox with years of letters in it. None of them has just
/// arrived.
#[tokio::test(flavor = "multi_thread")]
async fn old_letters_start_nothing() {
    let stage = Stage::new().await;
    stage.act_as(&stage.dana, "save", all(true)).await.unwrap();
    let sent = "Date: Thu, 24 Dec 2026 23:00:00 +0000";
    let old = letter("From last year", "m0").replace(sent, "Date: Tue, 23 Dec 2025 15:00:00 +0000");
    stage
        .call("/support", "bring_in", json!({ "text": old }))
        .await;
    let new = letter("From now", "m1");
    stage
        .call("/support", "bring_in", json!({ "text": new }))
        .await;
    stage.tend().await;
    let rows = stage.records("/bugs", "row").await;
    let titles: Vec<_> = rows.iter().map(|row| &row["fields"]["title"]).collect();
    assert_eq!(titles, ["From now"]);
}

/// Two real ones that feed each other come to an end, and say so.
#[tokio::test(flavor = "multi_thread")]
async fn a_real_circle_ends() {
    let stage = Stage::new().await;
    let first = json!({
        "start": { "when": "happens", "at": "/bugs", "what": "added", "record": "row" },
        "steps": [{ "does": "call", "at": "/team", "action": "send",
                    "input": { "text": "{start.title}" } }],
        "on": true,
    });
    stage.act_as(&stage.dana, "save", first).await.unwrap();
    let new = json!({ "in": "/shared", "name": "Back", "kind": "automation" });
    stage.ok("create", new).await;
    let back = json!({
        "start": { "when": "happens", "at": "/team", "what": "added", "record": "message" },
        "steps": [{ "does": "call", "at": "/bugs", "action": "add",
                    "input": { "title": "{start.text}" } }],
        "on": true,
    });
    // It was just made, and nobody has written anything in it.
    let save = json!({ "ref": "/shared/Back", "action": "save", "input": back, "base": 0 });
    stage.ok("call", save).await;
    stage.call("/bugs", "add", json!({ "title": "Ping" })).await;
    for _ in 0..8 {
        stage.tend().await;
    }
    let rows = stage.records("/bugs", "row").await.len();
    assert!((2..=4).contains(&rows), "{rows}");
    let mut all = stage.runs().await;
    all.extend(stage.records("/shared/Back", "run").await);
    let circles = all.iter().filter(|run| run["fields"]["error"] == "circles");
    assert_eq!(circles.count(), 1, "{all:?}");
    let notices = stage.ok("notices", json!({ "unseen": true })).await;
    let all = notices["items"].as_array().unwrap();
    assert!(
        all.iter().any(|it| it["said"]["id"] == "circles"),
        "{notices}"
    );
}

/// It uses several places, and starts only for what happens at the one it waits
/// at. What people do by hand where it adds something is no start.
#[tokio::test(flavor = "multi_thread")]
async fn it_starts_only_for_the_place_it_waits_at() {
    let stage = Stage::new().await;
    let folder = json!({ "in": "/", "name": "waiting", "kind": "folder" });
    stage.ok("create", folder).await;
    let channel = json!({ "in": "/waiting", "name": "yard", "kind": "channel" });
    stage.ok("create", channel).await;
    let plan = json!({
        // Anything that is added, whatever it is.
        "start": { "when": "happens", "at": "/waiting", "what": "added" },
        "steps": [{ "does": "call", "at": "/bugs", "action": "add",
                    "input": { "title": "{start.text}" } }],
        "on": true,
    });
    stage.act_as(&stage.dana, "save", plan).await.unwrap();
    stage
        .call("/bugs", "add", json!({ "title": "By hand" }))
        .await;
    stage.tend().await;
    assert_eq!(stage.runs().await, [Value::Null; 0], "a row by hand");
    // Somewhere in the folder is at that place as well.
    let say = json!({ "text": "In the yard" });
    stage.call("/waiting/yard", "send", say).await;
    stage.tend().await;
    assert_eq!(stage.runs().await.len(), 1);
    let rows = stage.records("/bugs", "row").await;
    let titles: Vec<_> = rows.iter().map(|row| &row["fields"]["title"]).collect();
    assert_eq!(titles, ["By hand", "In the yard"]);
}

/// Dana turns it off while it is in the middle of a run. Whatever comes after that
/// step is not told to anybody.
#[tokio::test(flavor = "multi_thread")]
async fn it_tells_nobody_after_it_was_turned_off() {
    let stage = Stage::new().await;
    let door = json!({ "in": "/", "name": "door", "kind": "door" });
    stage.ok("create", door).await;
    let steps = json!([
        { "does": "call", "at": "/door", "action": "knock" },
        { "does": "tell", "who": "everyone", "text": "Sorry about that" },
    ]);
    let plan = json!({ "start": { "when": "hand" }, "steps": steps, "on": true });
    stage.act_as(&stage.dana, "save", plan).await.unwrap();
    stage.act_as(&stage.dana, "run", json!({})).await.unwrap();
    stage.clock.fetch_add(1500, Ordering::SeqCst);
    let tree = stage.tree.clone();
    let at_work = tokio::spawn(async move { tree.tend_once().await });
    let arrived = tokio::time::timeout(Duration::from_secs(20), ARRIVED.acquire());
    arrived.await.unwrap().unwrap().forget();
    stage
        .act_as(&stage.dana, "turn_off", json!({}))
        .await
        .unwrap();
    OPEN.add_permits(10);
    at_work.await.unwrap().unwrap();
    stage.tend().await;
    let told = stage.run_as(&stage.jo, "notices", json!({})).await.unwrap();
    assert!(!told.to_string().contains("Sorry about that"), "{told}");
    let run = &stage.runs().await[0]["fields"];
    assert_eq!(
        (&run["state"], &run["error"]),
        (&json!("stopped"), &json!("off"))
    );
}

/// "It does exactly what they turned on." The name of the automation is not a part of
/// that, and anybody with Write can give it another one. So it is not something to
/// put into a place that they cannot open.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_name_says_nothing_in_a_closed_place() {
    let stage = Stage::new().await;
    let steps = json!([{ "does": "call", "at": "/bugs", "action": "add",
                         "input": { "title": "From {run.name}: {start.subject}" } }]);
    let plan = json!({ "start": start(), "steps": steps, "on": true });
    stage.act_as(&stage.dana, "save", plan).await.unwrap();
    let at = stage
        .ok("get", json!({ "ref": "/shared/Mail to bugs" }))
        .await["ref"]
        .clone();
    let rename = json!({ "ref": at, "name": "Jo was here" });
    stage.run_as(&stage.jo, "move", rename).await.unwrap();
    stage.arrives("Boat leaks", "m1").await;
    stage.tend().await;
    let rows = json!(stage.records("/bugs", "row").await).to_string();
    assert!(rows.contains("Boat leaks"), "{rows}");
    assert!(!rows.contains("Jo was here"), "{rows}");
}

/// The same with the real chat, which reads Markdown.
#[tokio::test(flavor = "multi_thread")]
async fn a_letter_calls_nobody_in_the_channel() {
    let stage = Stage::new().await;
    let steps = json!([{ "does": "call", "at": "/team", "action": "send",
                         "input": { "text": "{start.subject}" } }]);
    let plan = json!({ "start": start(), "steps": steps, "on": true });
    stage.act_as(&stage.dana, "save", plan).await.unwrap();
    let subjects = [
        "@everyone",
        "&#64;here",
        "@&#101;veryone",
        "&commat;channel",
        "@jo",
    ];
    for (n, subject) in subjects.iter().enumerate() {
        stage.arrives(subject, &format!("m{n}")).await;
    }
    stage.tend().await;
    let said = stage.records("/team", "message").await;
    assert_eq!(said.len(), subjects.len());
    for message in &said {
        let fields = &message["fields"];
        assert_eq!(fields["calls"], Value::Null, "{fields}");
        assert_eq!(fields["mentions"], Value::Null, "{fields}");
    }
}
