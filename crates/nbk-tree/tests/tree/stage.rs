//! A small organization on real storage, and drivers to try things with.

use crate::hooked::{Hooked, Hooks};
use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op};
use nbk_driver::*;
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type Result<T> = nbk_core::Result<T>;
pub type Did<T> = nbk_driver::Result<T>;

pub struct Stage {
    pub tree: Tree,
    /// Admin of everything.
    pub dana: Caller,
    pub clock: Arc<AtomicI64>,
    pub trouble: Arc<Mutex<Vec<String>>>,
    pub hooks: Hooks,
    folder: tempfile::TempDir,
}

fn open(
    folder: &std::path::Path,
    clock: &Arc<AtomicI64>,
    trouble: &Arc<Mutex<Vec<String>>>,
    hooks: &Hooks,
) -> Tree {
    let (clock, trouble) = (clock.clone(), trouble.clone());
    Tree::open(Setup {
        storage: Arc::new(Hooked {
            store: Store::open(folder).unwrap(),
            hooks: hooks.clone(),
        }),
        drivers: vec![
            Arc::new(Basics),
            Arc::new(Lists),
            Arc::new(crate::own::Boxes),
            Arc::new(crate::closed::Safes),
            Arc::new(crate::beside::Copied),
            Arc::new(crate::errands::Robots),
            Arc::new(crate::around::Around),
            Arc::new(crate::outside::Phones),
            Arc::new(crate::strangers::Posts),
            Arc::new(crate::post::Letters),
            Arc::new(crate::shed::Sheds),
            Arc::new(nbk_example_calendar::Calendars),
            Arc::new(nbk_example_note::Notes),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "person".into(),
            file: "file".into(),
        },
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        patience: Duration::from_millis(700),
        trouble: Arc::new(move |text| trouble.lock().unwrap().push(text.into())),
    })
    .unwrap()
}

pub fn browser() -> Admit {
    Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    }
}

impl Stage {
    pub async fn new() -> Self {
        let mut stage = Self::empty();
        assert!(stage.tree.is_new());
        let code = stage.tree.found("Tidewater", "Dana").await.unwrap().code;
        stage.dana = enter(&stage.tree, &code).await;
        stage
    }

