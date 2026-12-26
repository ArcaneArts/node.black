//! Folders that are on another server.

use crate::shed::Shed;
use crate::stage::Stage;
use nbk_core::{Accounts, Bytes, Caller, Core, Error, Event, op};
use nbk_driver::{Level, Value, json};
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// An organization with one connected folder, `/shed`.
struct Yard {
    stage: Stage,
    shed: Shed,
}

const FILES: &[(&str, &str)] = &[
    ("notes.txt", "one two three"),
    ("work/plan.txt", "the plan"),
    ("work/deep/far.txt", "far away"),
    ("private/pay.txt", "salaries"),
];

impl Yard {
    async fn new(name: &str) -> Self {
        Self::with(name, FILES, json!({})).await
    }

    async fn with(name: &str, files: &[(&str, &str)], mut input: Value) -> Self {
        let stage = Stage::new().await;
        let shed = Shed::new(name, files);
        input["shed"] = name.into();
        input["password"] = "hunter22".into();
        let new = json!({ "in": "/", "name": "shed", "kind": "shed", "input": input });
        stage.ok(&stage.dana, "create", new).await;
        Self { stage, shed }
    }

    fn dana(&self) -> &Caller {
        &self.stage.dana
    }

    async fn ok(&self, id: &str, input: Value) -> Value {
        self.stage.ok(self.dana(), id, input).await
    }

    async fn names(&self, at: &str) -> Vec<String> {
        self.stage.names(self.dana(), at).await
    }

    /// Looks at everything over there, some time later.
    async fn look(&self) {
        self.stage.wait(60_000);
        self.stage.tree.look_everywhere().await.unwrap();
    }

    /// Carries over everything that can go, however often it has to be tried.
    async fn carry(&self) {
        for _ in 0..20 {
            self.stage.wait(11 * 60 * 1000);
            if self.stage.tree.carry_everything().await.unwrap() {
                return;
            }
        }
        panic!("something is never carried over: {:?}", self.shed.all());
    }

    /// Tries once.
    async fn try_to_carry(&self) {
        self.stage.wait(11 * 60 * 1000);
        self.stage.tree.carry_everything().await.unwrap();
    }

    async fn text(&self, at: &str) -> String {
        let read = self.ok("read", json!({ "ref": at })).await;
        read["text"].as_str().unwrap_or("(none)").to_owned()
    }

    async fn entry(&self, at: &str) -> Value {
        self.ok("get", json!({ "ref": at })).await
    }

    async fn write(&self, at: &str, text: &str) {
        self.ok("write", json!({ "ref": at, "text": text })).await;
    }

