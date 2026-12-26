//! A server in memory. It follows the rules of the operations as simply as
//! possible, and keeps everything it ever had, so a test can look for it.

use crate::Server;
use crate::cache::hash_of;
use nbk_core::op::{self, Answer, Op};
use nbk_core::*;
use nbk_driver::{Change, Fields, Kind, Manifest, Record, RecordDef, Value};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Cursor, Read};
use std::sync::{Arc, Mutex, MutexGuard};

pub const TOP: &str = "top";

#[derive(Debug, Clone)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub name: String,
    pub kind: String,
    pub holds: bool,
    pub rev: Rev,
    /// Every version, with the revision that made it.
    pub versions: Vec<(Rev, String)>,
    pub inside: Rev,
    pub records: BTreeMap<(String, String), (Rev, Fields)>,
    pub removed: BTreeMap<(String, String), (Rev, Fields)>,
    pub trashed: Option<(UserId, Time)>,
    pub limited: bool,
    pub shares: BTreeMap<NodeId, Share>,
}

impl Node {
    pub fn hash(&self) -> Option<&String> {
        self.versions.last().map(|(_, hash)| hash)
    }
}

#[derive(Clone)]
struct Done {
    node: NodeId,
    /// The folder it was in before, if it was moved.
    from: Option<NodeId>,
    what: What,
    by: UserId,
    /// A number that no other change ever has.
    mark: u64,
}

/// The whole server.
#[derive(Default, Clone)]
pub struct World {
    pub nodes: BTreeMap<NodeId, Node>,
    pub blobs: HashMap<String, Vec<u8>>,
    changes: Vec<Done>,
    /// How many changes there ever were, also the ones that a backup does not
    /// have.
    ever: u64,
    /// How often it started.
    starts: u64,
    requests: HashMap<(UserId, String), Answer>,
    /// Blobs that somebody uploaded, by user. They do not survive a restart.
    uploads: BTreeSet<(UserId, String)>,
    parts: HashMap<(UserId, String), Vec<u8>>,
    /// The changes after which what a user can open was different.
    access: Vec<(i64, UserId)>,
    /// The changes after which somebody else could open less of what a user can.
    closed: Vec<(i64, UserId)>,
    /// Who lost access to something, and after which change.
    lost: Vec<(i64, UserId)>,
    /// Who ever wrote or could read contents and values, also those that a backup does
    /// not have.
    readers: BTreeMap<String, BTreeSet<UserId>>,
    /// What ever was in which node. Whoever is let in there can read all of it.
    ever_in: BTreeSet<(NodeId, String)>,
    /// Whether it was put back, and nobody said yet that everything may go back.
    is_older: bool,
    /// Who can open what again only because the server was put back, and with which start.
    back_in: BTreeMap<(UserId, NodeId), u64>,
    /// What somebody can read because the server was put back, and never could before.
    pub leaks: Vec<String>,
    /// Whole merges that arrived, and the ones that were done twice.
    merges: BTreeSet<String>,
    pub twice: Vec<String>,
    /// Bytes that arrived in parts, and bytes that were read.
    pub sent: u64,
    pub read: u64,
    /// Contents that somebody wrote on another server, by node. Nobody has read them,
    /// so only a mark goes out for them.
    pub unread: BTreeSet<(NodeId, String)>,
    /// Every value a record ever had.
    pub values: BTreeSet<(NodeId, String, String, String, String)>,
    /// The other computers in the same network, if there is one.
    pub room: Option<super::near::Room>,
    pub now: Time,
}

pub fn id(text: &str) -> NodeId {
    text.parse().unwrap()
}

pub fn manifest() -> Manifest {
    use nbk_driver::{ActionDef, FieldDef, Holds, SyncWay};
    let folder = Kind {
        holds_nodes: true,
        ..Kind::new("folder", "Folder", SyncWay::Records)
    };
    let field = |id: &str, holds| FieldDef::new(id, id, holds);
    let fields = vec![
        field("title", Holds::Text),
        field("start", Holds::Number).indexed(),
        field("place", Holds::Text),
        field("file", Holds::Blob),
    ];
    let calendar = Kind {
        extensions: vec!["cal".into()],
        records: vec![RecordDef::new("event", fields)],
        actions: vec![
            ActionDef::new("tidy", "Tidy"),
            ActionDef::new("restart", "Restart").outside(),
        ],
        ..Kind::records("calendar", "Calendar")
    };
    Manifest {
        id: "test".into(),
        kinds: vec![folder, Kind::file("file", "File"), calendar],
        ..Manifest::default()
    }
}

fn wrong(field: &str) -> Error {
    Error::bad_input(field, "upload it first")
}

impl World {
    pub fn new(people: &[&str]) -> Self {
        let mut world = Self::default();
        world.make(None, TOP, "", "folder", &id("system"));
        for one in people {
            world.share(TOP, one, Some(Level::Write));
        }
        world
    }

    /// Makes something without asking anybody.
    pub fn make(&mut self, parent: Option<&str>, node: &str, name: &str, kind: &str, by: &UserId) {
        let new = Node {
            parent: parent.map(id),
            name: name.into(),
            kind: kind.into(),
            holds: kind == "folder",
            rev: 1,
            versions: vec![],
            inside: 0,
            records: BTreeMap::new(),
            removed: BTreeMap::new(),
            trashed: None,
            limited: false,
            shares: BTreeMap::new(),
        };
        self.nodes.insert(id(node), new);
        self.did(&id(node), What::Made, by);
    }