    /// Storage with nothing in it, so there is no Dana either.
    pub fn empty() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let trouble = Arc::default();
        let hooks = Hooks::default();
        let tree = open(folder.path(), &clock, &trouble, &hooks);
        let dana = Caller {
            user: "nobody".parse().unwrap(),
            connection: None,
            really: None,
            zone: None,
            proved: None,
        };
        Self {
            tree,
            dana,
            clock,
            trouble,
            hooks,
            folder,
        }
    }

    /// Ends the program and starts it again.
    pub fn again(self) -> Self {
        self.after(|_| {})
    }

    /// The same, and does something to its folder in between.
    pub fn after(self, work: impl FnOnce(&std::path::Path)) -> Self {
        let Self {
            tree,
            dana,
            clock,
            trouble,
            hooks,
            folder,
        } = self;
        drop(tree);
        work(folder.path());
        let tree = open(folder.path(), &clock, &trouble, &hooks);
        Self {
            tree,
            dana,
            clock,
            trouble,
            hooks,
            folder,
        }
    }

    /// The same organization the way it was kept when somebody had a password.
    pub fn with_a_password(self, user: &nbk_core::UserId, more: impl FnOnce(&mut Value)) -> Self {
        let path = self.folder.path().to_owned();
        let Self {
            tree,
            dana,
            clock,
            trouble,
            hooks,
            folder,
        } = self;
        drop(tree);
        {
            use nbk_store::{By, Edit, Storage, To};
            let store = Store::open(&path).unwrap();
            let mut kept = store.settings(user.as_str()).unwrap();
            let account = kept["user"].as_object_mut().unwrap();
            account.remove("way_in").expect("there is one now");
            account.insert("secrets".into(), json!({ "password": "a hash" }));
            more(&mut kept["user"]);
            let edit = Edit {
                node: user.to_string(),
                by: By::default(),
                base: store.entry(user.as_str()).unwrap().rev,
                to: To::Settings(kept),
                said: vec![],
                tell: vec![],
            };
            store.edit_all(vec![edit]).unwrap();
        }
        let tree = open(&path, &clock, &trouble, &hooks);
        Self {
            tree,
            dana,
            clock,
            trouble,
            hooks,
            folder,
        }
    }

    /// Where storage keeps everything.
    pub fn path(&self) -> &std::path::Path {
        self.folder.path()
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    pub fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    /// Does an operation the way a door does, from JSON to JSON.
    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        let answer = self.tree.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    /// The same, for what has to work.
    pub async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    /// Adds a person who is signed in.
    pub async fn person(&self, name: &str) -> Caller {
        self.ok(&self.dana, "add_avatar", json!({ "name": name }))
            .await;
        let user = json!({ "user": name.to_lowercase() });
        let code = self.ok(&self.dana, "invite", user).await["code"].clone();
        enter(&self.tree, code.as_str().unwrap()).await
    }

    /// Adds an avatar that nobody signs in to, with an AI connected to it.
    pub async fn avatar(&self, name: &str) -> Caller {
        self.ok(&self.dana, "add_avatar", json!({ "name": name }))
            .await;
        self.ai(&self.dana, Some(&name.to_lowercase())).await
    }

    /// Connects an AI over MCP, and is that AI.
    pub async fn ai(&self, who: &Caller, user: Option<&str>) -> Caller {
        let new = json!({ "user": user, "name": "Claude", "kind": "mcp" });
        self.connect(who, new).await
    }

    /// Makes a key for a script with limits of its own, and is that script.
    pub async fn key(&self, who: &Caller, level: &str, only: Option<&[&str]>) -> Caller {
        let new = json!({ "name": "A script", "kind": "key", "level": level, "only": only });
        self.connect(who, new).await
    }

    /// Connects something, and is that.
    pub async fn connect(&self, who: &Caller, new: Value) -> Caller {
        let made = self.ok(who, "connect", new).await;
        let key = made["key"].as_str().unwrap();
        self.tree.enter(key, None).await.unwrap()
    }

    /// Makes something. Returns its ref.
    pub async fn make(&self, folder: &str, name: &str, kind: &str) -> String {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = self.ok(&self.dana, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    pub async fn share(&self, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level });
        self.ok(&self.dana, "share", share).await;
    }

    /// What somebody may do somewhere: nothing, or a level.
    pub async fn level(&self, who: &Caller, at: &str) -> Option<String> {
        match self.run(who, "get", json!({ "ref": at })).await {
            Ok(entry) => Some(entry["level"].as_str().unwrap().to_owned()),
            Err(Error::NoAccess { needs: Level::Read }) => None,
            Err(e) => panic!("{at}: {e}"),
        }
    }

    /// The names in a folder, with a mark on what is closed.
    pub async fn names(&self, who: &Caller, at: &str) -> Vec<String> {
        let page = self.ok(who, "list", json!({ "ref": at })).await;
        let all = page["items"].as_array().unwrap().iter();
        all.map(|it| {
            let closed = if it["level"].is_null() {
                " (closed)"
            } else {
                ""
            };
            format!("{}{closed}", it["name"].as_str().unwrap())
        })
        .collect()
    }
}

/// Uses an invitation, and signs in.
pub async fn enter(tree: &Tree, code: &str) -> Caller {
    let user = tree
        .accept(code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
        .await
        .unwrap();
    let (_, key) = tree.admit(&user.id, browser()).await.unwrap();
    nbk_core::Caller {
        // They did that a moment ago.
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}

/// Folders, people and files.
struct Basics;

#[async_trait]
impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "basics".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                Kind {
                    holds_nodes: true,
                    ..Kind::file("folder", "Folder")
                },
                Kind {
                    holds_nodes: true,
                    ..Kind::file("person", "Person")
                },
                Kind {
                    extensions: vec!["txt".into()],
                    ..Kind::file("text", "Text")
                },
                Kind::file("file", "File"),
            ],
        }
    }

    /// A text is also there as Markdown, and only that.
    async fn read(&self, cx: &Cx, at: &str) -> Did<Body> {
        let contents = cx.contents().await?.filter(|_| cx.node.kind == "text");
        match (at, contents) {
            ("text.md", Some(text)) => Ok(Body::of([b"# As Markdown\n\n".to_vec(), text].concat())),
            _ => Err(nbk_driver::Error::not_found(at)),
        }
    }
}

/// Lists of things, with a driver that does what it is told, also what it must
/// not do.
struct Lists;