    async fn make(&self, folder: &str, name: &str, text: Option<&str>) -> String {
        let kind = if text.is_some() { None } else { Some("folder") };
        let new = json!({ "in": folder, "name": name, "kind": kind, "text": text });
        let made = self.ok("create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    fn all(&self) -> Vec<String> {
        self.shed.all()
    }
}

async fn all_of(yard: &Yard, at: &str, from: Option<u64>) -> String {
    let read = op::Read {
        r#ref: at.parse().unwrap(),
        rev: None,
        blob: None,
        r#as: None,
        from,
        to: None,
    };
    let (_, mut bytes): (_, Bytes) = yard.stage.tree.open(yard.dana(), read).await.unwrap();
    tokio::task::spawn_blocking(move || {
        let mut out = String::new();
        bytes.read_to_string(&mut out).unwrap();
        out
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_there_is_seen_when_somebody_looks() {
    let yard = Yard::new("looks").await;
    assert_eq!(yard.shed.now().lists, 0);
    assert_eq!(yard.names("/shed").await, ["notes.txt", "private", "work"]);
    // Only this folder was asked for, and nothing was read.
    let asked = |shed: &Shed| {
        let shed = shed.now();
        (shed.lists, shed.reads)
    };
    assert_eq!(asked(&yard.shed), (1, 0));
    let entry = yard.entry("/shed/notes.txt").await;
    assert_eq!(
        (&entry["bytes"], &entry["hash"]),
        (&json!(13), &Value::Null)
    );
    assert_eq!(entry["kind"], "text");
    assert!(entry["away"]["mark"].is_string());
    assert_eq!(entry["away"]["waiting"], false);
    // It takes up nothing here.
    assert_eq!(yard.entry("/shed").await["total"], 0);

    assert_eq!(yard.text("/shed/notes.txt").await, "one two three");
    assert_eq!(all_of(&yard, "/shed/notes.txt", Some(8)).await, "three");
    // Whoever knows the way does not have to look at every folder on it.
    assert_eq!(yard.text("/shed/work/deep/far.txt").await, "far away");
    // Somebody there wrote it anew, and nobody here has looked since.
    yard.stage.wait(1000);
    yard.shed.now().put("notes.txt", "one two three four");
    assert_eq!(yard.text("/shed/notes.txt").await, "one two three four");
    yard.stage.wait(1000);
    yard.shed.now().remove("notes.txt");
    let gone = yard
        .stage
        .run(yard.dana(), "read", json!({ "ref": "/shed/notes.txt" }));
    let gone = gone.await;
    assert!(matches!(gone, Err(Error::NotFound { .. })), "{gone:?}");
    let missing = json!({ "ref": "/shed/work/nothing.txt" });
    let missing = yard.stage.run(yard.dana(), "get", missing).await;
    assert!(
        matches!(missing, Err(Error::NotFound { .. })),
        "{missing:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_people_do_here_happens_there() {
    let yard = Yard::new("does").await;
    yard.names("/shed").await;
    yard.names("/shed/work").await;
    yard.make("/shed", "new", None).await;
    let file = yard.make("/shed/new", "first.txt", Some("hello")).await;
    yard.write("/shed/notes.txt", "four").await;
    assert_eq!(yard.entry(&file).await["away"]["waiting"], true);
    yard.carry().await;
    assert_eq!(
        yard.all(),
        [
            "new/",
            "new/first.txt: hello",
            "notes.txt: four",
            "private/",
            "private/pay.txt: salaries",
            "work/",
            "work/deep/",
            "work/deep/far.txt: far away",
            "work/plan.txt: the plan",
        ]
    );
    let entry = yard.entry(&file).await;
    assert_eq!(entry["away"]["waiting"], false);
    // It was read here, so its hash is a real one.
    assert!(entry["hash"].is_string() && entry["away"]["mark"].is_null());

    // Renamed, moved, with a folder and by itself.
    yard.ok(
        "move",
        json!({ "ref": file, "name": "second.txt", "to": "/shed/work" }),
    )
    .await;
    yard.ok("move", json!({ "ref": "/shed/work", "name": "job" }))
        .await;
    yard.ok("trash", json!({ "ref": "/shed/new" })).await;
    yard.carry().await;
    assert_eq!(
        yard.all(),
        [
            "job/",
            "job/deep/",
            "job/deep/far.txt: far away",
            "job/plan.txt: the plan",
            "job/second.txt: hello",
            "notes.txt: four",
            "private/",
            "private/pay.txt: salaries",
        ]
    );
    // Looking again finds nothing new, and every node is the one it was.
    let before = yard.ok("changes", json!({})).await["last"].clone();
    yard.look().await;
    let news = yard.ok("changes", json!({ "after": before })).await;
    let mine: Vec<_> = news["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| &it["name"])
        .collect();
    let mut mine = mine;
    mine.sort_by_key(|name| name.to_string());
    // Only the folder nobody had opened so far.
    assert_eq!(
        mine,
        ["far.txt", "pay.txt"]
            .map(Value::from)
            .iter()
            .collect::<Vec<_>>()
            .as_slice(),
        "{news}"
    );
    assert_eq!(yard.entry(&file).await["name"], "second.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_others_do_there_shows_up_here() {
    let yard = Yard::new("others").await;
    yard.look().await;
    let plan = yard.entry("/shed/work/plan.txt").await["ref"].clone();
    yard.ok("comment", json!({ "ref": plan, "text": "Is this final?" }))
        .await;
    {
        let mut shed = yard.shed.now();
        shed.put("notes.txt", "changed there");
        shed.put("work/extra.txt", "more");
        shed.rename("work/plan.txt", "work/final plan.txt");
        shed.remove("private");
    }
    yard.look().await;
    assert_eq!(yard.text("/shed/notes.txt").await, "changed there");
    assert_eq!(yard.names("/shed").await, ["notes.txt", "work"]);
    assert_eq!(
        yard.names("/shed/work").await,
        ["deep", "extra.txt", "final plan.txt"]
    );
    // The same thing with another name, and what was said about it.
    let now = yard.entry("/shed/work/final plan.txt").await;
    assert_eq!(now["ref"], plan);
    let said = yard.ok("comments", json!({ "ref": plan })).await;
    assert_eq!(said["items"].as_array().unwrap().len(), 1);

    // It is back, and so is everything about it.
    let private = yard.ok("list_trash", json!({})).await["items"][0]["ref"].clone();
    yard.shed.now().put("private/pay.txt", "salaries");
    yard.look().await;
    assert_eq!(yard.entry("/shed/private").await["ref"], private);
    assert_eq!(yard.text("/shed/private/pay.txt").await, "salaries");
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_writes_over_what_they_have_not_seen() {
    let yard = Yard::new("both").await;
    yard.look().await;
    // Somebody there is faster, right before ours arrives.
    yard.write("/shed/notes.txt", "from here").await;
    yard.shed.now().before = Some(Box::new(|shed| shed.put("notes.txt", "from there")));
    yard.carry().await;
    let all = yard.all();
    assert!(all.contains(&"notes.txt: from there".into()), "{all:?}");
    assert!(
        all.contains(&"notes (from Dana).txt: from here".into()),
        "{all:?}"
    );
    assert_eq!(yard.text("/shed/notes.txt").await, "from there");
    assert_eq!(yard.text("/shed/notes (from Dana).txt").await, "from here");

    // Long before, and nobody has looked since.
    yard.shed.now().put("work/plan.txt", "their plan");
    yard.write("/shed/work/plan.txt", "our plan").await;
    yard.carry().await;
    assert_eq!(yard.text("/shed/work/plan.txt").await, "their plan");
    assert_eq!(
        yard.text("/shed/work/plan (from Dana).txt").await,
        "our plan"
    );

    // A new file on both sides with one name.
    yard.shed.now().put("same.txt", "theirs");
    yard.make("/shed", "same.txt", Some("ours")).await;
    yard.carry().await;
    yard.look().await;
    assert_eq!(yard.text("/shed/same.txt").await, "theirs");
    assert_eq!(yard.text("/shed/same (from Dana).txt").await, "ours");

    // They remove it, and we still work on it.
    yard.write("/shed/private/pay.txt", "more").await;
    yard.shed.now().remove("private");
    yard.look().await;
    yard.carry().await;
    assert!(
        yard.all().contains(&"private/pay.txt: more".into()),
        "{:?}",
        yard.all()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_that_gets_lost_does_nothing_twice() {
    let yard = Yard::new("lost").await;
    yard.look().await;
    yard.make("/shed", "new", None).await;
    yard.make("/shed/new", "a.txt", Some("a")).await;
    yard.write("/shed/notes.txt", "again").await;
    yard.ok("move", json!({ "ref": "/shed/work", "name": "job" }))
        .await;
    yard.ok("trash", json!({ "ref": "/shed/private/pay.txt" }))
        .await;
    yard.shed.now().loses = 12;
    yard.carry().await;
    yard.look().await;
    assert_eq!(
        yard.all(),
        [
            "job/",
            "job/deep/",
            "job/deep/far.txt: far away",
            "job/plan.txt: the plan",
            "new/",
            "new/a.txt: a",
            "notes.txt: again",
            "private/",
        ]
    );
    assert_eq!(
        yard.names("/shed").await,
        ["job", "new", "notes.txt", "private"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_is_gone_holds_up_nobody() {
    let yard = Yard::new("gone").await;
    yard.names("/shed").await;
    yard.shed.now().down = true;
    // What is known is there, and what is changed waits.
    yard.write("/shed/notes.txt", "offline").await;
    yard.try_to_carry().await;
    assert_eq!(yard.names("/shed").await, ["notes.txt", "private", "work"]);
    assert_eq!(yard.text("/shed/notes.txt").await, "offline");
    let entry = yard.entry("/shed/notes.txt").await;
    assert_eq!(entry["away"]["waiting"], true);
    // Which server it is, is not for everybody.
    let why = entry["away"]["trouble"].as_str().unwrap().to_owned();
    assert!(!why.contains("secret"), "{why}");
    let never = yard
        .stage
        .run(yard.dana(), "list", json!({ "ref": "/shed/work" }))
        .await;
    let never = never.unwrap_err();
    assert!(matches!(never, Error::Unavailable { .. }), "{never}");
    assert!(!never.to_string().contains("secret"), "{never}");
    let status = yard.ok("get_status", json!({ "ref": "/shed" })).await;
    assert!(status.to_string().contains("shed.secret"), "{status}");
    let count = |status: &Value, id: &str| {
        let mut all = status["stats"].as_array().unwrap().iter();
        all.find(|stat| stat["id"] == id).unwrap()["count"].clone()
    };
    assert_eq!(count(&status, "waiting"), 1);
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let theirs = yard
        .stage
        .ok(&sam, "get_status", json!({ "ref": "/shed" }))
        .await;
    let theirs = theirs["health"].to_string();
    assert!(
        theirs.contains("not answering") && !theirs.contains("secret"),
        "{theirs}"
    );

    yard.shed.now().down = false;
    yard.carry().await;
    assert!(yard.all().contains(&"notes.txt: offline".into()));
    let status = yard.ok("get_status", json!({ "ref": "/shed" })).await;
    assert_eq!(
        (count(&status, "waiting"), count(&status, "copies")),
        (json!(0), json!(13))
    );
    assert!(yard.entry("/shed/notes.txt").await["away"]["trouble"].is_null());
}

/// Nobody gets in until an Admin types the new password. Nothing is lost until then,
/// and only Admins hear which server it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_password_stops_everything_and_loses_nothing() {
    let yard = Yard::new("locked").await;
    yard.names("/shed").await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    yard.shed.now().locked = true;
    yard.write("/shed/notes.txt", "meanwhile").await;
    for _ in 0..5 {
        yard.try_to_carry().await;
    }
    let status = async |who: &Caller| {
        let status = yard.stage.ok(who, "get_status", json!({ "ref": "/shed" }));
        status.await["health"].to_string()
    };
    let why = status(yard.dana()).await;
    assert!(why.contains("this password"), "{why}");
    assert!(status(&sam).await.contains("not answering"));
    let never = json!({ "ref": "/shed/work" });
    let never = yard.stage.run(&sam, "list", never).await.unwrap_err();
    assert!(matches!(never, Error::Unavailable { .. }), "{never}");
    assert!(!never.to_string().contains("secret"), "{never}");
    let entry = yard.entry("/shed/notes.txt").await;
    assert_eq!(entry["away"]["waiting"], true, "{entry}");
    assert_eq!(yard.names("/shed").await, ["notes.txt", "private", "work"]);
    // The old password is not good enough to be saved again.
    let own = json!({ "ref": "/shed", "own": { "shed": "locked" } });
    let set = async || {
        yard.stage
            .run(yard.dana(), "set_settings", own.clone())
            .await
    };
    assert!(set().await.is_err());

    yard.shed.now().locked = false;
    set().await.unwrap();
    assert!(!status(yard.dana()).await.contains("this password"));
    yard.carry().await;
    assert!(yard.all().contains(&"notes.txt: meanwhile".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_hangs_holds_up_nobody() {
    let yard = Yard::new("hangs").await;
    yard.names("/shed").await;
    yard.make("/", "here", None).await;
    yard.shed.now().hangs = true;
    let asked = |at: &'static str| {
        let (tree, dana) = (yard.stage.tree.clone(), yard.dana().clone());
        tokio::spawn(async move {
            let op = nbk_core::Op::parse("list", json!({ "ref": at })).unwrap();
            tree.run(&dana, op.into()).await
        })
    };
    let stuck: Vec<_> = (0..40).map(|_| asked("/shed/work")).collect();
    let start = Instant::now();
    for n in 0..20 {
        yard.make("/here", &format!("{n}.txt"), Some("x")).await;
        yard.names("/shed").await;
    }
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    // They stand in one line, and none of them waits for each one before it.
    for one in stuck {
        let never = one.await.unwrap();
        assert!(matches!(never, Err(Error::Unavailable { .. })), "{never:?}");
    }
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    yard.shed.now().hangs = false;
    assert_eq!(yard.names("/shed/work").await, ["deep", "plan.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_files_and_folders_go_in() {
    let yard = Yard::new("only").await;
    yard.names("/shed").await;
    let refused = |answer: Result<Value, Error>| {
        let e = answer.unwrap_err().to_string();
        assert!(e.contains("another server") || e.contains("by hand"), "{e}");
    };
    let run = async |id: &str, input: Value| yard.stage.run(yard.dana(), id, input).await;
    for kind in ["list", "grid", "shed", "person"] {
        let input = json!({ "shed": "only" });
        let new = json!({ "in": "/shed", "name": "x", "kind": kind, "input": input });
        refused(run("create", new).await);
    }
    refused(run("link", json!({ "to": "/avatars", "in": "/shed" })).await);
    yard.make("/", "box", None).await;
    yard.stage.make("/box", "things", "list").await;
    refused(run("move", json!({ "ref": "/box/things", "to": "/shed" })).await);
    refused(run("move", json!({ "ref": "/box", "to": "/shed" })).await);
    // Nor by way of the trash.
    yard.ok("trash", json!({ "ref": "/box/things" })).await;
    let gone = yard.ok("list_trash", json!({})).await["items"][0]["ref"].clone();
    refused(run("restore", json!({ "ref": gone, "to": "/shed" })).await);
    yard.carry().await;
    assert_eq!(yard.all().len(), 7);
}

#[tokio::test(flavor = "multi_thread")]
async fn things_go_in_and_out_with_all_that_is_in_them() {
    let yard = Yard::new("moves").await;
    yard.make("/", "trip", None).await;
    yard.make("/trip", "photos", None).await;
    let photo = yard.make("/trip/photos", "sea.txt", Some("blue")).await;
    yard.make("/trip", "list.txt", Some("towel")).await;
    yard.ok("move", json!({ "ref": "/trip", "to": "/shed" }))
        .await;
    // It can be read all the time.
    assert_eq!(yard.text(&photo).await, "blue");
    yard.carry().await;
    let all = yard.all();
    assert!(all.contains(&"trip/photos/sea.txt: blue".into()), "{all:?}");
    assert!(all.contains(&"trip/list.txt: towel".into()), "{all:?}");

    // Nobody has ever looked into this one.
    yard.names("/shed").await;
    yard.ok("move", json!({ "ref": "/shed/work", "to": "/" }))
        .await;
    yard.ok("move", json!({ "ref": photo, "to": "/" })).await;
    yard.carry().await;
    assert_eq!(yard.text("/work/deep/far.txt").await, "far away");
    assert_eq!(yard.text("/work/plan.txt").await, "the plan");
    assert_eq!(yard.text("/sea.txt").await, "blue");
    assert_eq!(
        yard.all(),
        [
            "notes.txt: one two three",
            "private/",
            "private/pay.txt: salaries",
            "trip/",
            "trip/list.txt: towel",
            "trip/photos/",
        ]
    );
    // It is an ordinary file now, with a hash and a size that counts.
    let plan = yard.entry("/work/plan.txt").await;
    assert!(plan["hash"].is_string() && plan["away"].is_null() && plan["total"] == 8);
    // And from one server to another.
    let other = Shed::new("moves 2", &[]);
    let input = json!({ "shed": "moves 2" });
    let new = json!({ "in": "/", "name": "other", "kind": "shed", "input": input });
    yard.ok("create", new).await;
    yard.ok("move", json!({ "ref": "/shed/trip", "to": "/other" }))
        .await;
    yard.carry().await;
    assert_eq!(
        other.all(),
        ["trip/", "trip/list.txt: towel", "trip/photos/"]
    );
    assert_eq!(yard.all().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_was_done_can_be_taken_back() {
    let yard = Yard::new("undo").await;
    yard.look().await;
    let undo = async |request: &str| {
        let undone = yard.ok("undo", json!({ "requests": [request] })).await;
        assert_eq!(undone["skipped"], json!([]), "{undone}");
        yard.carry().await;
    };
    let asked = async |request: &str, id: &str, input: Value| {
        let op = nbk_core::Op::parse(id, input).unwrap();
        let request = nbk_core::Request {
            op,
            id: Some(request.into()),
        };
        yard.stage.tree.run(yard.dana(), request).await.unwrap();
        yard.carry().await;
    };
    let before = yard.all();
    asked(
        "r1",
        "write",
        json!({ "ref": "/shed/notes.txt", "text": "other" }),
    )
    .await;
    assert!(yard.all().contains(&"notes.txt: other".into()));
    undo("r1").await;
    assert_eq!(yard.all(), before);
    asked("r2", "trash", json!({ "ref": "/shed/work" })).await;
    assert_eq!(yard.all().len(), 3);
    undo("r2").await;
    assert_eq!(yard.all(), before);
    asked(
        "r3",
        "move",
        json!({ "ref": "/shed/work", "to": "/shed/private" }),
    )
    .await;
    undo("r3").await;
    assert_eq!(yard.all(), before);
    // The version from before is still in the history.
    let history = yard
        .ok("history", json!({ "ref": "/shed/notes.txt" }))
        .await;
    assert!(history["items"].as_array().unwrap().len() >= 3, "{history}");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_too_large_to_keep_says_so_before() {
    let files = [
        ("big.txt", "x".repeat(3 << 20)),
        ("f/big.txt", "y".repeat(3 << 20)),
    ];
    let files = files.each_ref().map(|(at, text)| (*at, text.as_str()));
    let yard = Yard::with("large", &files, json!({ "keep": 2 })).await;
    yard.names("/shed").await;
    assert_eq!(
        yard.entry("/shed/big.txt").await["away"]["no_way_back"],
        true
    );
    let run =
        async |id: &str, at: &str| yard.stage.run(yard.dana(), id, json!({ "ref": at })).await;
    let refused = run("trash", "/shed/big.txt").await.unwrap_err();
    assert!(refused.to_string().contains("2 MB"), "{refused}");
    // Of a folder nobody knows it, until somebody has looked. Then it comes back,
    // and whoever did it hears why.
    run("trash", "/shed/f").await.unwrap();
    yard.carry().await;
    assert_eq!(yard.all().len(), 3);
    assert_eq!(yard.names("/shed").await, ["big.txt", "f"]);
    let told = yard.ok("notices", json!({})).await;
    assert!(
        told.to_string().contains("larger than what is kept"),
        "{told}"
    );
    // For good it goes at once, for an Admin.
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let no = yard
        .stage
        .run(&sam, "delete", json!({ "ref": "/shed/f" }))
        .await;
    assert!(
        matches!(
            no,
            Err(Error::NoAccess {
                needs: Level::Admin
            })
        ),
        "{no:?}"
    );
    run("delete", "/shed/f").await.unwrap();
    run("delete", "/shed/big.txt").await.unwrap();
    yard.carry().await;
    assert_eq!(yard.all(), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_keeps_versions_needs_no_copies() {
    let yard = Yard::with("versions", &[], json!({ "keep": 0 })).await;
    yard.shed.now().keeps = Some(Default::default());
    yard.shed.now().put("a.txt", "first");
    yard.look().await;
    assert_eq!(
        yard.entry("/shed/a.txt").await["away"]["no_way_back"],
        false
    );
    yard.write("/shed/a.txt", "second").await;
    yard.carry().await;
    let versions = yard.ok("history", json!({ "ref": "/shed/a.txt" })).await;
    let first = versions.to_string();
    assert!(first.contains("made"), "{first}");
    yard.ok("trash", json!({ "ref": "/shed/a.txt" })).await;
    yard.carry().await;
    assert_eq!(yard.all(), Vec::<String>::new());
    let gone = yard.ok("list_trash", json!({})).await["items"][0]["ref"].clone();
    yard.ok("restore", json!({ "ref": gone })).await;
    yard.carry().await;
    assert_eq!(yard.all(), ["a.txt: second"]);
}

/// Letting go of the connection is not removing what is over there.
#[tokio::test(flavor = "multi_thread")]
async fn letting_go_removes_nothing() {
    let yard = Yard::new("letting go").await;
    yard.look().await;
    let before = yard.all();
    yard.ok("trash", json!({ "ref": "/shed" })).await;
    yard.try_to_carry().await;
    let shed = yard.ok("list_trash", json!({})).await["items"][0]["ref"].clone();
    yard.ok("delete", json!({ "ref": shed })).await;
    yard.try_to_carry().await;
    assert_eq!(yard.all(), before);

    // Neither is deleting a folder that has it in it.
    yard.make("/", "outer", None).await;
    let input = json!({ "shed": "letting go" });
    let new = json!({ "in": "/outer", "name": "in", "kind": "shed", "input": input });
    yard.ok("create", new).await;
    yard.look().await;
    let outer = yard.entry("/outer").await["ref"].clone();
    yard.ok("trash", json!({ "ref": outer })).await;
    yard.ok("delete", json!({ "ref": outer })).await;
    yard.try_to_carry().await;
    assert_eq!(yard.all(), before);
}

/// A folder that is empty all of a sudden because its disk is not there.
#[tokio::test(flavor = "multi_thread")]
async fn what_people_said_survives_a_disk_that_was_away() {
    let yard = Yard::new("disk").await;
    yard.look().await;
    let plan = yard.entry("/shed/work/plan.txt").await["ref"].clone();
    yard.ok("comment", json!({ "ref": plan, "text": "Good" }))
        .await;
    let all: Vec<_> = {
        let mut shed = yard.shed.now();
        ["notes.txt", "work", "private"]
            .iter()
            .for_each(|it| shed.remove(it));
        FILES.to_vec()
    };
    yard.look().await;
    assert_eq!(yard.names("/shed").await, Vec::<String>::new());
    for (at, text) in all {
        yard.shed.now().put(at, text);
    }
    yard.look().await;
    yard.look().await;
    assert_eq!(yard.entry("/shed/work/plan.txt").await["ref"], plan);
    assert_eq!(yard.text("/shed/work/plan.txt").await, "the plan");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_limited_folder_in_it_is_not_there_for_others() {
    let yard = Yard::with("limited", FILES, json!({ "inside": true })).await;
    yard.look().await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let private = yard.entry("/shed/private").await["ref"].clone();
    let pay = yard.entry("/shed/private/pay.txt").await["ref"].clone();
    yard.ok("limit", json!({ "ref": private, "on": true }))
        .await;
    let sees = async |what: &str| {
        for at in [
            "/shed/private",
            "/shed/private/pay.txt",
            "/shed/private/other.txt",
        ] {
            for id in ["get", "list", "read", "history", "comments", "trash"] {
                let answer = yard.stage.run(&sam, id, json!({ "ref": at })).await;
                let no = matches!(answer, Err(Error::NoAccess { .. }));
                assert!(no, "{what}: {id} {at}: {answer:?}");
            }
        }
        for at in [&private, &pay] {
            for id in ["get", "read", "history", "delete", "restore"] {
                let answer = yard.stage.run(&sam, id, json!({ "ref": at })).await;
                let no = matches!(answer, Err(Error::NoAccess { .. } | Error::NotFound { .. }));
                assert!(no, "{what}: {id} {at}: {answer:?}");
            }
        }
        for (id, input) in [
            ("changes", json!({ "after": 0 })),
            ("activity", json!({})),
            ("list_trash", json!({})),
            ("notices", json!({})),
            ("find", json!({ "kind": "text" })),
        ] {
            let answer = yard.stage.ok(&sam, id, input).await.to_string();
            assert!(!answer.contains("pay.txt"), "{what}: {id}: {answer}");
        }
    };
    sees("limited").await;
    assert!(
        yard.stage
            .names(&sam, "/shed")
            .await
            .contains(&"private (closed)".into())
    );

    // Somebody renames it over there. It must not open because of that.
    yard.shed.now().rename("private", "personal");
    yard.look().await;
    assert_eq!(
        yard.entry(private.as_str().unwrap()).await["name"],
        "personal"
    );
    assert!(
        yard.stage
            .names(&sam, "/shed")
            .await
            .contains(&"personal (closed)".into())
    );
    assert_eq!(yard.text("/shed/personal/pay.txt").await, "salaries");
    // Or puts it into another folder, which is looked into first.
    yard.shed.now().rename("personal", "work/deep/hidden");
    yard.stage.wait(60_000);
    yard.names("/shed/work/deep").await;
    yard.look().await;
    yard.look().await;
    let inside = yard.stage.names(&sam, "/shed/work/deep").await;
    assert_eq!(inside, ["far.txt", "hidden (closed)"]);
    // It goes and comes back, and is as closed as before.
    yard.shed.now().remove("work/deep/hidden");
    yard.look().await;
    yard.shed.now().put("work/deep/hidden/pay.txt", "salaries");
    yard.look().await;
    let inside = yard.stage.names(&sam, "/shed/work/deep").await;
    assert_eq!(inside, ["far.txt", "hidden (closed)"]);
}

/// The folder around a limited one is taken apart over there, and the limited one is
/// somewhere else after that.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_folder_stays_closed_if_the_one_around_it_goes() {
    let files = [
        ("box/one.txt", "one"),
        ("box/two.txt", "two"),
        ("box/private/pay.txt", "salaries"),
        ("work/plan.txt", "the plan"),
    ];
    let yard = Yard::with("around", &files, json!({ "inside": true })).await;
    yard.look().await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let private = yard.entry("/shed/box/private").await["ref"].clone();
    yard.ok("limit", json!({ "ref": private, "on": true }))
        .await;
    yard.shed.now().rename("box/private", "work/hidden");
    ["box/one.txt", "box/two.txt", "box"]
        .iter()
        .for_each(|it| yard.shed.now().remove(it));
    // First where it was. So it is in the trash, but only with the folder around it.
    yard.stage.wait(60_000);
    let began = Instant::now();
    while yard.names("/shed").await.contains(&"box".into()) {
        assert!(began.elapsed() < Duration::from_secs(20), "nobody looks");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for _ in 0..3 {
        let names = yard.stage.names(&sam, "/shed/work").await;
        assert!(!names.contains(&"hidden".into()), "{names:?}");
        yard.look().await;
    }
    let names = yard.stage.names(&sam, "/shed/work").await;
    assert_eq!(names, ["hidden (closed)", "plan.txt"]);
    assert_eq!(yard.text("/shed/work/hidden/pay.txt").await, "salaries");
    assert_eq!(yard.entry("/shed/work/hidden").await["ref"], private);
}

/// It goes to another folder over there. One look has just seen that it is not in its
/// old place any more, and the other one throws it away here before the first one gets
/// to it.
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_folder_is_not_open_between_two_looks() {
    let files = [("one/a.txt", "a"), ("one/private/pay.txt", "salaries")];
    let yard = Arc::new(Yard::with("moment", &files, json!({ "inside": true })).await);
    yard.look().await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let private = yard.entry("/shed/one/private").await["ref"].clone();
    yard.ok("limit", json!({ "ref": private, "on": true }))
        .await;
    let until = async |yard: &Yard, at: &str, all: &[&str]| {
        let began = Instant::now();
        while yard.names(at).await != all {
            assert!(began.elapsed() < Duration::from_secs(20), "never {all:?}");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    yard.shed.now().put("two/b.txt", "b");
    yard.shed.now().rename("one/private", "two/private");
    yard.stage.wait(60_000);
    until(&yard, "/shed", &["one", "two"]).await;
    // Nobody has looked into the new one, so whoever opens it waits, and the old one is
    // looked into at the same time with nobody waiting.
    let kept = yard.stage.hooks.before_kept.clone();
    let (then, other) = (kept.clone(), yard.clone());
    let run = tokio::runtime::Handle::current();
    let on_look = move || {
        then.set(move || run.block_on(until(&other, "/shed/one", &["a.txt"])));
    };
    yard.shed.now().on_look = Some(("one/private".into(), Box::new(on_look)));
    // It is there a moment before anybody can look into it.
    let began = Instant::now();
    loop {
        yard.names("/shed/two").await;
        if yard.shed.now().on_look.is_none() {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "nobody asks for it"
        );
    }
    assert!(kept.is_done());
    for _ in 0..3 {
        let names = yard.stage.names(&sam, "/shed/two").await;
        assert!(!names.contains(&"private".into()), "{names:?}");
        yard.look().await;
    }
    // And it is not lost over that.
    let names = yard.stage.names(&sam, "/shed/two").await;
    assert_eq!(names, ["b.txt", "private (closed)"]);
    assert_eq!(yard.entry("/shed/two/private").await["ref"], private);
}

/// An Admin limits a folder while somebody waits for the list of another one, where that
/// folder is by now. When the list was asked for, it was open to everybody.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_is_limited_during_a_look_stays_closed() {
    let files = [("one/a.txt", "a"), ("one/private/pay.txt", "salaries")];
    let yard = Arc::new(Yard::with("during", &files, json!({ "inside": true })).await);
    yard.look().await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let private = yard.entry("/shed/one/private").await["ref"].clone();
    yard.shed.now().put("two/b.txt", "b");
    yard.stage.wait(60_000);
    let began = Instant::now();
    while yard.names("/shed").await != ["one", "two"] {
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "two is never found"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    yard.shed.now().rename("one/private", "two/private");
    let lists = {
        let mut shed = yard.shed.now();
        shed.slow = Duration::from_millis(400);
        shed.lists
    };
    let looks = loop {
        let looks = tokio::spawn({
            let yard = yard.clone();
            async move { yard.names("/shed/two").await }
        });
        while yard.shed.now().lists == lists && !looks.is_finished() {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        if yard.shed.now().lists != lists {
            break looks;
        }
        // Somebody had looked into it a moment ago, so nobody had to ask. Later they do.
        yard.stage.wait(60_000);
    };
    yard.ok("limit", json!({ "ref": private, "on": true }))
        .await;
    yard.shed.now().slow = Duration::ZERO;
    looks.await.unwrap();
    for _ in 0..3 {
        let names = yard.stage.names(&sam, "/shed/two").await;
        assert!(!names.contains(&"private".into()), "{names:?}");
        yard.look().await;
    }
    let names = yard.stage.names(&sam, "/shed/two").await;
    assert_eq!(names, ["b.txt", "private (closed)"]);
    assert_eq!(yard.entry("/shed/two/private").await["ref"], private);
}

/// Somebody has one folder deep inside, and learns nothing of the rest.
#[tokio::test(flavor = "multi_thread")]
async fn one_folder_in_it_can_be_shared_alone() {
    let yard = Yard::new("deep").await;
    yard.look().await;
    let deep = yard.entry("/shed/work/deep").await["ref"].clone();
    let claude = yard.stage.avatar("Claude").await;
    yard.stage
        .share(deep.as_str().unwrap(), "claude", "write")
        .await;
    let entry = yard.stage.ok(&claude, "get", json!({ "ref": deep })).await;
    assert_eq!(entry["above"], json!([]));
    let new = json!({ "in": deep, "name": "mine.txt", "text": "hi" });
    yard.stage.ok(&claude, "create", new).await;
    yard.carry().await;
    assert!(yard.all().contains(&"work/deep/mine.txt: hi".into()));
    for at in ["/shed", "/shed/work", "/shed/notes.txt"] {
        assert_eq!(yard.stage.level(&claude, at).await, None);
    }
    // What the server says goes to them without the way to it.
    yard.shed.now().forbidden = vec!["work/deep/no.txt".into()];
    let new = json!({ "in": deep, "name": "no.txt", "text": "hi" });
    let no = yard.stage.ok(&claude, "create", new).await["entry"]["ref"].clone();
    for _ in 0..4 {
        yard.try_to_carry().await;
    }
    let entry = yard.stage.ok(&claude, "get", json!({ "ref": no })).await;
    assert_eq!(entry["away"]["trouble"], "the server does not allow that");
    let told = yard
        .stage
        .ok(&claude, "notices", json!({ "unseen": true }))
        .await
        .to_string();
    assert!(told.contains("no.txt") && !told.contains("work"), "{told}");
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_but_an_admin_sees_how_it_is_connected() {
    let yard = Yard::new("settings").await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    let settings = yard.ok("get_settings", json!({ "ref": "/shed" })).await;
    assert_eq!(
        settings["own"],
        json!({ "shed": "settings", "seen": "a key" })
    );
    let theirs = yard
        .stage
        .ok(&sam, "get_settings", json!({ "ref": "/shed" }))
        .await;
    assert_eq!(theirs["own"], Value::Null);
    // The password is in no answer, and in none of the files in the open.
    for id in ["get_settings", "describe", "history", "get_status"] {
        let answer = yard.ok(id, json!({ "ref": "/shed" })).await.to_string();
        assert!(!answer.contains("hunter22"), "{id}: {answer}");
    }
    // Other limits, but not another folder.
    let other = json!({ "shed": "settings", "keep": 5 });
    yard.ok("set_settings", json!({ "ref": "/shed", "own": other }))
        .await;
    Shed::new("settings 2", &[]);
    let other = json!({ "ref": "/shed", "own": { "shed": "settings 2" } });
    let refused = yard
        .stage
        .run(yard.dana(), "set_settings", other)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("another folder"), "{refused}");
    // What does not work is not saved.
    let none = json!({ "in": "/", "name": "x", "kind": "shed", "input": { "shed": "nowhere" } });
    let refused = yard
        .stage
        .run(yard.dana(), "create", none)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("no such shed"), "{refused}");
}

#[tokio::test(flavor = "multi_thread")]
async fn names_that_cannot_be_here_keep_their_own_there() {
    let files = [("README", "1"), ("readme", "2"), ("a\nb.txt", "3")];
    let yard = Yard::with("names", &files, json!({})).await;
    assert_eq!(yard.names("/shed").await, ["a_b.txt", "README", "readme 2"]);
    yard.write("/shed/a_b.txt", "33").await;
    yard.write("/shed/readme 2", "22").await;
    yard.carry().await;
    assert_eq!(yard.all(), ["README: 1", "a\nb.txt: 33", "readme: 22"]);
    yard.ok("move", json!({ "ref": "/shed/a_b.txt", "name": "ab.txt" }))
        .await;
    yard.carry().await;
    yard.look().await;
    assert_eq!(yard.names("/shed").await, ["ab.txt", "README", "readme 2"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_folder_comes_page_by_page() {
    let names: Vec<_> = (0..1200).map(|n| format!("many/{n:04}.txt")).collect();
    let files: Vec<_> = names.iter().map(|name| (name.as_str(), "x")).collect();
    let yard = Yard::with("long", &files, json!({})).await;
    yard.shed.now().page = 100;
    // Whoever asks for a few does not wait for all of them.
    let some = json!({ "ref": "/shed/many", "limit": 50 });
    assert_eq!(
        yard.ok("list", some).await["items"]
            .as_array()
            .unwrap()
            .len(),
        50
    );
    let first = yard
        .ok("list", json!({ "ref": "/shed/many", "limit": 1000 }))
        .await;
    assert_eq!(first["items"].as_array().unwrap().len(), 1000);
    let after = json!({ "ref": "/shed/many", "limit": 1000, "after": first["next"] });
    assert_eq!(
        yard.ok("list", after).await["items"]
            .as_array()
            .unwrap()
            .len(),
        200
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn it_goes_on_after_the_program_ended() {
    let mut yard = Yard::new("again").await;
    yard.look().await;
    yard.shed.now().down = true;
    yard.write("/shed/notes.txt", "before the end").await;
    yard.ok("move", json!({ "ref": "/shed/work", "name": "job" }))
        .await;
    yard.try_to_carry().await;
    yard.stage = yard.stage.again();
    yard.shed.now().down = false;
    yard.carry().await;
    let all = yard.all();
    assert!(all.contains(&"notes.txt: before the end".into()), "{all:?}");
    assert!(all.contains(&"job/plan.txt: the plan".into()), "{all:?}");
}

/// Whoever has a link sees what is in the folder, and cannot make us ask the other
/// server for whatever they type. Nor do they learn that something is closed.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_for_anybody_asks_the_other_server_nothing_new() {
    let yard = Yard::new("link").await;
    yard.names("/shed").await;
    yard.ok("limit", json!({ "ref": "/shed/private", "on": true }))
        .await;
    let made = yard.ok("make_link", json!({ "ref": "/shed" })).await;
    let key = made["key"].as_str().unwrap();
    let anybody = yard.stage.tree.open_link(key).await.unwrap();
    assert_eq!(yard.stage.names(&anybody, "/").await, ["notes.txt", "work"]);
    assert_eq!(
        yard.stage.names(&anybody, "/work").await,
        ["deep", "plan.txt"]
    );
    yard.shed.now().put("late.txt", "nobody has seen this");
    let looks = yard.shed.now().looks;
    let get = async |who: &Caller, at: &str| {
        let got = yard.stage.run(who, "get", json!({ "ref": at })).await;
        got.map(|_| ()).map_err(|e| e.to_string().replace(at, "it"))
    };
    let nothing = get(&anybody, "/nothing.txt").await;
    assert!(nothing.is_err());
    for at in ["/late.txt", "/private", "/private/pay.txt", "/work/x.txt"] {
        assert_eq!(get(&anybody, at).await, nothing, "{at}");
    }
    assert_eq!(yard.shed.now().looks, looks);
    // Somebody who works here gets there by its name. With a limited folder in there,
    // the server is asked for its list and not for the name.
    let lists = yard.shed.now().lists;
    assert_eq!(get(yard.dana(), "/shed/late.txt").await, Ok(()));
    assert!(yard.shed.now().lists > lists);
    assert_eq!(get(&anybody, "/late.txt").await, Ok(()));
}

/// A folder that gets another name over there is the same folder, with what people
/// said in it and who may open it. One that only has a little in common is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_gets_another_name_there_stays_the_same() {
    let files = &[
        ("work/plan.txt", "the plan"),
        ("work/list.txt", "one, two"),
        ("work/deep/far.txt", "far away"),
        ("trip/map.txt", "a map"),
        ("trip/list.txt", "three, four"),
    ];
    let yard = Yard::with("other name", files, json!({})).await;
    yard.look().await;
    let work = yard.entry("/shed/work").await["ref"].clone();
    let trip = yard.entry("/shed/trip").await["ref"].clone();
    let lee = yard.stage.person("Lee").await;
    yard.stage.share("/shed/work", "lee", "read").await;
    yard.ok(
        "comment",
        json!({ "ref": "/shed/work/plan.txt", "text": "Is this it?" }),
    )
    .await;
    yard.shed.now().rename("work", "job");
    {
        // This one is thrown away, and another one has one file like it.
        let mut shed = yard.shed.now();
        shed.remove("trip");
        shed.put("travel/list.txt", "three, four");
        shed.put("travel/a.txt", "a");
        shed.put("travel/b.txt", "b");
    }
    yard.look().await;
    yard.look().await;
    assert_eq!(yard.names("/shed").await, ["job", "travel"]);
    assert_eq!(yard.entry("/shed/job").await["ref"], work);
    assert_ne!(yard.entry("/shed/travel").await["ref"], trip);
    let talks = yard
        .ok("comments", json!({ "ref": "/shed/job/plan.txt" }))
        .await;
    assert!(talks.to_string().contains("Is this it?"), "{talks}");
    let level = yard.stage.level(&lee, work.as_str().unwrap()).await;
    assert_eq!(level.as_deref(), Some("read"));
    let gone = yard.ok("list_trash", json!({})).await;
    assert_eq!(gone["items"].as_array().unwrap().len(), 1, "{gone}");
    assert_eq!(gone["items"][0]["ref"], trip);
}

/// A color is ours, and the other server hears nothing of it. It stays with a thing that
/// gets another name over there. And a folder says whether it is empty once somebody has
/// looked into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_color_stays_here_and_with_what_has_it() {
    let yard = Yard::new("colors").await;
    let teal = json!({ "hue": 180, "saturation": 100 });
    yard.names("/shed").await;
    let work = yard.entry("/shed/work").await;
    assert_eq!(work["filled"], Value::Null, "nobody has looked into it");
    yard.look().await;
    assert_eq!(yard.entry("/shed/work").await["filled"], true);
    let before = yard.all();
    for (at, look) in [
        ("/shed", json!({ "color": teal })),
        ("/shed/work", json!({ "color": teal, "emoji": "\u{26f5}" })),
        ("/shed/work/plan.txt", json!({ "color": teal })),
    ] {
        let mut ask = look;
        ask["ref"] = at.into();
        let entry = yard.ok("customize", ask).await;
        assert_eq!(entry["look"]["color"], teal, "{at}");
        assert_eq!(entry["away"]["waiting"], false, "{at}");
    }
    yard.carry().await;
    assert_eq!(yard.all(), before);
    assert_eq!(yard.text("/shed/work/plan.txt").await, "the plan");
    yard.shed.now().rename("work", "job");
    yard.look().await;
    yard.look().await;
    let job = yard.entry("/shed/job").await;
    assert_eq!(
        (&job["ref"], &job["look"]["emoji"]),
        (&work["ref"], &json!("\u{26f5}"))
    );
    let plan = yard.entry("/shed/job/plan.txt").await;
    assert_eq!(plan["look"]["color"], teal);
}

/// What was deleted, thrown away or renamed here is still over there for a moment, and
/// a page that has it open asks for it by its old path. That brings nothing back.
#[tokio::test(flavor = "multi_thread")]
async fn asking_for_the_old_path_brings_nothing_back() {
    let files = &[("a.txt", "a"), ("b.txt", "bb"), ("c.txt", "ccc")];
    let yard = Yard::with("old path", files, json!({})).await;
    yard.names("/shed").await;
    yard.ok("trash", json!({ "ref": "/shed/a.txt" })).await;
    yard.ok("move", json!({ "ref": "/shed/b.txt", "name": "d.txt" }))
        .await;
    yard.ok("delete", json!({ "ref": "/shed/c.txt" })).await;
    let ask = async || {
        for at in ["/shed/a.txt", "/shed/b.txt", "/shed/c.txt"] {
            let got = yard
                .stage
                .run(yard.dana(), "get", json!({ "ref": at }))
                .await;
            assert!(matches!(got, Err(Error::NotFound { .. })), "{at}: {got:?}");
        }
        assert_eq!(yard.names("/shed").await, ["d.txt"]);
    };
    ask().await;
    yard.look().await;
    ask().await;
    yard.carry().await;
    ask().await;
    yard.look().await;
    ask().await;
    assert_eq!(yard.all(), ["d.txt: bb"]);
    let gone = yard.ok("list_trash", json!({})).await;
    assert_eq!(gone["items"].as_array().unwrap().len(), 1, "{gone}");
}

/// The same if the answer was on its way while we took the file away.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_answer_brings_nothing_back() {
    let yard = Yard::with("old answer", &[("a.txt", "a")], json!({})).await;
    yard.names("/shed").await;
    // Nobody knows of this one, and somebody asks for it by its name.
    yard.shed.now().put("b.txt", "bb");
    yard.shed.now().slow = Duration::from_millis(600);
    let looks = yard.shed.now().looks;
    let (tree, dana) = (yard.stage.tree.clone(), yard.dana().clone());
    let asks = tokio::spawn(async move {
        let get = nbk_core::Op::parse("get", json!({ "ref": "/shed/b.txt" })).unwrap();
        tree.run(&dana, get.into()).await
    });
    while yard.shed.now().looks == looks {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Somebody else finds it sooner, and deletes it for good.
    yard.shed.now().slow = Duration::ZERO;
    yard.look().await;
    yard.ok("delete", json!({ "ref": "/shed/b.txt" })).await;
    yard.carry().await;
    yard.look().await;
    assert!(!asks.is_finished(), "the answer came too soon to try this");
    let got = asks.await.unwrap();
    assert!(matches!(got, Err(Error::NotFound { .. })), "{got:?}");
    assert_eq!(yard.names("/shed").await, ["a.txt"]);
}

/// Whoever has the folder open hears that the server is gone, and that it is back.
#[tokio::test(flavor = "multi_thread")]
async fn everybody_hears_when_the_server_goes_and_comes_back() {
    let yard = Yard::new("hears").await;
    yard.names("/shed").await;
    let sam = yard.stage.person("Sam").await;
    let watch = async |who: &Caller| {
        let all = op::Watch {
            on: vec![],
            after: None,
        };
        yard.stage.tree.watch(who, all).await.unwrap()
    };
    yard.ok("limit", json!({ "ref": "/shed", "on": true }))
        .await;
    let (mut danas, mut sams) = (watch(yard.dana()).await, watch(&sam).await);
    let heard = async |events: &mut Box<dyn nbk_core::Events>| {
        let away = async {
            loop {
                if matches!(events.next().await, Some(Event::Away { .. })) {
                    return;
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(2), away).await
    };
    yard.shed.now().down = true;
    yard.look().await;
    yard.look().await;
    heard(&mut danas).await.unwrap();
    // Once is enough.
    heard(&mut danas).await.unwrap_err();
    yard.shed.now().down = false;
    yard.look().await;
    heard(&mut danas).await.unwrap();
    heard(&mut sams).await.unwrap_err();
}

/// A file that the server did not want says so in the list of whoever has the folder
/// open. Once it did arrive, they hear that as well.
#[tokio::test(flavor = "multi_thread")]
async fn everybody_hears_when_a_refused_file_arrived() {
    let yard = Yard::new("arrives").await;
    yard.names("/shed").await;
    yard.shed.now().forbidden = vec!["late.txt".into()];
    let new = json!({ "in": "/shed", "name": "late.txt", "text": "hi" });
    yard.ok("create", new).await;
    yard.try_to_carry().await;
    let entry = yard.entry("/shed/late.txt").await;
    assert!(entry["away"]["trouble"].is_string(), "{entry}");
    let all = op::Watch {
        on: vec![],
        after: None,
    };
    let watching = yard.stage.tree.watch(yard.dana(), all).await;
    let mut events = watching.unwrap();
    yard.shed.now().forbidden = vec![];
    yard.carry().await;
    let entry = yard.entry("/shed/late.txt").await;
    assert_eq!(entry["away"]["waiting"], false, "{entry}");
    let away = async { while !matches!(events.next().await, Some(Event::Away { .. })) {} };
    let heard = tokio::time::timeout(Duration::from_secs(2), away).await;
    heard.expect("nobody said that it arrived");
}

/// Windows takes `private.` for `private`, and says so to whoever asks. Then there
/// would be a second way into a limited folder that nobody has limited.
#[tokio::test(flavor = "multi_thread")]
async fn another_name_for_a_limited_folder_leads_nowhere() {
    let yard = Yard::new("also").await;
    yard.look().await;
    let sam = yard.stage.person("Sam").await;
    yard.stage.share("/shed", "sam", "write").await;
    yard.ok("limit", json!({ "ref": "/shed/private", "on": true }))
        .await;
    let others = ["private.", "PRIVAT~1", "work\\..\\private"];
    for name in others {
        yard.shed.now().also.insert(name.into(), "private".into());
    }
    let sees = async |at: &str| {
        let mut said = String::new();
        for id in ["get", "list", "read"] {
            let answer = yard.stage.run(&sam, id, json!({ "ref": at })).await;
            said += &format!("{answer:?}");
        }
        said
    };
    for name in others {
        for at in [format!("/shed/{name}"), format!("/shed/{name}/pay.txt")] {
            let said = sees(&at).await;
            assert!(!said.contains("Ok("), "{at}: {said}");
        }
        // Nor by making a folder there, which is fine if there is one already.
        let new = json!({ "in": "/shed", "name": name, "kind": "folder" });
        let made = yard.stage.run(&sam, "create", new).await;
        yard.try_to_carry().await;
        let said = sees(&format!("/shed/{name}/pay.txt")).await;
        assert!(!said.contains("salaries"), "{name}: {made:?} {said}");
        let inside = yard
            .stage
            .run(&sam, "list", json!({ "ref": format!("/shed/{name}") }))
            .await;
        assert!(!format!("{inside:?}").contains("pay.txt"), "{inside:?}");
    }
    assert_eq!(yard.text("/shed/private/pay.txt").await, "salaries");
}

/// Something went wrong over there, and the answer is a list with nothing in it.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_answer_is_not_believed_at_once() {
    let yard = Yard::new("blank").await;
    yard.look().await;
    let before = yard.names("/shed").await;
    // The connected folder, and one in it.
    for blank in ["", "work"] {
        yard.shed.now().blank = Some(blank.into());
        yard.stage.wait(60_000);
        let _ = yard.stage.tree.look_everywhere().await;
        assert_eq!(yard.names("/shed").await, before);
        assert_eq!(yard.names("/shed/work").await, ["deep", "plan.txt"]);
    }
    yard.shed.now().blank = None;
    yard.look().await;
    let trash = yard.ok("list_trash", json!({ "under": "/shed" })).await;
    assert_eq!(trash["items"], json!([]));
}

/// Pages without an end, and nothing on any of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_without_an_end_ends() {
    let yard = Yard::new("endless").await;
    yard.look().await;
    yard.shed.now().endless = true;
    yard.stage.wait(60_000);
    let looks = yard.stage.tree.look_everywhere();
    let ended = tokio::time::timeout(Duration::from_secs(20), looks).await;
    yard.shed.now().endless = false;
    assert!(ended.is_ok(), "it still asks for the next page");
    assert_eq!(yard.names("/shed").await, ["notes.txt", "private", "work"]);
}

/// Somebody deletes a folder for good while the server is away. What others put in
/// there before it is back was never seen by anybody here.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_for_good_takes_only_what_was_there() {
    let yard = Yard::new("unwanted").await;
    yard.look().await;
    yard.shed.now().down = true;
    yard.ok("delete", json!({ "ref": "/shed/work" })).await;
    yard.try_to_carry().await;
    let later = yard.stage.clock.load(Ordering::SeqCst) + 60_000;
    yard.shed.now().times.insert("work/new.txt".into(), later);
    yard.shed.now().put("work/new.txt", "theirs");
    yard.shed.now().down = false;
    for _ in 0..3 {
        yard.try_to_carry().await;
    }
    assert_eq!(
        yard.all(),
        [
            "notes.txt: one two three",
            "private/",
            "private/pay.txt: salaries",
            "work/",
            "work/new.txt: theirs"
        ]
    );
    yard.look().await;
    assert_eq!(yard.names("/shed/work").await, ["new.txt"]);
}

/// A long folder on a disk that was not there for an hour.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_folder_that_was_away_comes_back_as_it_was() {
    let files: Vec<_> = (0..1500)
        .map(|n| (format!("{n:04}.txt"), n.to_string()))
        .collect();
    let files: Vec<_> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let yard = Yard::with("photos", &files, json!({})).await;
    yard.look().await;
    let refs = async || {
        let page = yard
            .ok("list", json!({ "ref": "/shed", "limit": 2000 }))
            .await;
        let all = page["items"].as_array().unwrap().iter();
        all.map(|it| it["ref"].to_string()).collect::<Vec<_>>()
    };
    let before = refs().await;
    assert!(before.len() >= 1000, "{}", before.len());
    files.iter().for_each(|(at, _)| yard.shed.now().remove(at));
    yard.look().await;
    assert_eq!(refs().await.len(), 0);
    files
        .iter()
        .for_each(|(at, text)| yard.shed.now().put(at, text));
    yard.look().await;
    let after = refs().await;
    let same = before.iter().filter(|it| after.contains(it)).count();
    assert_eq!(same, before.len());
}
