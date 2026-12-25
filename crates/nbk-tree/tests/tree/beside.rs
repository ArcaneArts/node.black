//! A runner beside the turns at a folder: something long that only reads the
//! folder, and must not keep everybody waiting.

use crate::stage::{Did, Stage};
use nbk_core::{Caller, Core, Target};
use nbk_driver::*;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// What happened in each node, by its ID.
#[derive(Default, Clone, Debug)]
struct Seen {
    started: usize,
    /// How many are at work right now, and the most there ever were.
    now: usize,
    most: usize,
    /// How many were at work while the node was settled.
    while_settling: usize,
    /// Set by a test, to let the runs come to an end.
    go: bool,
}

static SEEN: Mutex<Option<HashMap<String, Seen>>> = Mutex::new(None);

fn all() -> MutexGuard<'static, Option<HashMap<String, Seen>>> {
    SEEN.lock().unwrap_or_else(|broken| broken.into_inner())
}

fn with<T>(node: &str, change: impl FnOnce(&mut Seen) -> T) -> T {
    let node = node.trim_start_matches("node:").to_owned();
    change(all().get_or_insert_default().entry(node).or_default())
}

/// One run at work. It is over when this is dropped, also if it was cut off.
struct AtWork(String);

impl AtWork {
    fn on(node: &str) -> Self {
        with(node, |seen| {
            seen.started += 1;
            seen.now += 1;
            seen.most = seen.most.max(seen.now);
        });
        Self(node.into())
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        with(&self.0, |seen| seen.now -= 1);
    }
}

/// A folder that is copied somewhere, which takes long.
pub struct Copied;

fn mark(id: &str, text: &str) -> Record {
    Record::new("mark", id).with("text", text)
}

#[async_trait]
impl Driver for Copied {
    fn manifest(&self) -> Manifest {
        let text = || FieldDef::new("text", "Text", Holds::Text);
        let runner = || FieldDef::new("runner", "Runner", Holds::Text).required();
        let mine = FieldDef::new("mine", "Mine", Holds::Bool);
        let kind = Kind {
            records: vec![RecordDef::new("mark", vec![text()])],
            actions: vec![
                ActionDef::new("note", "Note").input(vec![text().required()]),
                ActionDef::new("ask", "Ask").input(vec![runner(), mine]),
            ],
            activity: vec![ActivityDef::new("noted", "noted {text}")],
            runners: vec![
                RunnerDef::new("copy", When::Asked).beside(),
                RunnerDef::new("in_turn", When::Asked),
            ],
            ..Kind::new("copied", "Copied", SyncWay::Own)
        };
        Manifest {
            id: "copied".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![kind],
        }
    }

    async fn act(&self, _cx: &Cx, call: &Call) -> Did<Outcome> {
        let text = |name: &str| call.input.get(name).and_then(Value::as_str);
        if let Some(runner) = text("runner") {
            let out = Outcome::default();
            return Ok(match call.input.get("mine") {
                Some(Value::Bool(true)) => out.wake_me(runner, 0),
                _ => out.wake(runner, 0),
            });
        }
        let new = mark("m", text("text").unwrap_or_default());
        Ok(Outcome::default().say("noted", &new).put(new))
    }

    /// Reads a record, takes its time, and writes the record.
    async fn run(&self, cx: &Cx, _runner: &str, _memo: Value) -> Did<Outcome> {
        let _at_work = AtWork::on(&cx.node.id);
        let found = cx.find("mark", "m").await?;
        let text = found.map_or_else(String::new, |found| found.text("text").to_owned());
        while !with(&cx.node.id, |seen| seen.go) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // What it saves on the way does not mean that it has seen the rest.
        let half = mark("half", &format!("half of {text}"));
        cx.save(Outcome::default().say("noted", &half).put(half))
            .await?;
        let done = mark("m", &format!("{text}, copied"));
        Ok(Outcome::default().say("noted", &done).put(done))
    }

