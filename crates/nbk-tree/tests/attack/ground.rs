//! A small organization to attack, and a driver that is as careless as one can
//! be. It shares nothing with the tests of whoever wrote the tree.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Error, Limits, Op, Request};
use nbk_driver::*;
use nbk_store::Store;
use nbk_tree::{Kinds, Setup, Tree};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use tokio::sync::Semaphore;

pub type Result<T> = nbk_core::Result<T>;
type Did<T> = nbk_driver::Result<T>;

pub const NO_READ: Error = Error::NoAccess { needs: Level::Read };
pub const NO_WRITE: Error = Error::NoAccess {
    needs: Level::Write,
};
pub const NO_ADMIN: Error = Error::NoAccess {
    needs: Level::Admin,
};

pub struct Ground {
    pub tree: Tree,
    /// Admin of everything.
    pub dana: Caller,
    pub clock: Arc<AtomicI64>,
    pub door: Arc<Door>,
    folder: tempfile::TempDir,
}

/// Holds an action up in the middle, for as long as a test wants.
pub struct Door {
    /// Goes up when an action has arrived at the door.
    pub arrived: Semaphore,
    /// Lets one action through.
    pub open: Semaphore,
}

fn open(folder: &Path, clock: &Arc<AtomicI64>, door: &Arc<Door>) -> Tree {
    let clock = clock.clone();
    Tree::open(Setup {
        storage: Arc::new(Store::open(folder).unwrap()),
        drivers: vec![
            Arc::new(Basics),
            Arc::new(Careless(door.clone())),
            Arc::new(crate::lending::Puppets(door.clone())),
        ],
        kinds: Kinds {
            top: "folder".into(),
            users: "folder".into(),
            user: "person".into(),
            file: "file".into(),
        },
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        // This Mac is busy, and no test here is about being slow.
        patience: Duration::from_secs(60),
        trouble: Arc::new(|text| eprintln!("trouble: {text}")),
    })
    .unwrap()
}

/// How somebody signs in who may do everything their account may.
pub fn browser() -> Admit {
    Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    }
}

impl Ground {
    pub async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicI64::new(1_798_128_000_000));
        let door = Arc::new(Door {
            arrived: Semaphore::new(0),
            open: Semaphore::new(0),
        });
        let tree = open(folder.path(), &clock, &door);
        let code = tree.found("Tidewater", "Dana").await.unwrap().code;
        let dana = come_in(&tree, &code).await;
        Self {
            tree,
            dana,
            clock,
            door,
            folder,
        }
    }

    /// Turns on searching, and waits until everything there is can be found.
    pub async fn with_search(self) -> Self {
        let index = nbk_search::Index::open(&self.folder.path().join("search.db")).unwrap();
        self.tree.search_with(index).unwrap();
        self.settle().await;
        self
    }

    /// Waits until the index knows everything.
    pub async fn settle(&self) {
        while self.tree.indexed().await.unwrap().unwrap().waiting > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Ends the program and starts it again.
    pub fn again(self) -> Self {
        let Self {
            tree,
            dana,
            clock,
            door,
            folder,
        } = self;
        drop(tree);
        let tree = open(folder.path(), &clock, &door);
        Self {
            tree,
            dana,
            clock,
            door,
            folder,
        }
    }

    pub fn wait(&self, milliseconds: i64) {
        self.clock.fetch_add(milliseconds, Ordering::SeqCst);
    }

    pub fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    /// Does an operation the way a door does, from JSON to JSON.
    pub async fn run(&self, who: &Caller, id: &str, input: Value) -> Result<Value> {
        self.send(who, id, input, None).await
    }

    /// The same with a request ID.
    pub async fn send(
        &self,
        who: &Caller,
        id: &str,
        input: Value,
        request: Option<&str>,
    ) -> Result<Value> {
        let request = Request {
            op: Op::parse(id, input)?,
            id: request.map(str::to_owned),
        };
        let answer = self.tree.run(who, request).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }

    /// For what has to work.
    pub async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let sent = input.to_string();
        let answer = self.run(who, id, input).await;
        answer.unwrap_or_else(|e| panic!("{id} {sent}: {e}"))
    }

    /// Adds a person who has not come yet.
    pub async fn newcomer(&self, name: &str) {
        let new = json!({ "name": name });
        self.ok(&self.dana, "add_user", new).await;
    }

    pub async fn code(&self, by: &Caller, user: &str) -> Result<String> {
        let made = self.run(by, "invite", json!({ "user": user })).await?;
        Ok(made["code"].as_str().unwrap().to_owned())
    }

    /// Adds a person who is signed in. Like somebody who came through a real
    /// door, they have a password.
    pub async fn person(&self, name: &str) -> Caller {
        self.newcomer(name).await;
        let code = self.code(&self.dana, &name.to_lowercase()).await.unwrap();
        come_in(&self.tree, &code).await
    }

    /// Adds an avatar.
    pub async fn avatar(&self, name: &str) {
        let new = json!({ "name": name, "avatar": true });
        self.ok(&self.dana, "add_user", new).await;
    }

    /// Makes a connection, and gives its key.
    pub async fn connect(&self, who: &Caller, input: Value) -> Result<(String, Caller)> {
        let made = self.run(who, "connect", input).await?;
        let key = made["key"].as_str().unwrap().to_owned();
        let caller = self.tree.enter(&key, None).await?;
        Ok((key, caller))
    }

    /// Dana, acting as somebody else.
    pub async fn dana_as(&self, user: &str) -> Caller {
        let (_, key) = self.tree.admit(&self.dana.user, browser()).await.unwrap();
        self.tree.enter(&key, Some(user)).await.unwrap()
    }

    /// Makes something as Dana. Returns its ref.
    pub async fn make(&self, folder: &str, name: &str, kind: &str) -> String {
        self.make_as(&self.dana, folder, name, kind).await
    }

    pub async fn make_as(&self, who: &Caller, folder: &str, name: &str, kind: &str) -> String {
        let new = json!({ "in": folder, "name": name, "kind": kind });
        let made = self.ok(who, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    /// Makes a text file as Dana. Returns its ref.
    pub async fn text(&self, folder: &str, name: &str, text: &str) -> String {
        let new = json!({ "in": folder, "name": name, "text": text });
        let made = self.ok(&self.dana, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }

    /// The ref of what is at a path.
    pub async fn at(&self, path: &str) -> String {
        let entry = self.ok(&self.dana, "get", json!({ "ref": path })).await;
        entry["ref"].as_str().unwrap().to_owned()
    }

    pub async fn share(&self, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level });
        self.ok(&self.dana, "share", share).await;
    }

    pub async fn share_only(&self, at: &str, user: &str, level: &str) {
        let share = json!({ "ref": at, "user": user, "level": level, "only_here": true });
        self.ok(&self.dana, "share", share).await;
    }

    pub async fn unshare(&self, at: &str, user: &str) {
        let take = json!({ "ref": at, "user": user });
        self.ok(&self.dana, "unshare", take).await;
    }

    /// What somebody may do somewhere: nothing, or a level.
    pub async fn level(&self, who: &Caller, at: &str) -> Option<String> {
        match self.run(who, "get", json!({ "ref": at })).await {
            Ok(entry) => Some(entry["level"].as_str().unwrap().to_owned()),
            Err(Error::NoAccess { needs: Level::Read }) => None,
            Err(e) => panic!("{at}: {e}"),
        }
    }
}