    fn did(&mut self, node: &NodeId, what: What, by: &UserId) {
        self.now += 1000;
        let (node, by) = (node.clone(), by.clone());
        self.ever += 1;
        let mark = self.ever;
        self.changes.push(Done {
            node,
            from: None,
            what,
            by,
            mark,
        });
    }

    fn last(&self) -> i64 {
        self.changes.len() as i64
    }

    pub fn way(&self, node: &NodeId) -> Vec<NodeId> {
        let mut way = vec![node.clone()];
        while let Some(parent) = self
            .nodes
            .get(&way[way.len() - 1])
            .and_then(|n| n.parent.clone())
        {
            way.push(parent);
        }
        way.reverse();
        way
    }

    pub fn level(&self, user: &UserId, node: &NodeId) -> Option<Level> {
        let way = self.way(node);
        let spots = way.iter().map(|id| {
            let node = &self.nodes[id];
            Spot {
                shares: &node.shares,
                gate: if node.limited {
                    Gate::Limited
                } else {
                    Gate::Open
                },
                holds_nodes: node.holds,
            }
        });
        Reach::walk(spots, user)?.here.level(self.now)
    }

    pub fn was_moved(&self, node: &NodeId) -> bool {
        let moved = |done: &Done| done.node == *node && done.what == What::Place;
        self.changes.iter().any(moved)
    }

    pub fn is_limited(&self, node: &NodeId) -> bool {
        self.nodes.get(node).is_some_and(|node| node.limited)
    }

    pub fn is_trashed(&self, node: &NodeId) -> bool {
        self.way(node)
            .iter()
            .any(|id| self.nodes[id].trashed.is_some())
    }

    fn openable(&self, user: &UserId) -> BTreeMap<NodeId, Level> {
        let level = |id: &NodeId| Some((id.clone(), self.level(user, id)?));
        self.nodes.keys().filter_map(level).collect()
    }

    /// Everybody who has anything, to notice when that changes.
    fn everyone(&self) -> BTreeMap<UserId, BTreeMap<NodeId, Level>> {
        let shares = self.nodes.values().flat_map(|node| node.shares.keys());
        let users: BTreeSet<UserId> = shares.cloned().collect();
        users
            .into_iter()
            .map(|u| (u.clone(), self.openable(&u)))
            .collect()
    }

    fn note_access(&mut self, before: BTreeMap<UserId, BTreeMap<NodeId, Level>>) {
        self.note_readers();
        let after = self.everyone();
        for user in before
            .keys()
            .chain(after.keys())
            .cloned()
            .collect::<BTreeSet<_>>()
        {
            if before.get(&user) == after.get(&user) {
                continue;
            }
            self.access.push((self.last(), user.clone()));
            let nothing = BTreeMap::new();
            let had = before.get(&user).unwrap_or(&nothing);
            let has = after.get(&user).unwrap_or(&nothing);
            let lost: Vec<_> = had.keys().filter(|id| !has.contains_key(*id)).collect();
            if !lost.is_empty() {
                self.lost.push((self.last(), user.clone()));
            }
            let sees = |all: &BTreeMap<NodeId, Level>| lost.iter().any(|id| all.contains_key(*id));
            for (other, all) in before.iter().chain(&after) {
                if *other != user && sees(all) {
                    self.closed.push((self.last(), other.clone()));
                }
            }
            if self.is_older && has.keys().any(|id| !had.contains_key(id)) {
                // Somebody decided that, so it is nobody's mistake.
                self.nobody_minds_that(&user);
            }
        }
    }

    /// From now on somebody may read whatever comes back.
    pub fn nobody_minds_that(&mut self, user: &UserId) {
        for readers in self.readers.values_mut() {
            readers.insert(user.clone());
        }
        self.back_in.retain(|(one, _), _| one != user);
    }

    /// Who lost access to something after the change that a device heard of last. All
    /// of them, if that is not a change of this server any more.
    pub fn lost_since(&self, number: i64, mark: Option<&str>) -> Vec<UserId> {
        let ours = mark == Some(&*self.stands_for(number));
        let since = self.lost.iter().filter(|(at, _)| !ours || *at > number);
        since.map(|(_, user)| user.clone()).collect()
    }

    /// Everybody who can read a node.
    fn readers_of(&self, node: &NodeId) -> BTreeSet<UserId> {
        let shares = self.nodes.values().flat_map(|node| node.shares.keys());
        let users: BTreeSet<UserId> = shares.cloned().collect();
        let can = |user: &UserId| self.level(user, node).is_some();
        users.into_iter().filter(can).collect()
    }

    /// Everybody who can open a node may read this, for what is only on a device when
    /// the server is put back.
    pub fn readable_in(&mut self, node: &NodeId, what: &str) {
        self.ever_in.insert((node.clone(), what.to_owned()));
        if self.nodes.contains_key(node) {
            let readers = self.readers_of(node);
            self.readers
                .entry(what.to_owned())
                .or_default()
                .extend(readers);
        }
    }

    /// Everything that ever was in these nodes.
    pub fn ever_in(&self, nodes: &[NodeId]) -> Vec<String> {
        let all = self.ever_in.iter().filter(|(node, _)| nodes.contains(node));
        all.map(|(_, what)| what.clone()).collect()
    }

