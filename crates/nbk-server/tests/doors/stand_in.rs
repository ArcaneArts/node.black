//! A small core in memory, to try the doors on. It follows the same access
//! rules, because those come from `nbk-core`. It keeps nothing.

use nbk_core::op::{Answer, Op, Read, Watch};
use nbk_core::*;
use nbk_driver::{Blob, Value, async_trait, json};
use std::collections::BTreeMap;
use std::io::{Cursor, Read as _};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::broadcast;

struct Node {
    name: String,
    parent: Option<NodeId>,
    folder: bool,
    /// Whose folder it is.
    owner: Option<NodeId>,
    versions: Vec<Version>,
    shares: BTreeMap<NodeId, Share>,
    rev: Rev,
    trashed: bool,
}

/// Contents, with their hash worked out once.
struct Version {
    hash: String,
    bytes: Arc<[u8]>,
}

impl From<Vec<u8>> for Version {
    fn from(bytes: Vec<u8>) -> Self {
        let (hash, bytes) = (hash(&bytes), bytes.into());
        Self { hash, bytes }
    }
}

struct Held {
    key: String,
    it: Connection,
}

#[derive(Default)]
struct State {
    nodes: BTreeMap<NodeId, Node>,
    users: BTreeMap<NodeId, User>,
    connections: Vec<Held>,
    invites: BTreeMap<String, NodeId>,
    secrets: BTreeMap<(NodeId, String), Value>,
    ways: BTreeMap<NodeId, WayIn>,
    /// Whether somebody has come yet.
    came: bool,
    blobs: BTreeMap<String, Vec<u8>>,
    /// Requests that were done, with who sent them.
    done: BTreeMap<(NodeId, String), Answer>,
    last: u64,
    /// Which node each change was about, or none if it was about who may do
    /// what. The first one is number 1.
    happened: Vec<Option<NodeId>>,
    /// Who saved something a moment after typing it.
    late: Vec<Caller>,
}

/// The core that is not one.
pub struct StandIn {
    state: Arc<Mutex<State>>,
    /// Rings when something may have happened.
    bells: broadcast::Sender<()>,
}

pub fn id(text: &str) -> NodeId {
    text.parse().expect("an ID")
}

fn name_of(user: &User) -> UserName {
    UserName {
        id: user.id.clone(),
        name: user.name.clone(),
    }
}

impl State {
    fn next(&mut self, what: &str) -> String {
        self.last += 1;
        format!("{what}{}", self.last)
    }

    fn put(&mut self, at: &str, parent: Option<&str>, name: &str, folder: bool) -> NodeId {
        let node = Node {
            name: name.into(),
            parent: parent.map(id),
            folder,
            owner: None,
            versions: Vec::new(),
            shares: BTreeMap::new(),
            rev: 1,
            trashed: false,
        };
        self.nodes.insert(id(at), node);
        id(at)
    }

    fn add_avatar(&mut self, handle: &str, name: &str, on: bool) -> NodeId {
        let user = self.put(&format!("u-{handle}"), Some("users"), handle, true);
        self.nodes.get_mut(&user).expect("just made").owner = Some(user.clone());
        let new = User {
            id: user.clone(),
            handle: handle.into(),
            name: name.into(),
            person: false,
            since: None,
            mcp: false,
            state: if on { UserState::On } else { UserState::New },
            picture: None,
            status: None,
            quiet: false,
            connects: Vec::new(),
            made: 0,
        };
        self.users.insert(user.clone(), new);
        user
    }

    /// The node and everything above it, from the top.
    fn way(&self, node: &NodeId) -> Vec<NodeId> {
        let (mut out, mut at) = (Vec::new(), Some(node.clone()));
        while let Some(next) = at {
            at = self.nodes.get(&next).and_then(|node| node.parent.clone());
            out.push(next);
        }
        out.reverse();
        out
    }