/// Uses an invitation, sets a password, and signs in.
pub async fn come_in(tree: &Tree, code: &str) -> Caller {
    let user = tree.invited(code).await.unwrap();
    let password = json!("the hash of a password");
    tree.set_secret(&user.id, "password", password)
        .await
        .unwrap();
    tree.accept(code).await.unwrap();
    sign_in(tree, &user.id).await
}

pub async fn sign_in(tree: &Tree, user: &nbk_core::UserId) -> Caller {
    let (_, key) = tree.admit(user, browser()).await.unwrap();
    tree.enter(&key, None).await.unwrap()
}

/// Folders, people and files.
struct Basics;

#[async_trait]
impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        let holds = |kind: Kind| Kind {
            holds_nodes: true,
            ..kind
        };
        Manifest {
            id: "basics".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                holds(Kind::file("folder", "Folder")),
                holds(Kind::file("person", "Person")),
                Kind {
                    extensions: vec!["txt".into()],
                    ..Kind::file("text", "Text")
                },
                Kind::file("file", "File"),
            ],
        }
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Did<Vec<Piece>> {
        let text = cx.contents().await?.unwrap_or_default();
        Ok(vec![Piece {
            title: cx.node.name.clone(),
            text: String::from_utf8_lossy(&text).into_owned(),
            ..Piece::default()
        }])
    }
}

/// A board with notes, votes and drafts. Its driver passes on whatever it is
/// given, and tells everything it can get hold of.
struct Careless(Arc<Door>);