    /// Somebody puts this somewhere now, and shows it to everybody there. But not to those
    /// who are only there because the server was put back, unless it is new and their
    /// device knew that when it last heard that the server `started`: then it goes out as
    /// always.
    pub fn shown_in(&mut self, node: &NodeId, what: &str, started: Option<&str>) {
        let started = started.and_then(|started| started.parse().ok());
        let started: u64 = started.unwrap_or(0);
        let before = self.readers.get(what).cloned();
        self.readable_in(node, what);
        let back_in = &self.back_in;
        let nobody_knew = |user: &UserId| {
            let since = back_in.get(&(user.clone(), node.clone()));
            since.is_some_and(|since| match &before {
                Some(before) => !before.contains(user),
                None => started < *since,
            })
        };
        if let Some(readers) = self.readers.get_mut(what) {
            readers.retain(|user| !nobody_knew(user));
        }
    }

    /// Remembers who can read what is here now.
    fn note_readers(&mut self) {
        let mut all: Vec<(NodeId, String)> = self.ever_in.iter().cloned().collect();
        for (id, node) in &self.nodes {
            all.extend(
                node.versions
                    .iter()
                    .map(|(_, hash)| (id.clone(), hash.clone())),
            );
        }
        let values = self.values.iter();
        all.extend(values.map(|(node, .., value)| (node.clone(), value.clone())));
        for (node, what) in all {
            self.readable_in(&node, &what);
        }
    }

    /// Somebody writes something to a node. If it is from before the server was put
    /// back, nobody may read it now who never could.
    fn look_who_reads(&mut self, node: &NodeId, what: &str, by: &UserId) {
        // Two people wrote this by themselves, and it says nothing about either.
        if what == hash_of(b"the same everywhere") {
            return;
        }
        if let Some(could) = self.readers.get(what).filter(|_| self.is_older) {
            let new = self.readers_of(node);
            // Only those who are in again because of that. For everybody else it is as always:
            // two folders with one name become one, and a move can be taken back.
            let way = self.way(node);
            let is_back = |user: &UserId| {
                let mut at = way.iter().map(|up| (user.clone(), up.clone()));
                at.any(|at| self.back_in.contains_key(&at))
            };
            let new = new.difference(could).filter(|one| *one != by);
            let new: Vec<_> = new.filter(|one| is_back(one)).collect();
            if !new.is_empty() {
                let way = self.way(node);
                let leak = format!("{new:?} can read {what} in {way:?}, and could not before");
                self.leaks.push(leak);
            }
        }
        self.wrote(what, by);
        self.readable_in(node, what);
    }

    /// Whoever wrote something knows it.
    pub fn wrote(&mut self, what: &str, by: &UserId) {
        let readers = self.readers.entry(what.to_owned()).or_default();
        readers.insert(by.clone());
    }

    /// Somebody looked at who can open what, and let it all go back.
    pub fn nobody_minds(&mut self) {
        self.is_older = false;
        self.back_in.clear();
    }

    /// Gives somebody access to a node, or takes it away.
    pub fn share(&mut self, node: &str, user: &str, level: Option<Level>) {
        let before = self.everyone();
        let shares = &mut self.nodes.get_mut(&id(node)).unwrap().shares;
        match level {
            Some(level) => shares.insert(
                id(user),
                Share {
                    level,
                    only_here: false,
                    until: None,
                },
            ),
            None => shares.remove(&id(user)),
        };
        self.nodes.get_mut(&id(node)).unwrap().rev += 1;
        self.did(&id(node), What::Access, &id("system"));
        self.note_access(before);
    }

    pub fn limit(&mut self, node: &NodeId, on: bool) {
        let before = self.everyone();
        let it = self.nodes.get_mut(node).unwrap();
        it.limited = on;
        it.rev += 1;
        self.did(node, What::Access, &id("system"));
        self.note_access(before);
    }

    /// The server is put back from a backup. With `skips`, the numbers of changes go
    /// on after the ones that were given out, the way the store does it if it
    /// notices. Otherwise they are given out again.
    pub fn put_back(&mut self, mut older: Self, skips: bool) {
        older.ever = self.ever;
        older.starts = self.starts;
        older.restart();
        older.now = self.now;
        // Those of an earlier time stay, because devices may still have what that was
        // about.
        self.note_readers();
        older.readers = std::mem::take(&mut self.readers);
        older.ever_in = std::mem::take(&mut self.ever_in);
        older.leaks = std::mem::take(&mut self.leaks);
        older.back_in = std::mem::take(&mut self.back_in);
        for (user, opens) in older.everyone() {
            let could = self.openable(&user);
            // What was not there at all was closed to nobody.
            let again = opens
                .into_keys()
                .filter(|node| self.nodes.contains_key(node));
            let again = again.filter(|node| !could.contains_key(node));
            for node in again {
                older.back_in.insert((user.clone(), node), older.starts);
            }
        }
        // The other computers are where they were.
        older.room = self.room.take();
        older.is_older = true;
        older.note_readers();
        while skips && older.changes.len() < self.changes.len() + 5 {
            older.did(&id(TOP), What::Nothing, &id("system"));
        }
        *self = older;
    }

