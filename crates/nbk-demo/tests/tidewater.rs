//! The demo on the real core and real storage: that it can be filled, and that
//! what comes out is what people will look at.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Level, Limits, Op, WayIn};
use nbk_demo::{Clock, Demo, Filled, Large, PEOPLE, Size, fill};
use nbk_driver::{Value, json};
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

fn open(folder: &Path, clock: &Clock) -> Tree {
    grow(Arc::new(Store::open(folder).unwrap()), clock).unwrap()
}

fn grow(storage: Arc<Store>, clock: &Clock) -> nbk_core::Result<Tree> {
    Tree::open(Setup {
        storage,
        drivers: vec![
            Arc::new(nbk_automation::Automations),
            Arc::new(nbk_files::Files::default()),
            Arc::new(nbk_notes::Notes),
            Arc::new(nbk_users::Users),
            Arc::new(nbk_chat::Chat),
            Arc::new(nbk_calendar::Calendars::default()),
            Arc::new(nbk_table::Tables),
            Arc::new(nbk_form::Forms),
            Arc::new(nbk_domain::Domains::default()),
            Arc::new(nbk_applet::Applets::default()),
            Arc::new(nbk_vault::Vaults),
            Arc::new(nbk_repository::Repositories::default()),
            Arc::new(nbk_mail::Mail::new(nbk_mail::Reader::Here)),
            Arc::new(nbk_mount::Folders::default()),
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

/// Fills it, unless that was done before, and opens it. Also gives the key of
/// Claude.
async fn start(demo: &mut Demo) -> (Tree, String) {
    let clock = demo.clock().clone();
    let filled = demo.fill(|store| grow(store, &clock), str::to_owned).await;
    let key = filled.unwrap().claude.clone();
    let tree = open(demo.folder(), &clock);
    demo.keep_codes(&tree, str::to_owned).await.unwrap();
    (tree, key)
}

struct Stage {
    tree: Tree,
    clock: Clock,
    filled: Filled,
    _folder: tempfile::TempDir,
}

impl Stage {
    async fn new(size: Size) -> Self {
        Self::with(size, &[]).await
    }

    async fn with(size: Size, large: &[Large]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Clock::new();
        let tree = open(folder.path(), &clock);
        let start = std::time::Instant::now();
        let filled = fill(&tree, &clock, size, large, str::to_owned).await;
        let filled = filled.unwrap_or_else(|e| panic!("{e}"));
        println!("{size:?} took {:?}", start.elapsed());
        // Refs in texts are found by whoever reads them for searching.
        let index = nbk_search::Index::open(&folder.path().join("search.db")).unwrap();
        tree.search_with(index).unwrap();
        while tree.indexed().await.unwrap().unwrap().waiting > 0 {}
        assert!(filled.claude.starts_with("nbk"), "no key for Claude");
        Self {
            tree,
            clock,
            filled,
            _folder: folder,
        }
    }

    /// Signs somebody in.
    async fn enter(&self, who: &str) -> Caller {
        let user = self.tree.account(who).await.unwrap();
        let browser = Admit {
            name: "A test".into(),
            kind: ConnectionKind::Browser,
            limits: Limits::NONE,
            until: None,
        };
        let (_, key) = self.tree.admit(&user.id, browser).await.unwrap();
        self.tree.enter(&key, None).await.unwrap()
    }

    async fn run(&self, who: &Caller, op: &str, input: Value) -> nbk_core::Result<Value> {
        let answer = self.tree.run(who, Op::parse(op, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    async fn ok(&self, who: &Caller, op: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, op, input).await;
        answer.unwrap_or_else(|e| panic!("{op} {sent}: {e}"))
    }

    /// What somebody may do somewhere, or nothing.
    async fn level(&self, who: &Caller, at: &str) -> Option<String> {
        match self.run(who, "get", json!({ "ref": at })).await {
            Ok(entry) => entry["level"].as_str().map(str::to_owned),
            Err(Error::NoAccess { needs: Level::Read }) => None,
            Err(e) => panic!("{at}: {e}"),
        }
    }

    /// Every page of something.
    async fn all(&self, who: &Caller, op: &str, input: Value) -> Vec<Value> {
        let (mut out, mut after) = (Vec::new(), Value::Null);
        loop {
            let mut input = input.clone();
            input["after"] = after;
            let page = self.ok(who, op, input).await;
            out.extend(page["items"].as_array().unwrap().iter().cloned());
            after = page["next"].clone();
            if after.is_null() {
                return out;
            }
        }
    }

    /// Every node somebody can reach from the top, with its path.
    async fn walk(&self, who: &Caller) -> Vec<(String, Value)> {
        let mut out = Vec::new();
        let mut open = vec![String::new()];
        while let Some(folder) = open.pop() {
            let at = if folder.is_empty() { "/" } else { &folder };
            for entry in self.all(who, "list", json!({ "ref": at })).await {
                let path = format!("{folder}/{}", entry["name"].as_str().unwrap());
                if entry["holds_nodes"] == true && !entry["level"].is_null() {
                    open.push(path.clone());
                }
                out.push((path, entry));
            }
        }
        out
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tiny_one_has_the_people_and_their_access() {
    let stage = Stage::new(Size::Tiny).await;
    for person in PEOPLE {
        let user = stage.tree.account(person.handle).await.unwrap();
        assert_eq!(user.name, person.name);
        // The one way in they have is the code that the terminal shows.
        let way = stage.tree.way_in(&user.id).await.unwrap();
        assert_eq!(way.codes, [stage.filled.codes[person.handle].clone()]);
        assert!(!way.lasts());
    }
    let [dana, sam, lee, ines, jo, noor] = [
        stage.enter("dana").await,
        stage.enter("sam").await,
        stage.enter("lee").await,
        stage.enter("ines").await,
        stage.enter("jo").await,
        stage.enter("noor").await,
    ];
    for (who, at, level) in [
        (&dana, "/", Some("admin")),
        (&dana, "/legal", Some("admin")),
        // Running it all does not open what belongs to somebody else.
        (&dana, "/avatars/sam", None),
        (&dana, "/avatars/claude", None),
        (&sam, "/avatars/claude", Some("admin")),
        (&sam, "/legal", None),
        (&sam, "/money", None),
        (&lee, "/workshop", Some("admin")),
        (&lee, "/money", Some("read")),
        (&ines, "/avatars", Some("admin")),
        (&ines, "/legal", Some("write")),
        (&jo, "/booking", Some("read")),
        (&jo, "/launch", Some("write")),
        (&noor, "/launch/photos", Some("write")),
        (&noor, "/launch", None),
        (&noor, "/general", None),
        (&noor, "/", None),
    ] {
        let found = stage.level(who, at).await;
        assert_eq!(found.as_deref(), level, "{} at {at}", who.user);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_normal_one_is_believable() {
    // Filled once for everything that follows, because it is the slow part.
    let stage = Stage::new(Size::Normal).await;
    it_happened_over_months(&stage).await;
    every_calendar_has_something_soon(&stage).await;
    tables_show_what_is_going_on(&stage).await;
    the_code_has_a_history_and_open_work(&stage).await;
    people_talk_and_have_something_to_read(&stage).await;
    notes_lead_to_each_other(&stage).await;
    somebody_from_outside_sees_one_folder(&stage).await;
    what_claude_did_today_can_be_taken_back(&stage).await;
}

async fn it_happened_over_months(stage: &Stage) {
    let dana = stage.enter("dana").await;
    let now = stage.clock.now();
    let real = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    assert!(
        (real - now).abs() < 60_000,
        "the clock is still in the past"
    );

    // Nothing is in the future, and nothing was left to fill in.
    let nodes = stage.walk(&dana).await;
    assert!(nodes.len() > 60, "only {} nodes", nodes.len());
    for (path, entry) in &nodes {
        if let Some(changed) = entry["changed"].as_i64() {
            assert!(changed <= now, "{path} was changed in the future");
        }
        assert!(!path.contains("{{"), "{path}");
        // A template is for somebody else to fill in.
        let ours = !path.contains("/templates/") && !entry["level"].is_null();
        let text = ours && (entry["kind"] == "file" || entry["kind"] == "note");
        if text && entry["bytes"].as_u64() < Some(200_000) {
            let read = stage.ok(&dana, "read", json!({ "ref": path })).await;
            let text = read["text"].as_str().unwrap_or_default();
            assert!(!text.contains("{{"), "{path} has something left to fill in");
        }
    }

    // It happened in order, over months, and different people did it.
    let (mut happened, mut after) = (Vec::new(), json!(0));
    loop {
        let since = json!({ "after": after, "limit": 1000 });
        let page = stage.ok(&dana, "changes", since).await;
        happened.extend(page["items"].as_array().unwrap().iter().cloned());
        after = page["last"].clone();
        if page["more"] != true {
            break;
        }
    }
    let times: Vec<_> = happened.iter().filter_map(|h| h["at"].as_i64()).collect();
    assert!(times.is_sorted(), "changes are not in the order of time");
    let days = (times[times.len() - 1] - times[0]) / 86_400_000;
    assert!((80..95).contains(&days), "{days} days");
    println!("{} nodes, {} changes", nodes.len(), happened.len());

    // Refs in texts lead somewhere.
    let brief = json!({ "ref": "/launch/launch brief.md" });
    let text = stage.ok(&dana, "read", brief.clone()).await["text"].clone();
    let text = text.as_str().unwrap();
    let mut names = Vec::new();
    for led in text.split("(node:").skip(1) {
        let to = format!("node:{}", led.split(')').next().unwrap());
        let led = stage.ok(&dana, "get", json!({ "ref": to })).await;
        names.push(led["name"].as_str().unwrap().to_owned());
    }
    assert_eq!(names, ["how it works.md", "shot list.md"]);

    // What Claude got wrong was taken back, and both are in the history.
    assert!(!text.contains("4,690"), "the wrong price is still there");
    let history = stage.all(&dana, "history", brief).await;
    let by = |name: &str| {
        history
            .iter()
            .filter(|h| h["who"]["user"]["name"] == name)
            .count()
    };
    assert!(by("Claude") >= 3 && by("Dana") >= 4, "{history:?}");
}

async fn every_calendar_has_something_soon(stage: &Stage) {
    let dana = stage.enter("dana").await;
    let found = json!({ "kind": "calendar" });
    let calendars = stage.all(&dana, "find", found).await;
    // The four that are shared, and Dana's own. Not Sam's.
    assert_eq!(calendars.len(), 5);
    let day = |after: i64| {
        let at = jiff::Timestamp::from_millisecond(stage.clock.now() + after * 86_400_000);
        at.unwrap().strftime("%Y-%m-%d").to_string()
    };
    for calendar in calendars {
        // Three weeks reach past the launch from every day of the week.
        let input = json!({ "from": day(0), "to": day(22) });
        let look = json!({ "ref": calendar["ref"], "action": "look", "input": input });
        let seen = stage.ok(&dana, "call", look).await;
        let events = seen["reply"]["events"].as_array().unwrap();
        assert!(!events.is_empty(), "{} is empty", calendar["name"]);
    }
}

async fn tables_show_what_is_going_on(stage: &Stage) {
    let sam = stage.enter("sam").await;
    let rows = async |at: &str, view: &str| {
        let input = json!({ "view": view, "as_text": true });
        let look = json!({ "ref": at, "action": "look", "input": input });
        let seen = stage.ok(&sam, "call", look).await;
        seen["reply"]["rows"].as_array().unwrap().clone()
    };
    // Something is late, on whatever day it is started.
    assert!(!rows("/launch/tasks", "Late").await.is_empty());
    assert!(rows("/launch/tasks", "Table").await.len() >= 12);
    let open = rows("/booking/bugs", "Open").await;
    let titles: Vec<_> = open
        .iter()
        .map(|row| row["values"]["title"].clone())
        .collect();
    assert!(open.len() >= 3, "{titles:?}");
    assert!(!titles.contains(&json!("Two people get the same boat")));
}

async fn the_code_has_a_history_and_open_work(stage: &Stage) {
    let sam = stage.enter("sam").await;
    let pulls = json!({ "kind": "pull", "limit": 9, "sort": [{ "field": "number" }] });
    let pulls = json!({ "ref": "/booking/boathouse", "query": pulls });
    let pulls = stage.ok(&sam, "query", pulls).await["items"].clone();
    let states = pulls.as_array().unwrap().iter();
    let states: Vec<_> = states.map(|p| p["fields"]["state"].clone()).collect();
    assert_eq!(states, ["merged", "merged", "open", "open", "open"]);
    // What was merged is there, and what is open is not.
    let read = async |path: &str| {
        let at = format!("/booking/boathouse/main/src/{path}");
        let read = stage.ok(&sam, "read", json!({ "ref": at })).await;
        read["text"].as_str().unwrap().to_owned()
    };
    assert!(read("holds.rs").await.contains("TooLate"));
    assert!(!read("letters.rs").await.contains("low_tide"));
}

async fn people_talk_and_have_something_to_read(stage: &Stage) {
    let dana = stage.enter("dana").await;
    let about = async |at: &str, resolved: bool| {
        let ask = json!({ "ref": at, "resolved": resolved });
        stage.all(&dana, "comments", ask).await.len()
    };
    let brief = "/launch/launch brief.md";
    assert_eq!(
        (about(brief, false).await, about(brief, true).await),
        (2, 3)
    );
    // Everybody has something new, and nobody has three months of it.
    for person in PEOPLE {
        let who = stage.enter(person.handle).await;
        let unseen = json!({ "unseen": true, "limit": 100 });
        let new = stage.all(&who, "notices", unseen).await.len();
        assert!(new <= 8, "{} has {new} notices", person.name);
        assert!(
            new > 0 || person.handle == "noor",
            "{} has none",
            person.name
        );
    }
    // Lee waits for an answer from whoever runs that folder.
    let ines = stage.enter("ines").await;
    let invoices = json!({ "ref": "/money/invoices" });
    let asked = stage.ok(&ines, "get_access", invoices).await["asked"].clone();
    assert_eq!(asked[0]["user"]["name"], "Lee", "{asked}");
}

/// Notes lead to each other, and a page says what leads to it. A page that
/// somebody cannot open is not in that.
async fn notes_lead_to_each_other(stage: &Stage) {
    let leads = async |who: &str, at: &str| {
        let who = stage.enter(who).await;
        let all = stage.all(&who, "backlinks", json!({ "ref": at })).await;
        let all = all
            .iter()
            .map(|one| one["entry"]["name"].as_str().unwrap().to_owned());
        all.collect::<std::collections::BTreeSet<_>>()
    };
    let how = leads("dana", "/booking/how it works.md").await;
    for from in ["launch brief.md", "003 wind decides at seven.md", "chat"] {
        assert!(how.contains(from), "{how:?}");
    }
    // Sam writes about it in a journal that is nobody else's.
    let one = "/booking/001 one row per slot.md";
    assert_eq!(leads("dana", one).await, ["how it works.md".into()].into());
    assert_eq!(leads("sam", one).await.len(), 2);
    let dana = stage.enter("dana").await;
    let weeks = stage
        .all(&dana, "list", json!({ "ref": "/company/weekly" }))
        .await;
    let weeks = weeks.iter().filter_map(|week| week["name"].as_str());
    let mut weeks: Vec<_> = weeks.filter(|name| name.ends_with(".md")).collect();
    weeks.sort_unstable();
    for two in weeks.windows(2) {
        let from = leads("jo", &format!("/company/weekly/{}", two[0])).await;
        assert!(from.contains(two[1]), "{two:?}: {from:?}");
    }
}

async fn somebody_from_outside_sees_one_folder(stage: &Stage) {
    let noor = stage.enter("noor").await;
    let shared = stage.all(&noor, "shared", json!({})).await;
    let names: Vec<_> = shared.iter().map(|e| e["name"].clone()).collect();
    assert_eq!(names, ["photos"]);
    // Neither what is above it, nor what happened anywhere else.
    assert_eq!(shared[0]["above"], json!([]));
    for happened in stage.all(&noor, "activity", json!({ "limit": 1000 })).await {
        let at = happened["ref"].as_str().unwrap();
        assert!(stage.level(&noor, at).await.is_some(), "{happened}");
    }
    // The trash has Noor's own picture and nobody else's.
    let trash = stage.all(&noor, "list_trash", json!({})).await;
    let names: Vec<_> = trash.iter().map(|e| e["name"].clone()).collect();
    assert_eq!(names, ["05 too dark.jpg"]);
}

/// Dana takes back everything Claude did in the launch folder today.
async fn what_claude_did_today_can_be_taken_back(stage: &Stage) {
    let dana = stage.enter("dana").await;
    let since =
        json!({ "since": stage.clock.now() - 6 * 3_600_000, "user": "claude", "under": "/launch" });
    let undone = stage.ok(&dana, "undo_since", since).await;
    assert!(undone["changes"].as_array().unwrap().len() >= 3, "{undone}");
    let brief = json!({ "ref": "/launch/launch brief.md" });
    let text = stage.ok(&dana, "read", brief).await["text"].clone();
    assert!(!text.as_str().unwrap().contains("Open questions"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_demo_keeps_what_was_changed_and_can_start_over() {
    let above = tempfile::tempdir().unwrap();
    let folder = above.path().join("demo");
    // The first time, it is interrupted before there is anything in it.
    let mut demo = Demo::open(&folder, Size::Tiny, &[]).unwrap();
    let ends = |_| Err(Error::refused("the program ends here"));
    assert!(demo.fill(ends, str::to_owned).await.is_err());
    assert!(demo.filled().is_none());
    assert!(Store::open(&folder).is_err());

    let mut demo = Demo::open(&folder, Size::Tiny, &[]).unwrap();
    let (tree, key) = start(&mut demo).await;
    let claude = tree.enter(&key, None).await.unwrap();
    let note = json!({ "in": "/launch", "name": "kept.md", "text": "Still here" });
    let made = tree.run(&claude, Op::parse("create", note).unwrap().into());
    made.await.unwrap();
    // Sam tries what happens with other codes. The terminal still shows the old one.
    let sam = tree.account("sam").await.unwrap().id;
    let new = WayIn::with_codes(vec!["mine".into()]);
    tree.change_way_in(&sam, new).await.unwrap();
    drop(tree);

    // The next start finds everything, and does not fill it again.
    let mut demo = Demo::open(&folder, Size::Tiny, &[]).unwrap();
    let (tree, same) = start(&mut demo).await;
    assert_eq!(same, key);
    let shown = demo.filled().unwrap().codes["sam"].clone();
    let codes = tree.way_in(&sam).await.unwrap().codes;
    assert_eq!(codes, ["mine".to_owned(), shown]);
    let claude = tree.enter(&key, None).await.unwrap();
    let read = |path: &str| Op::parse("read", json!({ "ref": path })).unwrap().into();
    assert!(tree.run(&claude, read("/launch/kept.md")).await.is_ok());
    // While it runs, nobody can take it away.
    let cleared = Demo::reset(&folder);
    assert!(matches!(cleared, Err(nbk_demo::Error::Running { .. })));
    drop(tree);

    Demo::reset(&folder).unwrap();
    let mut demo = Demo::open(&folder, Size::Tiny, &[]).unwrap();
    let (tree, key) = start(&mut demo).await;
    let claude = tree.enter(&key, None).await.unwrap();
    assert!(tree.run(&claude, read("/launch/kept.md")).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_large_one_has_as_much_as_was_asked_for() {
    // Each is a little more than one step of it.
    let large = [
        "nodes=230",
        "files=60",
        "rows=60",
        "messages=1100",
        "events=1050",
        "mail=7",
        "commits=40",
        "people=2",
    ];
    let large = large.map(|part| part.parse().unwrap());
    let stage = Stage::with(Size::Tiny, &large).await;
    let dana = stage.enter("dana").await;
    let list = async |who: &Caller, at: &str| {
        let list = json!({ "ref": at, "limit": 1000 });
        stage.all(who, "list", list).await
    };
    assert_eq!(list(&dana, "/large/one folder").await.len(), 60);
    let mut folders = vec!["/large/many folders".to_owned()];
    let mut nodes = 0;
    while let Some(folder) = folders.pop() {
        for one in list(&dana, &folder).await {
            nodes += 1;
            if one["kind"] == "folder" {
                folders.push(one["ref"].as_str().unwrap().to_owned());
            }
        }
    }
    assert_eq!(nodes, 230);
    let records = async |at: &str, kind: &str| {
        let query = json!({ "kind": kind, "limit": 0 });
        let tally = json!({ "ref": at, "query": query });
        stage.ok(&dana, "tally", tally).await[0]["count"].clone()
    };
    assert_eq!(records("/large/many rows", "row").await, 60);
    assert_eq!(records("/large/a long talk", "message").await, 1_100);
    assert_eq!(records("/large/many events", "event").await, 1_050);
    assert_eq!(records("/large/much mail", "message").await, 7);
    // Three letters make a conversation.
    assert_eq!(records("/large/much mail", "thread").await, 3);

    // What is worked out has values, and leads to the other table and back.
    let look = |at: &str| json!({ "ref": at, "action": "look", "input": { "limit": 1 } });
    let row = stage.ok(&dana, "call", look("/large/many rows")).await;
    let row = &row["reply"]["rows"][0]["values"];
    assert!(row["cost"].is_number() && row["boats"] == 1, "{row}");
    let boat = stage.ok(&dana, "call", look("/large/boats")).await;
    let boat = &boat["reply"]["rows"][0]["values"];
    assert!(boat["how_many"].is_number(), "{boat}");
    let commits = json!({ "from": ["main"], "limit": 100 });
    let commits = json!({ "ref": "/large/much code", "action": "commits", "input": commits });
    let commits = stage.ok(&dana, "call", commits).await["reply"]["rows"].clone();
    assert_eq!(commits.as_array().map(Vec::len), Some(40), "{commits}");

    // The last message is from just now.
    let last = json!({ "kind": "message", "limit": 1, "sort": [{ "field": "n", "down": true }] });
    let last = json!({ "ref": "/large/a long talk", "query": last });
    let last = stage.ok(&dana, "query", last).await["items"][0]["fields"].clone();
    assert_eq!(last["n"], 1_100);
    assert!(stage.clock.now() - last["at"].as_i64().unwrap() < 3_600_000);

    // Vera has only what she was given, and that is not the folder around it.
    let vera = stage.enter("vera").await;
    let given = stage.all(&vera, "shared", json!({ "limit": 1000 })).await;
    let named = |name: &str| given.iter().any(|one| one["name"] == name);
    assert!(named("one folder") && named("much mail") && !named("large"));
    assert!(given.len() > 50, "{}", given.len());
}