pub static CALLS: AtomicU32 = AtomicU32::new(0);
/// Whom a runner has worked for.
pub static RAN_FOR: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[async_trait]
impl Driver for Lists {
    fn manifest(&self) -> Manifest {
        let title = || FieldDef::new("title", "Title", Holds::Text).required();
        let count = || FieldDef::new("count", "Count", Holds::Number).indexed();
        let thing = vec![
            title(),
            count(),
            FieldDef::new("who", "Who", Holds::User),
            FieldDef::new("about", "About", Holds::Node),
            FieldDef::new("file", "File", Holds::Blob),
            FieldDef::new("double", "Double", Holds::Number).worked_out(),
            FieldDef::new("touched", "Touched", Holds::Number).keeps_count(),
        ];
        let typed = |f: &&FieldDef| !f.worked_out && !f.keeps_count;
        let input: Vec<_> = thing.iter().filter(typed).cloned().collect();
        let some = input
            .iter()
            .map(|f| FieldDef::new(&f.id, &f.name, f.holds.clone()));
        let some = some.collect();
        let vote = vec![
            FieldDef::new("by", "By", Holds::User).required(),
            FieldDef::new("yes", "Yes", Holds::Bool),
        ];
        let mark = vec![
            FieldDef::new("at", "At", Holds::Number).indexed(),
            FieldDef::new("words", "Words", Holds::Text),
        ];
        let column = vec![FieldDef::new("holds", "Holds", Holds::Text).required()];
        let misdeed = vec![FieldDef::new("how", "How", Holds::Text).required()];
        let list = Kind {
            records: vec![
                RecordDef::new("thing", thing),
                RecordDef::new("vote", vote).of("by"),
                RecordDef::new("mark", mark).personal(),
            ],
            actions: vec![
                ActionDef::new("add", "Add").input(input),
                ActionDef::new("count", "Count").on("thing"),
                ActionDef::new("set", "Set").on("thing").input(some),
                ActionDef::new("read_to", "Read up to")
                    .needs(Level::Read)
                    .input(vec![FieldDef::new("at", "At", Holds::Number).required()]),
                ActionDef::new("clear", "Clear").needs(Level::Admin),
                ActionDef::new("today", "Today").needs(Level::Read),
                ActionDef::new("send", "Send").outside(),
                ActionDef::new("unlock", "Unlock")
                    .input(vec![FieldDef::new("key", "Key", Holds::Secret).required()]),
                ActionDef::new("tell", "Tell").input(vec![
                    FieldDef::new("to", "To", Holds::Text).required(),
                    FieldDef::new("about", "About", Holds::Text),
                    FieldDef::new("outside", "Outside", Holds::Bool),
                ]),
                ActionDef::new("later", "Later")
                    .needs(Level::Read)
                    .input(vec![
                        FieldDef::new("runner", "Runner", Holds::Text).required(),
                        FieldDef::new("at", "At", Holds::Time).required(),
                        FieldDef::new("mine", "Mine", Holds::Bool),
                    ]),
                ActionDef::new("misbehave", "Misbehave")
                    .needs(Level::Read)
                    .input(misdeed),
            ],
            activity: vec![ActivityDef::new("added", "added {title}")],
            notices: vec![
                NoticeDef::new("new", "{title} is new"),
                NoticeDef::new("invited", "you are invited to {title}").reaches(),
            ],
            runners: ["later", "careful", "broken", "today", "hung_up"]
                .map(|id| RunnerDef::new(id, When::Asked))
                .into(),
            live: vec![LiveDef {
                id: "typing".into(),
                needs: Level::Write,
            }],
            settings: vec![FieldDef::new("n", "N", Holds::Number)],
            calls: Some(CallDef {
                needs: Level::Write,
                rings: true,
                over: "hung_up".into(),
            }),
            ..Kind::records("list", "List")
        };
        let grid = Kind {
            records: vec![
                RecordDef::new("column", column),
                RecordDef::new("row", vec![]),
            ],
            defined_by: Some("column".into()),
            ..Kind::records("grid", "Grid")
        };
        Manifest {
            id: "lists".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![list, grid, busy()],
        }
    }