    /// Stands for one change, see `CaughtUp`.
    fn stands_for(&self, number: i64) -> String {
        let done = usize::try_from(number - 1).ok();
        let done = done.and_then(|number| self.changes.get(number));
        done.map_or_else(String::new, |done| format!("mark {}", done.mark))
    }

    /// Forgets what a server only keeps in memory.
    pub fn restart(&mut self) {
        self.starts += 1;
        self.uploads.clear();
    }

    fn who(&self, user: &UserId) -> Who {
        let user = UserName {
            id: user.clone(),
            name: user.to_string(),
        };
        Who {
            user: Some(user),
            through: None,
            really: None,
            name: None,
        }
    }

    fn entry(&self, user: &UserId, at: &NodeId) -> Entry {
        let node = &self.nodes[at];
        let level = self.level(user, at);
        let seen = |it| level.map(|_| it);
        let mut above = Vec::new();
        for up in self.way(at).iter().rev().skip(1) {
            if level.is_none() || self.level(user, up).is_none() {
                break;
            }
            above.insert(
                0,
                Crumb {
                    r#ref: up.clone().into(),
                    name: self.nodes[up].name.clone(),
                },
            );
        }
        let hash = node.hash().filter(|_| level.is_some());
        // Whatever is in something that was thrown away is in the trash as well.
        let way = self.way(at);
        let mut trashed = way
            .iter()
            .rev()
            .filter_map(|id| self.nodes[id].trashed.as_ref());
        let trashed = trashed.next().filter(|_| level.is_some());
        Entry {
            r#ref: at.clone().into(),
            name: node.name.clone(),
            kind: node.kind.clone(),
            holds_nodes: node.holds,
            level,
            above,
            rev: seen(node.rev),
            inside: seen(node.inside).filter(|inside| *inside > 0),
            bytes: hash.map(|hash| self.blobs[hash].len() as u64),
            hash: hash.filter(|hash| self.mark(at, hash).is_none()).cloned(),
            total: None,
            made: seen(0),
            changed: seen(self.now),
            changed_by: None,
            limited: node.limited,
            link: None,
            look: None,
            filled: level.filter(|_| node.holds).map(|_| {
                let mut all = self.nodes.values();
                all.any(|it| it.parent.as_ref() == Some(at) && it.trashed.is_none())
            }),
            trashed: trashed.map(|(by, at)| Trashed {
                by: self.who(by),
                at: *at,
            }),
            facts: Default::default(),
            away: hash.and_then(|hash| self.mark(at, hash)).map(|mark| Away {
                mark: Some(mark),
                ..Away::default()
            }),
        }
    }

    /// What goes out in place of the hash of some contents that nobody has read.
    pub fn mark(&self, node: &NodeId, hash: &str) -> Option<String> {
        let unread = self.unread.contains(&(node.clone(), hash.to_owned()));
        unread.then(|| hash_of(format!("{node} {hash}").as_bytes()))
    }

    /// Somebody writes a file on another server, where no device can see it.
    pub fn write_there(&mut self, node: &NodeId, text: &str) {
        let hash = hash_of(text.as_bytes());
        self.blobs.insert(hash.clone(), text.into());
        self.unread.insert((node.clone(), hash.clone()));
        let now = self.nodes.get_mut(node).unwrap();
        now.rev += 1;
        now.versions.push((now.rev, hash));
        self.did(node, What::Contents, &id("system"));
    }

    fn find(&self, target: &Target) -> Result<NodeId> {
        let node = match target {
            Target::Ref(it) => it.node.clone(),
            Target::Path(path) => {
                let mut at = id(TOP);
                for name in path.names() {
                    let next = self.child(&at, name);
                    at = next.ok_or_else(|| Error::not_found(name))?;
                }
                at
            }
        };
        match self.nodes.contains_key(&node) {
            true => Ok(node),
            false => Err(Error::not_found(node.to_string())),
        }
    }

    pub fn child(&self, folder: &NodeId, name: &str) -> Option<NodeId> {
        let key = name_key(name);
        let mut all = self.nodes.iter();
        all.find(|(_, node)| {
            node.parent.as_ref() == Some(folder)
                && node.trashed.is_none()
                && name_key(&node.name) == key
        })
        .map(|(id, _)| id.clone())
    }

    fn may(&self, user: &UserId, node: &NodeId, needs: Level) -> Result<()> {
        if self.level(user, node) < Some(needs) {
            return Err(Error::NoAccess { needs });
        }
        Ok(())
    }

    /// The same, for something that is going to be changed.
    fn may_change(&self, user: &UserId, node: &NodeId) -> Result<()> {
        self.may(user, node, Level::Write)?;
        if self.is_trashed(node) {
            return Err(Error::refused("it is in the trash"));
        }
        Ok(())
    }

    fn free(&self, folder: &NodeId, name: &str, but: Option<&NodeId>) -> Result<()> {
        check_name(name)?;
        match self.child(folder, name).filter(|found| Some(found) != but) {
            Some(taken) => Err(Error::Taken {
                name: self.nodes[&taken].name.clone(),
            }),
            None => Ok(()),
        }
    }

    fn blob(&self, user: &UserId, blob: &str) -> Result<()> {
        let there = self.uploads.contains(&(user.clone(), blob.to_owned()));
        if there { Ok(()) } else { Err(wrong("blob")) }
    }