    fn level(&self, caller: &Caller, node: &NodeId) -> Option<Level> {
        let way = self.way(node);
        let spots = way.iter().map(|one| {
            let node = &self.nodes[one];
            let gate = match &node.owner {
                Some(owner) => Gate::Personal { owner },
                None => Gate::Open,
            };
            let (shares, holds_nodes) = (&node.shares, node.folder);
            Spot {
                shares,
                gate,
                holds_nodes,
            }
        });
        let level = Reach::walk(spots, &caller.user)?.here.level(1);
        let through = caller.connection.as_ref();
        let through = through.and_then(|id| self.connections.iter().find(|c| c.it.id == *id));
        match through {
            Some(c) => c.it.limits.cap(level, &way),
            None => level,
        }
    }

    fn find(&self, caller: &Caller, target: &Target, needs: Level) -> Result<NodeId> {
        let no = Err(Error::NoAccess { needs });
        let found = match target {
            Target::Ref(at) => at.node.clone(),
            Target::Path(path) => {
                let mut at = id("top");
                for name in path.names() {
                    let mut inside = self.nodes.iter();
                    let next = inside.find(|(_, node)| {
                        node.parent.as_ref() == Some(&at) && node.name == *name && !node.trashed
                    });
                    match next {
                        Some((next, _)) => at = next.clone(),
                        None if self.level(caller, &at).is_none() => return no,
                        None => return Err(Error::not_found(path.to_string())),
                    }
                }
                at
            }
        };
        if !self.nodes.contains_key(&found) {
            return Err(Error::not_found(target.to_string()));
        }
        match self.level(caller, &found) {
            Some(level) if level >= needs => Ok(found),
            _ => no,
        }
    }

    /// The way to a node, from the highest folder that somebody can open.
    fn above(&self, caller: &Caller, at: &NodeId) -> Vec<Crumb> {
        let way = self.way(at).into_iter().filter(|one| one != at);
        let way = way.skip_while(|one| self.level(caller, one).is_none());
        let crumb = |one: NodeId| Crumb {
            name: self.nodes[&one].name.clone(),
            r#ref: one.into(),
        };
        way.map(crumb).collect()
    }

    fn entry(&self, caller: &Caller, at: &NodeId) -> Entry {
        let node = &self.nodes[at];
        let level = self.level(caller, at);
        let bytes = node.versions.last().map(|all| all.bytes.len() as u64);
        Entry {
            r#ref: at.clone().into(),
            name: node.name.clone(),
            kind: if node.folder { "folder" } else { "file" }.into(),
            holds_nodes: node.folder,
            level,
            above: self.above(caller, at),
            rev: level.map(|_| node.rev),
            inside: None,
            bytes: bytes.filter(|_| level.is_some()),
            hash: None,
            total: None,
            made: None,
            changed: None,
            changed_by: None,
            limited: false,
            link: None,
            look: None,
            filled: None,
            trashed: None,
            facts: Default::default(),
            away: None,
        }
    }

    fn user(&self, text: &str) -> Result<User> {
        let mut all = self.users.values();
        let found = all.find(|user| user.handle == text || user.id.as_str() == text);
        found.cloned().ok_or_else(|| Error::not_found(text))
    }

    fn keep(&mut self, bytes: Vec<u8>) -> Blob {
        let blob = Blob {
            id: hash(&bytes),
            bytes: bytes.len() as u64,
        };
        self.blobs.insert(blob.id.clone(), bytes);
        blob
    }

    fn connect(&mut self, user: &NodeId, new: Admit, by: &NodeId) -> (Connection, String) {
        let key = self.next("key-");
        let connection = Connection {
            id: self.next("c"),
            user: name_of(&self.users[user]),
            name: new.name,
            kind: new.kind,
            limits: new.limits,
            made_by: name_of(&self.users[by]),
            made: 0,
            used: None,
            until: new.until,
            on: true,
            fingerprint: None,
        };
        let (key, it) = (key, connection.clone());
        self.connections.push(Held {
            key: key.clone(),
            it,
        });
        (connection, key)
    }

    fn bytes(
        &mut self,
        sent: Option<Vec<u8>>,
        text: Option<String>,
        blob: Option<String>,
    ) -> Result<Option<Vec<u8>>> {
        match (sent, text, blob) {
            (Some(bytes), ..) => Ok(Some(bytes)),
            (_, Some(text), _) => Ok(Some(text.into_bytes())),
            (_, _, Some(blob)) => {
                let found = self.blobs.get(&blob).cloned();
                found.map(Some).ok_or_else(|| Error::not_found("this blob"))
            }
            _ => Ok(None),
        }
    }