    async fn settle(&self, cx: &Cx) -> Did<Outcome> {
        let now = with(&cx.node.id, |seen| {
            seen.while_settling = seen.while_settling.max(seen.now);
            seen.now
        });
        if now > 0 {
            // Long enough for a run that goes on to be noticed.
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok(Outcome::default())
    }

    fn answers(&self, ask: &Ask) -> Option<Level> {
        (ask.method == "PUT").then_some(Level::Write)
    }

    async fn answer(&self, cx: &Cx, ask: Ask) -> Did<Answer> {
        let path = cx.folder().await?.join(&ask.path);
        std::fs::write(path, "x").map_err(|e| nbk_driver::Error::broken(e.to_string()))?;
        Ok(Answer {
            status: 200,
            headers: vec![],
            body: Body::empty(),
        })
    }
}

async fn ask(stage: &Stage, who: &Caller, at: &str, runner: &str, mine: bool) {
    let input = json!({ "runner": runner, "mine": mine });
    let call = json!({ "ref": at, "action": "ask", "input": input });
    stage.ok(who, "call", call).await;
}

fn note(at: &str, text: &str) -> Value {
    json!({ "ref": at, "action": "note", "input": { "text": text } })
}

async fn text(stage: &Stage, at: &str, id: &str) -> String {
    let query = json!({ "ref": at, "query": { "kind": "mark", "limit": 9 } });
    let found = stage.ok(&stage.dana, "query", query).await;
    let mut all = found["items"].as_array().unwrap().iter();
    let found = all.find(|it| it["id"] == id);
    found.map_or_else(String::new, |it| {
        it["fields"]["text"].as_str().unwrap().to_owned()
    })
}

/// Lets everything run that is due, next to the test.
fn tend(stage: &Stage) -> tokio::task::JoinHandle<()> {
    let tree = stage.tree.clone();
    tokio::spawn(async move { tree.tend_once().await.unwrap() })
}

async fn until(node: &str, what: impl Fn(&Seen) -> bool) {
    let wait = async {
        while !with(node, |seen| what(seen)) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let done = tokio::time::timeout(Duration::from_secs(60), wait).await;
    done.unwrap_or_else(|_| panic!("it never came to that: {:?}", with(node, |s| s.clone())));
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_waits_for_a_runner_beside() {
    let stage = Stage::new().await;
    for (runner, waits) in [("copy", false), ("in_turn", true)] {
        let at = stage.make("/", runner, "copied").await;
        ask(&stage, &stage.dana, &at, runner, false).await;
        let tending = tend(&stage);
        until(&at, |seen| seen.now == 1).await;
        let act = stage.ok(&stage.dana, "call", note(&at, "meanwhile"));
        let mut act = std::pin::pin!(act);
        if waits {
            let soon = tokio::time::timeout(Duration::from_millis(300), &mut act).await;
            assert!(soon.is_err(), "it should have waited for its turn");
            with(&at, |seen| seen.go = true);
        }
        act.await;
        with(&at, |seen| seen.go = true);
        tending.await.unwrap();
    }
}

/// The first rule: never twice at once in one folder, whoever asked.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_runner_never_runs_twice_at_once() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    let at = stage.make("/", "box", "copied").await;
    stage.share(&at, "sam", "write").await;
    ask(&stage, &stage.dana, &at, "copy", false).await;
    ask(&stage, &stage.dana, &at, "copy", true).await;
    ask(&stage, &sam, &at, "copy", true).await;
    let mut all = Vec::new();
    for _ in 0..3 {
        all.push(tend(&stage));
        until(&at, |seen| seen.now == 1).await;
    }
    with(&at, |seen| seen.go = true);
    for one in all {
        one.await.unwrap();
    }
    // Those that had to wait are not forgotten.
    for _ in 0..3 {
        stage.wait(5000);
        stage.tree.tend_once().await.unwrap();
    }
    let seen = with(&at, |seen| seen.clone());
    assert_eq!((seen.started, seen.most), (3, 1), "{seen:?}");
}

/// The second: it never saves over an action that finished in between, also if
/// it has saved something itself since.
#[tokio::test(flavor = "multi_thread")]
async fn what_changed_during_a_run_is_not_overwritten() {
    let stage = Stage::new().await;
    let at = stage.make("/", "box", "copied").await;
    stage.ok(&stage.dana, "call", note(&at, "one")).await;
    ask(&stage, &stage.dana, &at, "copy", false).await;
    let tending = tend(&stage);
    until(&at, |seen| seen.now == 1).await;
    stage.ok(&stage.dana, "call", note(&at, "two")).await;
    with(&at, |seen| seen.go = true);
    tending.await.unwrap();
    assert_eq!(text(&stage, &at, "half").await, "half of one");
    assert_eq!(text(&stage, &at, "m").await, "two");

    // And then it is asked again, and starts from what is there now.
    stage.wait(60_000);
    stage.tree.tend_once().await.unwrap();
    assert_eq!(text(&stage, &at, "m").await, "two, copied");
    assert_eq!(with(&at, |seen| seen.started), 2);
}

/// The third, for settling: whoever compares a folder with its records has it
/// alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_ends_when_the_node_is_settled() {
    let stage = Stage::new().await;
    let at = stage.make("/", "box", "copied").await;
    ask(&stage, &stage.dana, &at, "copy", false).await;
    let tending = tend(&stage);
    until(&at, |seen| seen.now == 1).await;
    let push = Ask {
        method: "PUT".into(),
        path: "a".into(),
        query: String::new(),
        headers: vec![],
        body: Body::empty(),
    };
    let node: Target = at.parse().unwrap();
    let mut answer = stage.tree.answer(&stage.dana, &node, push).await.unwrap();
    let mut end = Vec::new();
    answer.body.from.read_to_end(&mut end).await.unwrap();
    let seen = with(&at, |seen| seen.clone());
    assert_eq!((seen.now, seen.while_settling), (0, 0), "{seen:?}");
    tending.await.unwrap();
    assert_eq!(text(&stage, &at, "half").await, "", "it saved nothing");

    // That was no mistake of the runner, so it goes on soon.
    with(&at, |seen| seen.go = true);
    stage.wait(1500);
    stage.tree.tend_once().await.unwrap();
    assert_eq!(text(&stage, &at, "m").await, ", copied");
    assert_eq!(stage.trouble.lock().unwrap().as_slice(), [""; 0]);
}

/// And for the trash, however something gets there.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_ends_when_its_node_goes_to_the_trash() {
    let stage = Stage::new().await;
    for way in ["itself", "its folder", "undo"] {
        let folder = stage.make("/", &format!("in {way}"), "folder").await;
        let new = json!({ "in": folder, "name": "box", "kind": "copied" });
        let at = stage.ok(&stage.dana, "create", new).await["entry"]["ref"].clone();
        let at = at.as_str().unwrap();
        let history = json!({ "ref": at });
        let history = stage.ok(&stage.dana, "history", history).await;
        let made = history["items"].as_array().unwrap().last().unwrap()["change"].clone();
        // This changes nothing, so the undo still finds a box nobody worked on.
        ask(&stage, &stage.dana, at, "copy", false).await;
        let tending = tend(&stage);
        until(at, |seen| seen.now == 1).await;
        let (id, input) = match way {
            "itself" => ("trash", json!({ "ref": at })),
            "its folder" => ("trash", json!({ "ref": folder })),
            _ => ("undo", json!({ "changes": [made] })),
        };
        let done = stage.ok(&stage.dana, id, input).await;
        if way == "undo" && done["skipped"] != json!([]) {
            panic!("it is still there: {done}");
        }
        assert_eq!(with(at, |seen| seen.now), 0, "{way}: it went on");
        with(at, |seen| seen.go = true);
        tending.await.unwrap();
        // It rests there, and goes on when somebody takes it out again.
        stage.wait(60_000);
        stage.tree.tend_once().await.unwrap();
        assert_eq!(
            with(at, |seen| seen.started),
            1,
            "{way}: it ran in the trash"
        );
        let back = if way == "its folder" { &folder } else { at };
        stage
            .ok(&stage.dana, "restore", json!({ "ref": back }))
            .await;
        stage.wait(60 * 60_000);
        stage.tree.tend_once().await.unwrap();
        assert_eq!(text(&stage, at, "m").await, ", copied", "{way}");
    }
}