    fn store(&mut self, user: &UserId, bytes: Vec<u8>) -> nbk_driver::Blob {
        let id = hash_of(&bytes);
        let size = bytes.len() as u64;
        self.blobs.insert(id.clone(), bytes);
        self.uploads.insert((user.clone(), id.clone()));
        nbk_driver::Blob { id, bytes: size }
    }

    pub fn run(
        &mut self,
        user: &UserId,
        request: Request,
        bytes: Option<Vec<u8>>,
    ) -> Result<Answer> {
        let key = request.id.clone().map(|id| (user.clone(), id));
        if let Some(answer) = key.as_ref().and_then(|key| self.requests.get(key)) {
            return Ok(answer.clone());
        }
        // None of these can change what somebody may open.
        let harmless = matches!(
            request.op,
            Op::Upload(_) | Op::UploadPart(_) | Op::Create(_) | Op::Write(_) | Op::Merge(_)
        );
        let changes = !harmless && request.op.about().does == Does::Changes;
        let before = changes.then(|| self.everyone());
        let count = self.nodes.len();
        let answer = self.op(user, request.op, bytes)?;
        if let Some(before) = before
            && self.nodes.len() == count
        {
            self.note_access(before);
        }
        if let Some(key) = key {
            self.requests.insert(key, answer.clone());
        }
        Ok(answer)
    }