    fn contents(&self, caller: &Caller, read: Read) -> Result<(Contents, Bytes)> {
        let at = self.find(caller, &read.r#ref, Level::Read)?;
        let node = &self.nodes[&at];
        if let Some(other) = read.r#as {
            return Err(Error::unsupported(format!("{} as {other}", node.name)));
        }
        let rev = read.rev.unwrap_or(node.versions.len() as Rev);
        let version = usize::try_from(rev - 1)
            .ok()
            .and_then(|at| node.versions.get(at));
        let all = version.ok_or_else(|| Error::not_found("this version"))?;
        let size = all.bytes.len() as u64;
        let to = read.to.unwrap_or(size).min(size);
        let from = read.from.unwrap_or(0).min(to);
        let mut part = Cursor::new(all.bytes.clone());
        part.set_position(from);
        let contents = Contents {
            name: node.name.clone(),
            rev: Some(rev),
            blob: Some(Blob {
                id: all.hash.clone(),
                bytes: size,
            }),
            bytes: Some(to - from),
            text: None,
        };
        Ok((contents, Box::new(part.take(to - from))))
    }

    fn act(&mut self, caller: &Caller, op: Op, sent: Option<Vec<u8>>) -> Result<Answer> {
        Ok(match op {
            Op::Get(it) => {
                let at = self.find(caller, &it.r#ref, Level::Read)?;
                Answer::Get(self.entry(caller, &at))
            }
            Op::List(it) => {
                let at = self.find(caller, &it.r#ref, Level::Read)?;
                let inside = self.nodes.iter();
                let inside = inside.filter(|(_, n)| n.parent.as_ref() == Some(&at) && !n.trashed);
                let items = inside.map(|(id, _)| self.entry(caller, id)).collect();
                Answer::List(Page { items, next: None })
            }
            Op::Create(it) => {
                let folder = self.find(caller, &it.r#in, Level::Write)?;
                check_name(&it.name)?;
                let key = name_key(&it.name);
                let taken =
                    |n: &&Node| n.parent.as_ref() == Some(&folder) && name_key(&n.name) == key;
                if let Some(there) = self.nodes.values().find(taken) {
                    let name = there.name.clone();
                    return Err(Error::Taken { name });
                }
                let is_folder = it.kind.as_deref() == Some("folder");
                if is_folder && sent.is_some() {
                    return Err(Error::bad_input("kind", "a folder has no contents"));
                }
                let bytes = self.bytes(sent, it.text, it.blob)?;
                let new = self.next("n");
                let new = self.put(&new, Some(folder.as_str()), &it.name, is_folder);
                if !is_folder {
                    let node = self.nodes.get_mut(&new).expect("just made");
                    node.versions.push(bytes.unwrap_or_default().into());
                }
                self.happened.push(Some(new.clone()));
                let entry = self.entry(caller, &new);
                let reply = Value::Null;
                Answer::Create(Made { entry, reply })
            }
            Op::Write(it) => {
                let at = self.find(caller, &it.r#ref, Level::Write)?;
                let bytes = self.bytes(sent, it.text, it.blob)?;
                let bytes = bytes.ok_or_else(|| Error::bad_input("text", "is required"))?;
                let node = self.nodes.get_mut(&at).expect("found");
                if it.base.is_some_and(|base| base != node.rev) {
                    let (what, current) = (node.name.clone(), Some(node.rev));
                    return Err(Error::Conflict { what, current });
                }
                node.versions.push(bytes.into());
                node.rev += 1;
                self.happened.push(Some(at.clone()));
                Answer::Write(self.entry(caller, &at))
            }
            Op::Upload(_) => Answer::Upload(self.keep(sent.unwrap_or_default())),
            Op::Read(it) => {
                let (mut contents, mut bytes) = self.contents(caller, it)?;
                let mut text = String::new();
                let read = bytes.read_to_string(&mut text);
                contents.text = read.is_ok().then_some(text);
                Answer::Read(contents)
            }
            Op::Trash(it) => {
                let at = self.find(caller, &it.r#ref, Level::Write)?;
                self.nodes.get_mut(&at).expect("found").trashed = true;
                Answer::Trash(Done {})
            }
            Op::Share(it) => {
                let at = self.find(caller, &it.r#ref, Level::Admin)?;
                let user = self.user(&it.user)?.id;
                let share = Share {
                    level: it.level,
                    only_here: it.only_here,
                    until: it.until,
                };
                let node = self.nodes.get_mut(&at).expect("found");
                node.shares.insert(user, share);
                self.happened.push(None);
                let node = &self.nodes[&at];
                Answer::Share(Access {
                    r#ref: at.into(),
                    rev: node.rev,
                    users: Vec::new(),
                    limited: false,
                    kept_out: Vec::new(),
                    asked: Vec::new(),
                    links: Vec::new(),
                })
            }
            Op::GetMe(_) => {
                let through = self.connections.iter();
                let mut through = through.filter(|c| Some(&c.it.id) == caller.connection.as_ref());
                Answer::GetMe(Me {
                    user: self.users[&caller.user].clone(),
                    through: through.next().map(|c| c.it.clone()),
                    really: caller
                        .really
                        .as_ref()
                        .map(|user| name_of(&self.users[user])),
                    top: Crumb {
                        r#ref: id("top").into(),
                        name: "/".into(),
                    },
                    level: self.level(caller, &id("top")),
                    users: id("users").into(),
                    unseen: 0,
                    // What the door heard, to see that it passes it on.
                    zone: caller.zone.clone().unwrap_or_else(|| "UTC".into()),
                    zone_chosen: false,
                    ssh: None,
                })
            }
            Op::Connections(_) => {
                let all = self.connections.iter();
                let own = all.filter(|c| c.it.user.id == caller.user);
                Answer::Connections(own.map(|c| c.it.clone()).collect())
            }
            Op::Connect(it) => {
                let new = Admit {
                    name: it.name,
                    kind: it.kind,
                    limits: Limits {
                        level: it.level.unwrap_or(Level::Admin),
                        only: None,
                    },
                    until: it.until,
                };
                let user = match it.user {
                    Some(user) => self.user(&user)?.id,
                    None => caller.user.clone(),
                };
                if user != caller.user && self.ways.contains_key(&user) {
                    let needs = Level::Admin;
                    return Err(Error::NoAccess { needs });
                }
                let (connection, key) = self.connect(&user, new, &caller.user);
                Answer::Connect(Connected { connection, key })
            }
            Op::SetConnection(it) => {
                let mut all = self.connections.iter_mut();
                let own = all.find(|c| c.it.id == it.id && c.it.user.id == caller.user);
                let own = own.ok_or_else(|| Error::not_found("this connection"))?;
                own.it.on = it.on.unwrap_or(own.it.on);
                Answer::SetConnection(own.it.clone())
            }
            other => return Err(Error::unsupported(format!("{} here", other.about().id))),
        })
    }
}

fn hash(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(bytes);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

impl State {
    fn whose(&self, has: impl Fn(&WayIn) -> bool) -> Result<User> {
        let mut all = self.ways.iter();
        let found = all.find(|(_, way)| has(way));
        let (user, _) = found.ok_or(Error::SignedOut)?;
        Ok(self.users[user].clone())
    }
}

impl StandIn {
    /// Another invitation for somebody who came before.
    pub fn invite(&self, handle: &str, code: &str) {
        let user = id(&format!("u-{handle}"));
        self.state().invites.insert(code.into(), user);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("nobody panicked")
    }

    /// Sam runs it. Dana can write in `/projects`. Claude is an avatar that can
    /// read there. Everybody has an invitation, `invite-sam` and so on.
    pub fn organization() -> Self {
        let mut state = State::default();
        state.put("top", None, "", true);
        state.put("users", Some("top"), "avatars", true);
        state.put("projects", Some("top"), "projects", true);
        state.put("legal", Some("top"), "legal", true);
        for (handle, name) in [("sam", "Sam"), ("dana", "Dana")] {
            let user = state.add_avatar(handle, name, false);
            state.invites.insert(format!("invite-{handle}"), user);
        }
        state.add_avatar("claude", "Claude", true);
        for (at, user, level) in [
            ("top", "u-sam", Level::Admin),
            ("projects", "u-dana", Level::Write),
            ("projects", "u-claude", Level::Read),
        ] {
            let share = Share {
                level,
                only_here: false,
                until: None,
            };
            let node = state.nodes.get_mut(&id(at)).expect("just made");
            node.shares.insert(id(user), share);
        }
        for (at, folder, name, bytes) in [
            ("readme", "projects", "README.md", &b"# Launch\n"[..]),
            ("contract", "legal", "contract.md", b"secret"),
        ] {
            state.put(at, Some(folder), name, false);
            let node = state.nodes.get_mut(&id(at)).expect("just made");
            node.versions.push(bytes.to_vec().into());
        }
        Self {
            state: Arc::new(Mutex::new(state)),
            bells: broadcast::Sender::new(16),
        }
    }

    /// A key for a user, without signing in.
    pub fn key(&self, handle: &str, kind: ConnectionKind) -> String {
        let mut state = self.state();
        let user = state.user(handle).expect("there is such a user").id;
        let new = Admit {
            name: "A test".into(),
            kind,
            limits: Limits::NONE,
            until: None,
        };
        state.connect(&user, new, &user).1
    }

    /// Puts a file somewhere, whoever may.
    pub fn file(&self, folder: &str, name: &str, bytes: &[u8]) -> NodeId {
        let mut state = self.state();
        let new = state.next("n");
        let new = state.put(&new, Some(folder), name, false);
        let node = state.nodes.get_mut(&new).expect("just made");
        node.versions.push(bytes.to_vec().into());
        new
    }

    /// Gives somebody another level on a node, or none, and tells nobody. This is
    /// how it looks when access ends by the clock.
    pub fn quietly(&self, node: &str, user: &str, level: Option<Level>) {
        let mut state = self.state();
        let user = id(&format!("u-{user}"));
        let shares = &mut state.nodes.get_mut(&id(node)).expect("a node").shares;
        shares.remove(&user);
        if let Some(level) = level {
            let share = Share {
                level,
                only_here: false,
                until: None,
            };
            shares.insert(user, share);
        }
    }

    /// Who saved something a moment after typing it, one after the other.
    pub fn late(&self) -> Vec<Caller> {
        self.state().late.clone()
    }

    /// How often anything with this name was made.
    pub fn count(&self, name: &str) -> usize {
        let state = self.state();
        state.nodes.values().filter(|n| n.name == name).count()
    }
}

#[async_trait]
impl Core for StandIn {
    async fn run(&self, caller: &Caller, request: Request) -> Result<Answer> {
        {
            let state = self.state();
            let through = caller.connection.as_ref();
            let mut all = state.connections.iter();
            if through.is_some_and(|id| !all.any(|c| c.it.id == *id && c.it.on)) {
                return Err(Error::SignedOut);
            }
        }
        self.send_or_run(caller, request, None)
    }

    async fn send(&self, caller: &Caller, request: Request, mut bytes: Bytes) -> Result<Answer> {
        let mut all = Vec::new();
        bytes
            .read_to_end(&mut all)
            .map_err(|e| Error::broken(e.to_string()))?;
        self.send_or_run(caller, request, Some(all))
    }

    async fn write_late(
        &self,
        caller: &Caller,
        write: op::Write,
        id: String,
        bytes: Bytes,
    ) -> Result<Entry> {
        let request = Request {
            op: write.into(),
            id: Some(id),
        };
        let Answer::Write(entry) = self.send(caller, request, bytes).await? else {
            panic!("the answer of something else");
        };
        self.state().late.push(caller.clone());
        Ok(entry)
    }

    async fn open(&self, caller: &Caller, read: Read) -> Result<(Contents, Bytes)> {
        self.state().contents(caller, read)
    }

    /// Every file here speaks a protocol of its own, and says back what it heard.
    /// A header `say` is what it wants to have in the answer.
    async fn answer(
        &self,
        caller: &Caller,
        node: &Target,
        mut ask: nbk_driver::Ask,
    ) -> Result<nbk_driver::Answer> {
        let at = self.state().find(caller, node, Level::Read)?;
        if self.state().nodes[&at].folder {
            return Err(Error::unsupported(format!("requests to {node}")));
        }
        let (mut bytes, mut piece) = (0, vec![0; 64 << 10]);
        loop {
            let read = tokio::io::AsyncReadExt::read(&mut ask.body.from, &mut piece).await;
            match read.map_err(|e| Error::bad_input("body", e.to_string()))? {
                0 => break,
                some => bytes += some,
            }
        }
        let headers: BTreeMap<_, _> = ask.headers.into_iter().collect();
        let mut says = vec![("content-type".into(), "application/x-git-heard".into())];
        if let Some((name, value)) = headers.get("say").and_then(|say| say.split_once(": ")) {
            says.push((name.into(), value.into()));
        }
        let heard = json!({
            "node": at, "by": caller.user, "method": ask.method, "path": ask.path,
            "query": ask.query, "headers": headers, "bytes": bytes,
        });
        Ok(nbk_driver::Answer {
            status: 200,
            headers: says,
            body: nbk_driver::Body::of(heard.to_string()),
        })
    }

    async fn watch(&self, caller: &Caller, watch: Watch) -> Result<Box<dyn Events>> {
        let state = self.state();
        for at in &watch.on {
            state.find(caller, at, Level::Read)?;
        }
        let newest = state.happened.len() as i64;
        Ok(Box::new(Watching {
            state: self.state.clone(),
            caller: caller.clone(),
            bells: self.bells.subscribe(),
            told: watch.after.unwrap_or(newest),
        }))
    }
}

impl StandIn {
    fn send_or_run(
        &self,
        caller: &Caller,
        request: Request,
        sent: Option<Vec<u8>>,
    ) -> Result<Answer> {
        let mut state = self.state();
        let once = request.id.map(|id| (caller.user.clone(), id));
        if let Some(before) = once.as_ref().and_then(|once| state.done.get(once)) {
            return Ok(before.clone());
        }
        let answer = state.act(caller, request.op, sent)?;
        let _ = self.bells.send(());
        if let Some(once) = once {
            state.done.insert(once, answer.clone());
        }
        Ok(answer)
    }
}

/// Somebody who watches everything they can open.
struct Watching {
    state: Arc<Mutex<State>>,
    caller: Caller,
    bells: broadcast::Receiver<()>,
    told: i64,
}

/// Whoever missed more than this has to ask again for everything.
pub const CATCH_UP: i64 = 100;

#[async_trait]
impl Events for Watching {
    async fn next(&mut self) -> Option<Event> {
        loop {
            {
                let state = self.state.lock().expect("nobody panicked");
                let mut all = state.connections.iter();
                let on = |c: &Held| Some(&c.it.id) == self.caller.connection.as_ref() && c.it.on;
                if !all.any(on) {
                    return None;
                }
                let newest = state.happened.len() as i64;
                if newest - self.told > CATCH_UP {
                    self.told = newest;
                    return Some(Event::Behind);
                }
                while self.told < newest {
                    let at = &state.happened[self.told as usize];
                    self.told += 1;
                    let Some(at) = at else {
                        return Some(Event::Access);
                    };
                    if state.level(&self.caller, at).is_some() {
                        return Some(changed(self.told, at, &state.nodes[at]));
                    }
                }
            }
            if let Err(broadcast::error::RecvError::Closed) = self.bells.recv().await {
                return None;
            }
        }
    }
}

fn changed(number: i64, at: &NodeId, node: &Node) -> Event {
    let it = Happened {
        change: Some(number),
        r#ref: at.clone().into(),
        name: node.name.clone(),
        who: Who {
            user: None,
            through: None,
            really: None,
            name: None,
        },
        at: 0,
        what: What::Contents,
        rev: Some(node.rev),
        said: Vec::new(),
        can_undo: false,
    };
    let parent = node.parent.clone();
    let it = Box::new(it);
    Event::Changed {
        it,
        parent,
        from: None,
    }
}

#[async_trait]
impl Accounts for StandIn {
    async fn enter_by_ssh_key(&self, _fingerprint: &str, _proven: bool) -> Result<Caller> {
        Err(Error::SignedOut)
    }

    fn is_in_call(&self, _: &Seat) -> bool {
        false
    }

    async fn enter(&self, key: &str, act_as: Option<&str>) -> Result<Caller> {
        let state = self.state();
        let mut all = state.connections.iter();
        let found = all.find(|c| c.key == key).ok_or(Error::SignedOut)?;
        if !found.it.on {
            return Err(Error::CutOff);
        }
        let user = found.it.user.id.clone();
        let connection = Some(found.it.id.clone());
        let mut caller = Caller {
            user,
            connection,
            really: None,
            zone: None,
            proved: None,
        };
        if let Some(other) = act_as {
            let ai = found.it.kind == ConnectionKind::Mcp;
            if ai || state.level(&caller, &id("top")) != Some(Level::Admin) {
                let needs = Level::Admin;
                return Err(Error::NoAccess { needs });
            }
            let other = state.user(other)?.id;
            caller.really = Some(std::mem::replace(&mut caller.user, other));
        }
        Ok(caller)
    }

    async fn open_link(&self, _: &str) -> Result<Caller> {
        Err(Error::SignedOut)
    }

    async fn account(&self, handle: &str) -> Result<User> {
        self.state().user(handle)
    }

    async fn invited(&self, code: &str) -> Result<User> {
        let state = self.state();
        let user = state.invites.get(code);
        let user = user.ok_or(Error::SignedOut)?;
        Ok(state.users[user].clone())
    }

    async fn is_new(&self) -> bool {
        !self.state().came
    }

    async fn begin(&self, code: &str, organization: &str, person: &str) -> Result<User> {
        let mut state = self.state();
        let user = state.invites.get(code).cloned();
        let user = user.ok_or(Error::SignedOut)?;
        if state.came {
            return Err(Error::refused("somebody has signed in here already"));
        }
        state.nodes.get_mut(&id("top")).expect("the top").name = organization.into();
        let user = state.users.get_mut(&user).expect("invited");
        user.name = person.into();
        Ok(user.clone())
    }

    async fn accept(&self, code: &str, change: ChangeWayIn) -> Result<User> {
        let mut state = self.state();
        let user = state.invites.get(code).cloned();
        let user = user.ok_or(Error::SignedOut)?;
        let mut way = match state.users[&user].state {
            UserState::New => WayIn::default(),
            _ => state.ways.get(&user).cloned().unwrap_or_default(),
        };
        change(&mut way)?;
        state.invites.remove(code);
        state.ways.insert(user.clone(), way);
        state.came = true;
        let user = state.users.get_mut(&user).expect("invited");
        user.state = UserState::On;
        Ok(user.clone())
    }

    async fn admit(&self, user: &UserId, new: Admit) -> Result<(Connection, String)> {
        Ok(self.state().connect(user, new, user))
    }

    async fn way_in(&self, user: &UserId) -> Result<WayIn> {
        Ok(self.state().ways.get(user).cloned().unwrap_or_default())
    }

    async fn change_way_in(&self, user: &UserId, change: ChangeWayIn) -> Result<()> {
        let mut state = self.state();
        let mut way = state.ways.get(user).cloned().unwrap_or_default();
        let before = way.opens();
        change(&mut way)?;
        if before && !way.opens() && *user == id("u-sam") {
            return Err(Error::refused("Tidewater needs at least one Admin"));
        }
        state.ways.insert(user.clone(), way);
        Ok(())
    }

    async fn with_way_in(&self, id: &str) -> Result<User> {
        self.state().whose(|way| way.id == id)
    }

    async fn with_code(&self, hash: &str) -> Result<User> {
        self.state()
            .whose(|way| way.codes.iter().any(|one| one == hash))
    }

    async fn secret(&self, user: &UserId, name: &str) -> Result<Value> {
        let state = self.state();
        let found = state.secrets.get(&(user.clone(), name.into()));
        Ok(found.cloned().unwrap_or_default())
    }

    async fn set_secret(&self, user: &UserId, name: &str, value: Value) -> Result<()> {
        let mut state = self.state();
        state.secrets.insert((user.clone(), name.into()), value);
        Ok(())
    }
}