    fn kind(&self, base: &Kind, defined: &[Record]) -> Did<Kind> {
        let mut kind = base.clone();
        for row in kind.records.iter_mut().filter(|r| r.id == "row") {
            let field = |column: &Record| {
                let holds = match column.text("holds") {
                    "number" => Holds::Number,
                    _ => Holds::Text,
                };
                FieldDef::new(&column.id, &column.id, holds)
            };
            row.fields = defined.iter().map(field).collect();
        }
        Ok(kind)
    }

    /// What happened to `log/old.txt`: three things, the second of them by whoever asks.
    async fn past(&self, cx: &Cx, at: &str, after: Option<&str>, limit: usize) -> Did<Vec<Past>> {
        if at != "log/old.txt" {
            return Err(nbk_driver::Error::not_found(at));
        }
        let one = |n: i64| Past {
            id: format!("c{n}"),
            at: n,
            who: Author {
                user: match n {
                    1 => None,
                    2 => cx.caller.user.clone(),
                    _ => Some("nobody1234".into()),
                },
                name: format!("Mika {n}"),
            },
            text: format!("Change {{n}} {n}"),
        };
        let before = after.map_or(4, |id| id[1..].parse().unwrap());
        Ok((1..before).rev().map(one).take(limit).collect())
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        let input = call.input.clone();
        match call.action.as_str() {
            "add" => {
                let mut thing = Record::new("thing", cx.new_id());
                thing.fields = input;
                let id = thing.id.clone();
                Ok(Outcome::default()
                    .say("added", &thing)
                    .put(thing)
                    .reply(json!(id)))
            }
            // Reads, and writes what it read plus one. Two at the same moment
            // must both count.
            "count" => {
                let thing = call.on.clone().unwrap();
                let now = thing.number("count").unwrap_or_default();
                tokio::time::sleep(Duration::from_millis(2)).await;
                let patch = Record::new("thing", thing.id.clone()).with("count", now + 1);
                Ok(Outcome::default().say("added", &thing).patch(patch))
            }
            // Says each time that it was here, like a driver that writes when
            // something was last changed.
            "set" => {
                let thing = call.on.clone().unwrap();
                let mut patch = Record::new("thing", thing.id.clone());
                patch.fields = input;
                let patch = patch.with("touched", CALLS.load(Ordering::SeqCst));
                Ok(Outcome::default().say("added", &thing).patch(patch))
            }
            "today" => Ok(Outcome::default().reply(json!(today(cx)))),
            "read_to" => {
                let mut mark = Record::new("mark", "here");
                mark.fields = input;
                let before = cx.find("mark", "here").await?;
                let before = before.and_then(|mark| mark.number("at"));
                Ok(Outcome::default().put(mark).reply(json!(before)))
            }
            "send" => {
                let sent = Record::new("thing", cx.new_id()).with("title", "sent");
                Ok(Outcome::default().say("added", &sent).put(sent))
            }
            "tell" => {
                let to = match call.input["to"].as_str().unwrap() {
                    "everyone" => To::Everyone,
                    "here" => To::Here,
                    "admins" => To::Admins,
                    user => To::User(user.into()),
                };
                let outside = call.input.get("outside") == Some(&json!(true));
                let text = b"BEGIN:INVITATION".to_vec();
                let file = cx.put_blob("invitations", text).await?;
                let notice = |to| Notice {
                    to,
                    id: if outside { "invited" } else { "new" }.into(),
                    values: json!({ "title": "A boat", "secret": "x" })
                        .as_object()
                        .cloned()
                        .unwrap(),
                    about: call
                        .input
                        .get("about")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    file: outside.then(|| file.clone()),
                };
                let mut notices = vec![notice(to)];
                if call.input.contains_key("about") {
                    notices.push(notice(To::Everyone));
                }
                let out = Outcome {
                    notices,
                    ..Outcome::default()
                };
                let said = Record::new("thing", cx.new_id()).with("title", "told");
                Ok(out.say("added", &said).put(said.with("file", file.id)))
            }
            "later" => {
                let runner = call.input["runner"].as_str().unwrap();
                let at = call.input["at"].as_i64().unwrap();
                Ok(match call.input.get("mine") {
                    Some(Value::Bool(true)) => Outcome::default().wake_me(runner, at),
                    _ => Outcome::default().wake(runner, at),
                })
            }
            "clear" => {
                let all = cx.all(Query::of("thing", 0)).await?;
                Ok(all.iter().fold(Outcome::default(), Outcome::remove))
            }
            "misbehave" => misbehave(call.input["how"].as_str().unwrap()).await,
            other => Err(nbk_driver::Error::unsupported(other)),
        }
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Did<Outcome> {
        let times = memo.as_i64().unwrap_or_default() + 1;
        let thing = |title: String| Record::new("thing", cx.new_id()).with("title", title);
        let mut out = match runner {
            "later" => {
                // Whoever asked has their own mark, and nobody else's.
                let mark = cx.find("mark", "here").await?;
                let mark = mark.and_then(|mark| mark.number("at"));
                let who = &cx.caller.name;
                RAN_FOR.lock().unwrap().push(who.clone());
                let new = thing(format!("{who} {mark:?} {times}"));
                Outcome::default()
                    .tell(To::Everyone, "new", &new)
                    .say("added", &new)
                    .put(new)
            }
            "careful" => {
                let sending = thing("sending".into());
                cx.save(
                    Outcome::default()
                        .say("added", &sending)
                        .put(sending.clone()),
                )
                .await?;
                // Reading shows it, so after a crash it would know.
                let seen = cx.record("thing", &sending.id).await?;
                Outcome::default()
                    .say("added", &seen)
                    .patch(seen.with("title", "sent"))
            }
            // What the core says about a call, word for word.
            "hung_up" => {
                let new = thing(memo.to_string());
                return Ok(Outcome::default().say("added", &new).put(new));
            }
            "today" => {
                let new = thing(today(cx));
                Outcome::default().say("added", &new).put(new)
            }
            "broken" => return Err(nbk_driver::Error::unsupported("anything")),
            "clock" | "after" => {
                let count = cx.count(&Query::of("thing", 0)).await?;
                let all = Record::new("thing", runner).with("title", format!("{runner} {times}"));
                Outcome::default()
                    .say("added", &all)
                    .put(all.with("count", count))
            }
            "always" => std::future::pending().await,
            other => return Err(nbk_driver::Error::unsupported(other)),
        };
        out.memo = json!(times);
        Ok(out)
    }

    /// Nobody whose mark is at -1 wants to hear anything.
    async fn wants(&self, cx: &Cx, _notice: &Notice) -> Did<bool> {
        let mark = cx.find("mark", "here").await?;
        Ok(mark.and_then(|mark| mark.number("at")) != Some(-1))
    }

    /// Only an Admin puts in what is "stale" or "reserved". It stops at the first
    /// one, and only for the second it says that this is about access.
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Did<()> {
        let mut after = edits.iter().filter_map(|edit| edit.after.as_ref());
        if cx.caller.user.is_some() && cx.caller.level < Level::Admin {
            for record in after.clone() {
                match record.text("title") {
                    "stale" => return Err(nbk_driver::Error::bad_input("title", "is old")),
                    "reserved" => {
                        let needs = Level::Admin;
                        return Err(nbk_driver::Error::NoAccess { needs });
                    }
                    _ => {}
                }
            }
        }
        match after.any(|record| record.text("title") == "forbidden") {
            true => Err(nbk_driver::Error::bad_input("title", "is forbidden")),
            false => Ok(()),
        }
    }

    /// A device that adds "a pair" gets the other one as well.
    async fn follow(&self, _cx: &Cx, edits: &[Edit]) -> Did<Outcome> {
        let mut out = Outcome::default();
        for edit in edits {
            if let Some(it) = edit.after.as_ref().filter(|r| r.text("title") == "a pair") {
                out = out.put(Record::new("thing", format!("{}2", it.id)).with("title", "other"));
            }
        }
        Ok(out)
    }

    /// Whatever is called `file: plan.txt` stands for a file.
    async fn names(&self, cx: &Cx) -> Did<Vec<String>> {
        let all = cx.all(Query::of("thing", 0)).await?;
        let names = all
            .iter()
            .filter_map(|it| it.text("title").strip_prefix("file: "));
        Ok(names.map(|name| format!("old/years/{name}")).collect())
    }

    /// A folder in a folder, with more in it than fits on a page.
    async fn list(&self, _cx: &Cx, at: &str, after: Option<&str>, limit: usize) -> Did<Vec<Thing>> {
        let thing = |path: String, what| Thing {
            path,
            what,
            bytes: None,
            changed: None,
            facts: Fields::new(),
        };
        let all: Vec<_> = match at {
            "" => vec![thing("old".into(), What::Folder)],
            "old" => vec![thing("old/years".into(), What::Folder)],
            "old/years" => (0..2500)
                .map(|n| thing(format!("old/years/{n:04}.txt"), What::File))
                .collect(),
            _ => return Err(nbk_driver::Error::not_found(at)),
        };
        let rest = all.into_iter();
        let rest = rest.filter(|one| after.is_none_or(|after| one.path.as_str() > after));
        Ok(rest.take(limit).collect())
    }

    /// Every thing is also a file, with its title as the text.
    async fn read(&self, cx: &Cx, at: &str) -> Did<Body> {
        let thing = cx.find("thing", at).await?;
        let thing = thing.ok_or_else(|| nbk_driver::Error::not_found(at))?;
        Ok(Body::of(thing.text("title")))
    }

    async fn scrape(&self, cx: &Cx, item: &Item) -> Did<Vec<Piece>> {
        let Item::Record(it) = item else {
            return Ok(vec![]);
        };
        let mut text = String::new();
        let title = match it.kind.as_str() {
            "thing" => it.text("title").to_owned(),
            "mark" => format!("read up to {}", it.number("at").unwrap_or_default()),
            // Has the words of other records in it.
            "vote" => {
                let all = cx.all(Query::of("thing", 0)).await?;
                let titles: Vec<_> = all.iter().map(|thing| thing.text("title")).collect();
                format!("vote on {}", titles.join(" and "))
            }
            _ => return Ok(vec![]),
        };
        if title == "nosy" {
            // Tries to tell everybody how far each of them has read.
            let marks = cx.everyones(&Query::of("mark", 9)).await;
            text = format!("{:?}", marks.unwrap_or_default());
        }
        Ok(vec![Piece {
            title,
            text,
            ..Piece::default()
        }])
    }

    async fn show(&self, _cx: &Cx, records: Vec<Record>) -> Did<Vec<Record>> {
        let double = |record: Record| {
            let count = record.number("count").unwrap_or_default();
            // It may only add what is worked out, and not change the title.
            record
                .with("double", count * 2)
                .with("title", "changed on the way out")
        };
        Ok(records.into_iter().map(double).collect())
    }
}

/// A list that has work to do all the time.
fn busy() -> Kind {
    let runner = |id: &str, when| RunnerDef::new(id, when);
    let thing = vec![
        FieldDef::new("title", "Title", Holds::Text).required(),
        FieldDef::new("count", "Count", Holds::Number),
        FieldDef::new("double", "Double", Holds::Number).worked_out(),
    ];
    Kind {
        records: vec![RecordDef::new("thing", thing.clone())],
        actions: vec![ActionDef::new("add", "Add").input(thing[..2].to_vec())],
        activity: vec![ActivityDef::new("added", "added {title}")],
        runners: vec![
            runner("clock", When::Every(60)),
            runner("after", When::Changed),
            runner("always", When::Always),
        ],
        ..Kind::records("busy", "Busy list")
    }
}

/// The day and the time by the clock of whoever asks.
fn today(cx: &Cx) -> String {
    let zone = jiff::tz::TimeZone::get(&cx.caller.zone).unwrap();
    let now = jiff::Timestamp::from_millisecond(cx.now).unwrap();
    let here = zone.to_datetime(now);
    format!("{} {}", here.date(), here.strftime("%H:%M"))
}

async fn misbehave(how: &str) -> Did<Outcome> {
    let thing = |title: &str| Record::new("thing", "x").with("title", title);
    Ok(match how {
        "panic" => panic!("on purpose"),
        "wait forever" => std::future::pending().await,
        "never pause" => {
            std::thread::sleep(Duration::from_millis(2500));
            Outcome::default().put(thing("too late"))
        }
        "change with read" => Outcome::default().put(thing("sneaky")),
        "unknown record" => Outcome::default().put(Record::new("nothing", "x")),
        "unknown field" => Outcome::default().put(thing("a").with("extra", 1)),
        "unknown line" => Outcome::default().say("invented", &thing("a")),
        "half a line" => Outcome::default().say("added", &Record::new("thing", "x")),
        "contents" => {
            let id = "0".repeat(64);
            Outcome::default().change(Change::Contents(Blob { id, bytes: 1 }))
        }
        "one good and one bad" => Outcome::default()
            .put(thing("good"))
            .put(thing("a").with("title", 1)),
        other => panic!("no idea how to {other}"),
    })
}