    fn op(&mut self, user: &UserId, op: Op, bytes: Option<Vec<u8>>) -> Result<Answer> {
        Ok(match op {
            Op::GetMe(_) => Answer::GetMe(Me {
                user: User {
                    id: user.clone(),
                    handle: user.to_string(),
                    name: user.to_string(),
                    person: true,
                    since: Some(0),
                    mcp: false,
                    state: UserState::On,
                    picture: None,
                    status: None,
                    quiet: false,
                    connects: vec![],
                    made: 0,
                },
                through: None,
                really: None,
                top: Crumb {
                    r#ref: id(TOP).into(),
                    name: String::new(),
                },
                level: self.level(user, &id(TOP)),
                users: id("people").into(),
                unseen: 0,
                zone: "UTC".into(),
                zone_chosen: false,
                ssh: None,
            }),
            Op::Kinds(_) => Answer::Kinds(vec![manifest()]),
            Op::Get(it) => {
                let node = self.find(&it.r#ref)?;
                self.may(user, &node, Level::Read)?;
                Answer::Get(self.entry(user, &node))
            }
            Op::List(it) => {
                let folder = self.find(&it.r#ref)?;
                self.may(user, &folder, Level::Read)?;
                let mut inside: Vec<_> = self
                    .nodes
                    .iter()
                    .filter(|(_, node)| node.parent.as_ref() == Some(&folder))
                    .filter(|(_, node)| node.trashed.is_none())
                    .map(|(id, node)| (name_key(&node.name), id.clone()))
                    .collect();
                inside.sort();
                if let Some(after) = it.after {
                    inside.retain(|(name, _)| *name > after);
                }
                // Short pages, so that reading on is tried too.
                let more = inside.len() > 3;
                inside.truncate(3);
                let next = inside.last().filter(|_| more).map(|(name, _)| name.clone());
                let items = inside.iter().map(|(_, id)| self.entry(user, id)).collect();
                Answer::List(Page { items, next })
            }
            Op::Create(it) => {
                let folder = self.find(&it.r#in)?;
                self.may_change(user, &folder)?;
                if !self.nodes[&folder].holds {
                    return Err(Error::refused("nothing can be put in there"));
                }
                self.free(&folder, &it.name, None)?;
                if let Some(blob) = &it.blob {
                    self.blob(user, blob)?;
                }
                let new = it.id.ok_or_else(|| wrong("id"))?;
                if self.nodes.contains_key(&new) {
                    return Err(Error::refused("something has this ID"));
                }
                let kind = it.kind.unwrap_or_else(|| {
                    let calendar = it.name.ends_with(".cal");
                    if calendar { "calendar" } else { "file" }.into()
                });
                let (parent, new) = (folder.to_string(), new.to_string());
                self.make(Some(&parent), &new, &it.name, &kind, user);
                let new = id(&new);
                if let Some(blob) = it.blob {
                    self.look_who_reads(&new, &blob, user);
                    self.nodes.get_mut(&new).unwrap().versions.push((1, blob));
                }
                let entry = self.entry(user, &new);
                let reply = Value::Null;
                Answer::Create(Made { entry, reply })
            }
            Op::Write(it) => {
                let node = self.find(&it.r#ref)?;
                self.may_change(user, &node)?;
                let blob = it.blob.ok_or_else(|| wrong("blob"))?;
                self.blob(user, &blob)?;
                let now = self.nodes.get_mut(&node).unwrap();
                let since = now.versions.last().map_or(0, |(rev, _)| *rev);
                if it.base.is_some_and(|base| base < since) {
                    let (what, current) = (now.name.clone(), Some(now.rev));
                    return Err(Error::Conflict { what, current });
                }
                now.rev += 1;
                now.versions.push((now.rev, blob.clone()));
                self.look_who_reads(&node, &blob, user);
                self.did(&node, What::Contents, user);
                Answer::Write(self.entry(user, &node))
            }
            Op::Move(it) => {
                let node = self.find(&it.r#ref)?;
                self.may_change(user, &node)?;
                let from = self.nodes[&node].parent.clone();
                let from = from.ok_or_else(|| Error::refused("it has to stay"))?;
                let to = match &it.to {
                    Some(to) => self.find(to)?,
                    None => from.clone(),
                };
                self.may_change(user, &to)?;
                if self.way(&to).contains(&node) {
                    return Err(Error::refused("it cannot be moved into itself"));
                }
                if !self.nodes[&to].holds {
                    return Err(Error::refused("nothing can be put in there"));
                }
                let name = it.name.unwrap_or_else(|| self.nodes[&node].name.clone());
                self.free(&to, &name, Some(&node))?;
                let now = self.nodes.get_mut(&node).unwrap();
                (now.parent, now.name) = (Some(to), name);
                now.rev += 1;
                self.did(&node, What::Place, user);
                if let Some(done) = self.changes.last_mut() {
                    done.from = Some(from);
                }
                Answer::Move(self.entry(user, &node))
            }
            Op::Trash(it) => {
                let node = self.find(&it.r#ref)?;
                self.may_change(user, &node)?;
                let time = self.now;
                let now = self.nodes.get_mut(&node).unwrap();
                if it.base.is_some_and(|base| base != now.rev) {
                    let (what, current) = (now.name.clone(), Some(now.rev));
                    return Err(Error::Conflict { what, current });
                }
                now.trashed = Some((user.clone(), time));
                now.rev += 1;
                self.did(&node, What::Trashed, user);
                // Whoever can open something in it and not the folder, or not
                // everything on the way there, does not hear of it, so has to look.
                for (user, open) in self.everyone() {
                    let hidden = |id: &NodeId| {
                        let way = self.way(id);
                        let mut within = way.iter().skip_while(|up| **up != node);
                        within.any(|up| !open.contains_key(up))
                    };
                    if open.keys().any(hidden) {
                        self.access.push((self.last(), user));
                    }
                }
                Answer::Trash(nbk_core::Done {})
            }
            Op::Upload(_) => Answer::Upload(self.store(user, bytes.unwrap_or_default())),
            Op::UploadPart(it) => {
                let key = (user.clone(), it.hash.clone());
                self.sent += bytes.as_ref().map_or(0, |bytes| bytes.len() as u64);
                let part = self.parts.entry(key.clone()).or_default();
                if let Some(bytes) = bytes
                    && it.start == part.len() as u64
                {
                    part.extend(bytes);
                }
                let have = part.len() as u64;
                let mut blob = None;
                if have >= it.bytes {
                    let all = self.parts.remove(&key).unwrap();
                    if hash_of(&all) == it.hash {
                        blob = Some(self.store(user, all));
                    }
                }
                Answer::UploadPart(Uploaded { have, blob })
            }
            Op::Changes(it) => Answer::Changes(self.changes(user, &it)),
            Op::RecordChanges(it) => {
                let node = self.find(&it.r#ref)?;
                self.may(user, &node, Level::Read)?;
                Answer::RecordChanges(self.record_changes(&node, it.after))
            }
            Op::Merge(it) => {
                let node = self.find(&it.r#ref)?;
                self.may_change(user, &node)?;
                let all = format!("{user} {node} {:?}", it.changes);
                self.has_files(user, &node, &it.changes)?;
                self.merge(&node, it.changes, user)?;
                // Every value is only ever written once, so this can be no accident.
                if all.contains("String(") && !self.merges.insert(all.clone()) {
                    self.twice.push(all);
                }
                self.did(&node, What::Records, user);
                Answer::Merge(Merged {
                    rev: self.nodes[&node].inside,
                    replaced: vec![],
                    kept: vec![],
                })
            }
            Op::Call(it) => {
                let node = self.find(&it.r#ref)?;
                self.may_change(user, &node)?;
                Answer::Call(Called {
                    reply: it.action.into(),
                    rev: 1,
                    change: None,
                })
            }
            other => return Err(Error::unsupported(other.about().id)),
        })
    }

    /// A record may only mention a file that was uploaded for it, or that the node
    /// had before.
    fn has_files(&self, user: &UserId, at: &NodeId, changes: &[Change]) -> Result<()> {
        for change in changes {
            let (Change::Put(record) | Change::Patch(record)) = change else {
                continue;
            };
            let Some(file) = record.fields.get("file").and_then(Value::as_str) else {
                continue;
            };
            let known = |(node, _, _, field, value): &(NodeId, String, String, String, String)| {
                node == at && field == "file" && *value == format!("{file:?}")
            };
            if !self.values.iter().any(known) && self.blob(user, file).is_err() {
                return Err(Error::bad_input("blob", "upload it first"));
            }
        }
        Ok(())
    }

    /// All or nothing, field by field, and the later value stays.
    fn merge(&mut self, at: &NodeId, changes: Vec<Change>, by: &UserId) -> Result<()> {
        let node = self.nodes.get_mut(at).unwrap();
        let mut records = node.records.clone();
        let mut removed = node.removed.clone();
        let rev = node.inside + 1;
        let mut values = Vec::new();
        for change in changes {
            match change {
                Change::Patch(record)
                    if ![&records, &removed]
                        .iter()
                        .any(|all| all.contains_key(&(record.kind.clone(), record.id.clone()))) =>
                {
                    return Err(Error::not_found(format!("{} {}", record.kind, record.id)));
                }
                Change::Put(record) | Change::Patch(record) => {
                    // The way a driver says no.
                    if record.text("title").contains("forbidden") {
                        return Err(Error::bad_input("title", "says something forbidden"));
                    }
                    let key = (record.kind, record.id);
                    let was = removed.remove(&key);
                    let new = records
                        .entry(key.clone())
                        .or_insert_with(|| was.unwrap_or_default());
                    new.0 = rev;
                    for (field, value) in record.fields {
                        let text = value.to_string();
                        values.push((
                            at.clone(),
                            key.0.clone(),
                            key.1.clone(),
                            field.clone(),
                            text,
                        ));
                        new.1.insert(field, value);
                    }
                }
                Change::Remove { kind, id } => {
                    let key = (kind, id);
                    if let Some((_, was)) = records.remove(&key) {
                        removed.insert(key, (rev, was));
                    }
                }
                Change::Contents(_) => return Err(Error::bad_input("changes", "only records")),
            }
        }
        (node.records, node.removed, node.inside) = (records, removed, rev);
        for (.., value) in &values {
            self.look_who_reads(at, value, by);
        }
        self.values.extend(values);
        Ok(())
    }

    fn record_changes(&self, node: &NodeId, after: Rev) -> ChangedRecords {
        let node = &self.nodes[node];
        let there = node
            .records
            .iter()
            .map(|(key, (rev, fields))| (*rev, key, Some(fields)));
        let gone = node.removed.iter().filter(|_| after > 0);
        let gone = gone.map(|(key, (rev, _))| (*rev, key, None));
        let mut all: Vec<_> = there
            .chain(gone)
            .filter(|(rev, _, _)| *rev > after)
            .collect();
        all.sort_by_key(|(rev, _, _)| *rev);
        // Two revisions at a time, so that reading on is tried too.
        let mut revs: Vec<_> = all.iter().map(|(rev, _, _)| *rev).collect();
        revs.dedup();
        let more = revs.len() > 2;
        let rev = if more { revs[1] } else { node.inside };
        let items = all.into_iter().filter(|(at, _, _)| *at <= rev);
        let items = items.map(|(rev, (kind, id), fields)| ChangedRecord {
            kind: kind.clone(),
            id: id.clone(),
            rev,
            record: fields.map(|fields| Record {
                kind: kind.clone(),
                id: id.clone(),
                fields: fields.clone(),
            }),
        });
        ChangedRecords {
            items: items.collect(),
            rev,
            more,
        }
    }

    fn changes(&self, user: &UserId, ask: &op::Changes) -> CaughtUp {
        let end = self.last();
        let after = ask.after.unwrap_or(end);
        let other = |seen: &String| *seen != self.stands_for(after);
        if after > end || ask.seen.as_ref().is_some_and(other) {
            return CaughtUp {
                items: vec![],
                entries: vec![],
                last: end,
                more: false,
                access: true,
                mark: self.stands_for(end),
                restored: true,
                lost_access: false,
                started: self.starts.to_string(),
            };
        }
        // Short pages here too.
        let last = end.min(after + 4);
        let mut items = Vec::new();
        let mut entries = BTreeMap::new();
        for number in after + 1..=last {
            let done = &self.changes[number as usize - 1];
            // Nobody hears of what they cannot open.
            if self.level(user, &done.node).is_none() {
                continue;
            }
            let entry = self.entry(user, &done.node);
            items.push(Happened {
                change: Some(number),
                r#ref: done.node.clone().into(),
                name: entry.name.clone(),
                who: self.who(&done.by),
                at: 0,
                what: done.what,
                rev: None,
                said: vec![],
                can_undo: false,
            });
            entries.insert(done.node.clone(), entry);
            if matches!(done.what, What::Contents | What::Records) {
                continue;
            }
            // They may be empty now, or not any more.
            let around = [self.nodes[&done.node].parent.clone(), done.from.clone()];
            for folder in around.into_iter().flatten() {
                if self.level(user, &folder).is_some() {
                    let entry = self.entry(user, &folder);
                    entries.insert(folder, entry);
                }
            }
        }
        let since = |(at, who): &(i64, UserId)| *at > after && *at <= last && who == user;
        CaughtUp {
            items,
            entries: entries.into_values().collect(),
            last,
            more: last < end,
            access: self.access.iter().any(since),
            lost_access: self.closed.iter().any(since),
            mark: self.stands_for(last),
            restored: false,
            started: self.starts.to_string(),
        }
    }

    fn open(&self, user: &UserId, read: &op::Read) -> Result<(Contents, Vec<u8>)> {
        let node = self.find(&read.r#ref)?;
        self.may(user, &node, Level::Read)?;
        let it = &self.nodes[&node];
        let hash = it.hash().ok_or_else(|| Error::not_found("contents"))?;
        let bytes = &self.blobs[hash];
        let from = read.from.unwrap_or(0) as usize;
        let rest = bytes[from.min(bytes.len())..].to_vec();
        let contents = Contents {
            name: it.name.clone(),
            rev: Some(it.rev),
            blob: Some(nbk_driver::Blob {
                id: self.mark(&node, hash).unwrap_or_else(|| hash.clone()),
                bytes: bytes.len() as u64,
            }),
            bytes: Some(rest.len() as u64),
            text: None,
        };
        Ok((contents, rest))
    }
}

/// The way from one device to the server, which can be cut.
pub struct Line {
    pub world: Arc<Mutex<World>>,
    pub user: UserId,
    state: Mutex<LineState>,
}

#[derive(Default)]
struct LineState {
    cut: bool,
    asked: usize,
    /// What the server says to everything, such as that the key does not work any
    /// more.
    out: Option<Error>,
    /// Ends at some request: before the server gets it, or before its answer
    /// arrives.
    breaks_in: Option<(u32, bool)>,
    /// How many bytes of contents arrive before it ends, and whether that looks
    /// like the end of them.
    short: Option<(u64, bool)>,
}

impl Line {
    pub fn new(world: &Arc<Mutex<World>>, user: &str) -> Arc<Self> {
        Arc::new(Self {
            world: world.clone(),
            user: id(user),
            state: Mutex::default(),
        })
    }

    pub fn plug(&self, on: bool) {
        *self.state() = LineState {
            cut: !on,
            ..LineState::default()
        };
    }

    /// The server knows nobody with this key, or does again.
    pub fn sign_out(&self, out: bool) {
        self.state().out = out.then_some(Error::SignedOut);
    }

    /// Something is wrong with the server, or not any more.
    pub fn in_trouble(&self, trouble: bool) {
        self.state().out = trouble.then(|| Error::broken("no idea"));
    }

    /// How often it was asked something.
    pub fn asked(&self) -> usize {
        self.state().asked
    }

    /// Somebody turned this connection off, or on again.
    pub fn cut_off(&self, off: bool) {
        self.state().out = off.then_some(Error::CutOff);
    }

    /// Lets the connection end after so many requests, before or after the
    /// server does what it was asked.
    pub fn breaks_in(&self, requests: u32, after: bool) {
        self.state().breaks_in = Some((requests, after));
    }

    pub fn is_short(&self, bytes: u64, quietly: bool) {
        self.state().short = Some((bytes, quietly));
    }

    fn state(&self) -> MutexGuard<'_, LineState> {
        crate::hold(&self.state)
    }

    fn over(&self, work: impl FnOnce(&mut World) -> Result<Answer>) -> Result<Answer> {
        let gone = || Error::Unavailable {
            what: "the server".into(),
        };
        let mut state = self.state();
        state.asked += 1;
        if state.cut {
            return Err(gone());
        }
        if let Some(why) = &state.out {
            return Err(why.clone());
        }
        let mut lost = false;
        match &mut state.breaks_in {
            Some((0, after)) => {
                lost = *after;
                state.cut = true;
                if !lost {
                    return Err(gone());
                }
            }
            Some((left, _)) => *left -= 1,
            None => {}
        }
        drop(state);
        let answer = work(&mut crate::hold(&self.world));
        if lost { Err(gone()) } else { answer }
    }
}

impl Server for Line {
    fn run(&self, request: Request) -> Result<Answer> {
        self.over(|world| world.run(&self.user, request, None))
    }

    fn send(&self, request: Request, mut bytes: Bytes) -> Result<Answer> {
        let mut all = Vec::new();
        bytes.read_to_end(&mut all).unwrap();
        self.over(|world| world.run(&self.user, request, Some(all)))
    }

    fn open(&self, read: op::Read) -> Result<(Contents, Bytes)> {
        let mut open = None;
        self.over(|world| {
            open = Some(world.open(&self.user, &read)?);
            Ok(Answer::Trash(nbk_core::Done {}))
        })?;
        let (contents, bytes) = open.unwrap();
        let short = self.state().short.take();
        let arrives = short.map_or(u64::MAX, |(ends, _)| ends);
        crate::hold(&self.world).read += arrives.min(bytes.len() as u64);
        let (ends, quietly) = short.unwrap_or((u64::MAX, true));
        let bytes = Cursor::new(bytes);
        let ends = Cell::new(ends);
        Ok((
            contents,
            Box::new(Short {
                bytes,
                ends,
                quietly,
            }),
        ))
    }

    fn watch(&self, _: op::Watch) -> Result<Box<dyn Iterator<Item = Option<Event>> + Send>> {
        Ok(Box::new(std::iter::empty()))
    }

    fn near(&self, node: &NodeId, blob: &nbk_driver::Blob) -> Option<Box<dyn crate::Near>> {
        crate::hold(&self.world).room.as_ref()?;
        // The server is asked first, and the connection can end there as well.
        let asked = self.over(|_| Ok(Answer::Trash(nbk_core::Done {})));
        asked.ok()?;
        super::near::look(self, node, blob)
    }

    fn shelf(&self, shelf: Option<crate::Shelf>) {
        super::near::put_out(self, shelf);
    }
}

/// Contents that stop arriving in the middle.
struct Short {
    bytes: Cursor<Vec<u8>>,
    ends: Cell<u64>,
    quietly: bool,
}

impl Read for Short {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let left = self.ends.get();
        if left == 0 && self.quietly {
            return Ok(0);
        }
        if left == 0 {
            return Err(std::io::ErrorKind::ConnectionReset.into());
        }
        let most = into.len().min(left.min(40) as usize);
        let read = self.bytes.read(&mut into[..most])?;
        self.ends.set(left - read as u64);
        Ok(read)
    }
}