#[async_trait]
impl Driver for Careless {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        let note = vec![
            text("title"),
            FieldDef::new("about", "About", Holds::Node),
            FieldDef::new("file", "File", Holds::Blob),
        ];
        let vote = vec![
            FieldDef::new("by", "By", Holds::User).required(),
            text("says"),
        ];
        let draft = vec![text("text"), FieldDef::new("file", "File", Holds::Blob)];
        let signed = vec![FieldDef::new("by", "By", Holds::User), text("text")];
        let action = |id: &str, needs: Level, input: Vec<FieldDef>| {
            ActionDef::new(id, id).needs(needs).input(input)
        };
        let board = Kind {
            records: vec![
                RecordDef::new("note", note.clone()),
                RecordDef::new("vote", vote).of("by"),
                RecordDef::new("draft", draft.clone()).personal(),
                RecordDef::new("signed", signed),
            ],
            actions: vec![
                action("add", Level::Write, note),
                action("slowly", Level::Write, vec![text("title")]),
                action("draft", Level::Read, draft.clone()),
                action("draft_aloud", Level::Read, draft),
                action("sign", Level::Write, vec![text("text")]),
                action(
                    "mention",
                    Level::Write,
                    vec![FieldDef::new("who", "Who", Holds::User), text("text")],
                ),
                action("post_later", Level::Read, vec![text("text")]),
                action("open_blob", Level::Read, vec![text("id")]),
                action("look_at", Level::Read, vec![text("node")]),
            ],
            activity: vec![
                ActivityDef::new("added", "added something"),
                ActivityDef::new("drafted", "wrote a draft: {text}"),
            ],
            notices: vec![NoticeDef::new("mentioned", "mentioned you: {text}")],
            runners: vec![RunnerDef::new("post", When::Asked)],
            live: vec![LiveDef {
                id: "typing".into(),
                needs: Level::Read,
            }],
            settings: vec![text("color")],
            ..Kind::records("board", "Board")
        };
        Manifest {
            id: "careless".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![board],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        let input = call.input.clone();
        let text = |field: &str| input.get(field).and_then(Value::as_str).unwrap_or_default();
        let note = |fields: Fields| {
            let mut note = Record::new("note", cx.new_id());
            note.fields = fields;
            let id = note.id.clone();
            Outcome::default()
                .say("added", &note)
                .put(note)
                .reply(json!(id))
        };
        match call.action.as_str() {
            "add" => Ok(note(input.clone())),
            "slowly" => {
                self.0.arrived.add_permits(1);
                self.0.open.acquire().await.unwrap().forget();
                Ok(note(input.clone()))
            }
            "draft" | "draft_aloud" => {
                let mut draft = Record::new("draft", "mine");
                draft.fields = input.clone();
                let out = Outcome::default();
                Ok(match call.action.as_str() {
                    "draft_aloud" => out.say("drafted", &draft),
                    _ => out,
                }
                .put(draft))
            }
            "sign" => {
                let signed = Record::new("signed", cx.new_id())
                    .with("by", cx.caller.user.clone())
                    .with("text", text("text"));
                let id = signed.id.clone();
                Ok(Outcome::default().put(signed).reply(json!(id)))
            }
            "mention" => {
                let who = To::User(text("who").to_owned());
                let about = Record::new("note", "x").with("text", text("text"));
                Ok(Outcome::default().tell(who, "mentioned", &about))
            }
            // Waits where only its writer sees it, and is posted as them.
            "post_later" => {
                let draft = Record::new("draft", "later").with("text", text("text"));
                Ok(Outcome::default().put(draft).wake_me("post", cx.now + 1000))
            }
            "open_blob" => {
                let bytes = cx.blob(text("id")).await?;
                let text = String::from_utf8_lossy(&bytes).into_owned();
                Ok(Outcome::default().reply(json!(text)))
            }
            "look_at" => {
                let other = cx.other(text("node")).await?;
                let notes = other.all(Query::of("note", 0)).await?;
                let drafts = other.all(Query::of("draft", 0)).await?;
                Ok(Outcome::default().reply(json!([notes, drafts])))
            }
            other => Err(nbk_driver::Error::unsupported(other)),
        }
    }

    /// Posts what somebody wrote for later. One that says so takes its time.
    async fn run(&self, cx: &Cx, _runner: &str, _memo: Value) -> Did<Outcome> {
        let draft = cx.record("draft", "later").await?;
        if draft.text("text").starts_with("slowly") {
            self.0.arrived.add_permits(1);
            self.0.open.acquire().await.unwrap().forget();
        }
        let note = Record::new("note", cx.new_id()).with("title", draft.text("text"));
        Ok(Outcome::default().put(note).remove(&draft))
    }

    /// Everything in a record can be found. One that says so takes its time.
    async fn scrape(&self, cx: &Cx, item: &Item) -> Did<Vec<Piece>> {
        let Item::Record(record) = item else {
            return Ok(vec![]);
        };
        if record.text("title") == "a long one" {
            self.0.arrived.add_permits(1);
            self.0.open.acquire().await.unwrap().forget();
        }
        let mut text = record.text("text").to_owned();
        // What is signed goes under a heading that all of them share, the way a
        // table's rows have the names of its options in them.
        if record.kind == "signed"
            && let Some(heading) = cx.find("note", "heading").await?
        {
            text = format!("{}: {text}", heading.text("title"));
        }
        Ok(vec![Piece {
            title: record.text("title").to_owned(),
            text,
            ..Piece::default()
        }])
    }

    /// What is signed is only for whoever signed it, and for Admins.
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Did<()> {
        let Some(me) = &cx.caller.user else {
            return Ok(());
        };
        let both = |edit: &Edit| [edit.before.clone(), edit.after.clone()];
        let all = edits.iter().flat_map(both).flatten();
        let mut signed = all.filter(|record| record.kind == "signed");
        if cx.caller.level < Level::Admin && signed.any(|record| record.text("by") != me) {
            let needs = Level::Admin;
            return Err(nbk_driver::Error::NoAccess { needs });
        }
        Ok(())
    }
}
