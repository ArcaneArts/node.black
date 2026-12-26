//! What a driver can reach during one call: one node, through the eyes of one
//! person.

use crate::ahead::Ahead;
use crate::contents::{Slowly, Waiting};
use crate::drivers::{Known as Kinds, OWNER};
use crate::errands::Asker;
use crate::find::Found;
use crate::outside::{Mine, Owned};
use crate::own::Typed;
use crate::people::Me;
use crate::runs::Run;
use crate::talks::is_ours;
use crate::{Inner, Tree, hold, ids, keys, stored};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD as BASE64;
use nbk_core::{ConnectionKind, Hidden, Level, Op, Result};
use nbk_driver::{
    Answer, Arrival, Ask, Behind, Blob, Body, Caller, Change, Cx, Errand, Error, Host, ID, Is,
    Known, Moved, News, Node, Outcome, Person, Query, Ran, Record, Server, SignIn, Tally, Test,
    Value, Wire, async_trait,
};
use nbk_store::{Error as Stored, Held, Secret};
use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use tokio::io::AsyncReadExt;
use tokio::runtime::Handle;

/// The context of one call.
pub(crate) struct Eyes {
    tree: Arc<Inner>,
    node: String,
    /// Whose personal records they are, or `None` for a node by itself.
    user: Option<String>,
    /// The same person, to look up what else they may see.
    caller: Option<nbk_core::Caller>,
    personal: BTreeSet<String>,
    /// The driver, by its ID.
    brought_by: String,
    /// Whether its kind does things in other nodes.
    is_acting: bool,
    /// Every text in the input of an action, while its driver works on it.
    said: Mutex<Option<BTreeSet<String>>>,
    /// The node is only being made, so there is nothing in it yet.
    new: bool,
    /// They are for a driver that works for another node, which this one gives
    /// something to. It only gets as far as keys and secrets, and to servers.
    lent: bool,
    /// What earlier calls of the same step have changed.
    ahead: Mutex<Ahead>,
    /// The type of record that the action may add and change for somebody without an
    /// account.
    adds: Mutex<Option<String>>,
    /// Blobs that were stored for this call.
    held: Mutex<Vec<Held>>,
    /// Secrets that came with this call. They are kept once it has worked.
    typed: Mutex<Vec<Typed>>,
    /// Secrets that go away once this call has worked.
    forgotten: Mutex<Vec<String>>,
    /// Whether the driver asked for its folder, so something may be different in
    /// there, whatever comes of this call.
    at_folder: AtomicBool,
    /// Whether this is for an action that may look around in other nodes.
    looks_around: AtomicBool,
    /// The run this is for, if a runner is working.
    run: Option<Arc<Run>>,
    /// The same eyes, for what outlives a borrow.
    this: Weak<Eyes>,
}

type Answered<T> = nbk_driver::Result<T>;

/// An error from the core, for a driver that asked for something.
pub(crate) fn for_driver(e: nbk_core::Error) -> Error {
    use nbk_core::Error as Core;
    match e {
        Core::NotFound { what } => Error::NotFound { what },
        Core::BadInput { field, why } => Error::BadInput { field, why },
        Core::NoAccess { needs } => Error::NoAccess { needs },
        Core::Conflict { what, .. } => Error::Conflict { what },
        Core::Unsupported { what } => Error::Unsupported { what },
        Core::Unavailable { what } => Error::Unavailable { what },
        Core::Prove => Error::Prove,
        other => Error::Broken {
            why: other.to_string(),
        },
    }
}

impl Eyes {
    /// An error for a kind that never does anything elsewhere.
    fn acts(&self) -> Answered<()> {
        match self.is_acting {
            true => Ok(()),
            false => Err(Error::unsupported("acting in other nodes")),
        }
    }

    /// These eyes, for a connection that outlives the call to the driver.
    fn whole(&self) -> Answered<Arc<Eyes>> {
        let over = || Error::broken("the call is over");
        self.this.upgrade().ok_or_else(over)
    }

    /// Lets the action that comes next add and change one type of record, and no
    /// other.
    pub fn may_add(&self, kind: Option<&str>) {
        *hold(&self.adds) = kind.map(str::to_owned);
    }

    pub fn adds(&self, kind: &str) -> bool {
        hold(&self.adds).as_deref() == Some(kind)
    }

    /// The driver works on an action from here on, with this as its input.
    pub fn begins(&self, input: &nbk_driver::Fields) {
        let mut said = BTreeSet::new();
        input.values().for_each(|value| texts(value, &mut said));
        *hold(&self.said) = Some(said);
    }

    /// The driver is done with it.
    pub fn ends(&self) {
        *hold(&self.said) = None;
    }

    /// Keeps a blob until the call is over.
    pub fn hold(&self, blob: Held) {
        hold(&self.held).push(blob);
    }

    pub fn held(&self) -> Vec<Held> {
        hold(&self.held).clone()
    }

    /// Takes a secret somebody typed, and gives what the driver gets for it.
    pub fn type_secret(&self, name: &str, secret: &str) -> Result<String> {
        let mut typed = hold(&self.typed);
        typed.retain(|known| known.name != name);
        typed.push(Typed {
            name: name.to_owned(),
            secret: Hidden::new(secret),
            servers: vec![],
        });
        self.tree.stand_in(&self.node, name)
    }

    pub fn typed(&self) -> Vec<Typed> {
        hold(&self.typed).clone()
    }

    /// Secrets that the driver wants forgotten.
    pub fn forgotten(&self) -> Vec<String> {
        hold(&self.forgotten).clone()
    }

    pub fn may_look(&self, may: bool) {
        self.looks_around.store(may, Ordering::Release);
    }

    /// For what lasts, or goes somewhere else. An action that looks around only
    /// replies, or others could find out there what it saw.
    fn only_replies(&self) -> Answered<()> {
        match self.looks_around.load(Ordering::Acquire) {
            false => Ok(()),
            true => Err(Error::broken("an action that looks around may only reply")),
        }
    }

    pub fn is_typed(&self, name: &str) -> bool {
        hold(&self.typed).iter().any(|known| known.name == name)
    }

    /// What this node's secrets are called, with their stand-ins.
    pub fn stand_ins(&self) -> Result<Vec<(String, String)>> {
        let mut names: BTreeSet<_> = hold(&self.typed).iter().map(|t| t.name.clone()).collect();
        if !self.new || self.lent {
            let kept = self.tree.storage.secrets(&self.node);
            names.extend(kept.map_err(|e| self.tree.wrong(e))?);
        }
        let with = |name: String| Ok((self.tree.stand_in(&self.node, &name)?, name));
        let all = names.into_iter().map(with);
        all.map(|one| one.map(|(fake, name)| (name, fake)))
            .collect()
    }

    /// One of them, and which servers it is for.
    pub fn owned(&self, name: &str) -> Result<Owned> {
        let typed = hold(&self.typed);
        if let Some(typed) = typed.iter().find(|typed| typed.name == name) {
            return Ok(Owned {
                secret: Some(typed.secret.clone()),
                servers: typed.servers.clone(),
            });
        }
        drop(typed);
        self.tree.owned(&self.node, name)
    }

    /// A secret is about to go to a server that it was not known to be for.
    pub fn goes(&self, name: &str, secret: &Hidden, host: &str) -> Result<()> {
        for typed in hold(&self.typed).iter_mut() {
            if typed.name == name {
                typed.servers.push(host.to_owned());
                return Ok(());
            }
        }
        let secret = secret.clone();
        self.tree.first_server(&self.node, name, secret, host)
    }

    /// Whether the contents are on another server, and not to be read there only to
    /// find words in them.
    pub fn is_far_away(&self) -> bool {
        let Ok(node) = stored::id(&self.node) else {
            return false;
        };
        let contents = self.tree.storage.contents(&self.node);
        let Ok(Some(blob)) = contents.map(|seen| seen.it) else {
            return false;
        };
        self.tree.is_only_there(&node, &blob.id) && !self.tree.is_searched_there(&node, blob.bytes)
    }

    pub fn was_at_folder(&self) -> bool {
        self.at_folder.load(Ordering::Acquire)
    }

    pub fn is_personal(&self, kind: &str) -> bool {
        self.personal.contains(kind)
    }

    /// Shows the calls that follow in the same step what this one changes. The
    /// changes are the way storage gets them.
    pub fn go_ahead(&self, changes: &[Change]) {
        let mut ahead = hold(&self.ahead);
        for change in changes {
            ahead.take(change, || {
                let (Change::Patch(record) | Change::Put(record)) = change else {
                    return None;
                };
                let there = self
                    .tree
                    .storage
                    .record(&self.node, &record.kind, &record.id);
                // Whatever is wrong with it, saving says so.
                there.ok()?.it
            });
        }
    }

    /// The ID a record has in storage. A personal one starts with whose it is.
    fn stored_id(&self, kind: &str, id: &str) -> Option<String> {
        if !self.is_personal(kind) {
            return Some(id.to_owned());
        }
        self.user.as_ref().map(|user| format!("{user}/{id}"))
    }

    /// A record as a driver and its owner know it.
    fn shown(&self, mut record: Record) -> Record {
        if self.is_personal(&record.kind) {
            record.fields.remove(OWNER);
            if let Some((_, id)) = record.id.split_once('/') {
                record.id = id.to_owned();
            }
        }
        record
    }

    /// A change as storage should make it.
    pub fn stored(&self, change: Change) -> Result<Change> {
        let nobody = || nbk_core::Error::broken("a personal record of nobody");
        let own = |mut record: Record, whole: bool| -> Result<Record> {
            if self.is_personal(&record.kind) {
                let user = self.user.clone().ok_or_else(nobody)?;
                record.id = format!("{user}/{}", record.id);
                if whole {
                    record.fields.insert(OWNER.into(), user.into());
                }
            }
            Ok(record)
        };
        Ok(match change {
            Change::Put(record) => Change::Put(own(record, true)?),
            Change::Patch(record) => Change::Patch(own(record, false)?),
            Change::Remove { kind, id } => {
                let id = self.stored_id(&kind, &id).ok_or_else(nobody)?;
                Change::Remove { kind, id }
            }
            contents => contents,
        })
    }

    /// Only the caller's own, if the records are personal. `None` if there can
    /// be none.
    fn narrowed(&self, query: &Query) -> Option<Query> {
        if is_ours(&query.kind) {
            return None;
        }
        let mut query = query.clone();
        if self.is_personal(&query.kind) {
            let user = self.user.as_ref()?;
            let own = |id: &mut Value| {
                if let Some(text) = id.as_str() {
                    *id = format!("{user}/{text}").into();
                }
            };
            query.only.iter_mut().for_each(|test| own_ids(test, &own));
            if let Some(after) = &mut query.after {
                after.id = format!("{user}/{}", after.id);
                for (sort, value) in query.sort.iter().zip(&mut after.values) {
                    if sort.field == ID {
                        own(value);
                    }
                }
            }
            query = query.only(OWNER, Is::Equal, user.as_str());
        }
        Some(query)
    }

    /// One record, and the revision it was read at.
    pub fn one(&self, kind: &str, id: &str) -> Result<(i64, Option<Record>)> {
        // What the core keeps in here is not for drivers.
        let there = !self.new && !is_ours(kind);
        let Some(id) = self.stored_id(kind, id).filter(|_| there) else {
            return Ok((0, None));
        };
        let ahead = hold(&self.ahead).one(kind, &id);
        if let Some(record) = ahead {
            return Ok((0, record.map(|record| self.shown(record))));
        }
        match self.tree.storage.record(&self.node, kind, &id) {
            Ok(seen) => Ok((seen.rev, seen.it.map(|record| self.shown(record)))),
            Err(e) => Err(self.tree.wrong(e)),
        }
    }

    pub fn several(&self, query: &Query) -> Result<(i64, Vec<Record>)> {
        let Some(query) = self.narrowed(query).filter(|_| !self.new) else {
            return Ok((0, vec![]));
        };
        let others = hold(&self.ahead).others(&query);
        let asked = others.as_ref().unwrap_or(&query);
        let seen = self.tree.storage.records(&self.node, asked);
        let mut seen = seen.map_err(|e| self.tree.wrong(e))?;
        if others.is_some() {
            seen.it = hold(&self.ahead).among(&query, seen.it);
        }
        let all = seen.it.into_iter().map(|record| self.shown(record));
        Ok((seen.rev, all.collect()))
    }

    pub fn tallied(&self, query: &Query, by: Option<&str>, sums: &[&str]) -> Result<Vec<Tally>> {
        let nothing = || {
            let all = Tally {
                value: Value::Null,
                count: 0,
                sums: vec![0.0; sums.len()],
            };
            Vec::from_iter(by.is_none().then_some(all))
        };
        let Some(query) = self.narrowed(query).filter(|_| !self.new) else {
            return Ok(nothing());
        };
        let others = hold(&self.ahead).others(&query);
        let asked = others.as_ref().unwrap_or(&query);
        let seen = self.tree.storage.tally(&self.node, asked, by, sums);
        let seen = seen.map_err(|e| self.tree.wrong(e))?.it;
        Ok(match others {
            None => seen,
            Some(_) => hold(&self.ahead).counted(&query, by, sums, seen),
        })
    }

    fn body(&self, id: &str, bytes: Option<u64>) -> Result<Body> {
        let from = self.tree.storage.read_blob(id);
        let from = Waiting(from.map_err(|e| self.tree.wrong(e))?);
        let from = Box::new(from);
        Ok(Body { bytes, from })
    }

    /// Stores what a driver has, bit by bit if it is large.
    async fn keep(&self, label: &str, mut body: Body) -> Answered<Held> {
        const SMALL: u64 = 1024 * 1024;
        let wrong = |e: std::io::Error| Error::broken(format!("the bytes stopped arriving: {e}"));
        let mut first = Vec::new();
        let mut start = (&mut body.from).take(SMALL);
        start.read_to_end(&mut first).await.map_err(wrong)?;
        let held = if (first.len() as u64) < SMALL {
            self.tree.storage.put_blob(label, &mut first.as_slice())
        } else {
            // Waiting for the rest is not for the thread that has to bring it.
            let (tree, label) = (self.tree.clone(), label.to_owned());
            let mut rest = Slowly {
                from: Box::new(Cursor::new(first).chain(body.from)),
                patience: tree.patience,
                runtime: Handle::current(),
            };
            let all = tokio::task::spawn_blocking(move || tree.storage.put_blob(&label, &mut rest));
            all.await.map_err(|e| Error::broken(e.to_string()))?
        };
        held.map_err(|e| for_driver(self.tree.wrong(e)))
    }

    /// Another node, if the caller can open it and the same driver looks after
    /// it.
    fn next(&self, node: &str) -> Result<(Node, Level, Arc<dyn Host>)> {
        let needs = Level::Read;
        let caller = self.caller.as_ref();
        let me = self
            .tree
            .me(caller.ok_or(nbk_core::Error::NoAccess { needs })?)?;
        let (place, entry) = self.tree.place(&node.parse()?)?;
        let level = me
            .level(&place)
            .ok_or(nbk_core::Error::NoAccess { needs })?;
        if !me.sees(&place) {
            return Err(nbk_core::Error::not_found(format!("node {node}")));
        }
        let known = self.tree.drivers.get(&entry.kind)?;
        if known.brought_by != self.brought_by {
            let why = format!("{} is something else", entry.name);
            return Err(nbk_core::Error::refused(why));
        }
        let host = self.tree.host(&entry.id, known, Some(&me), false);
        let node = Node {
            id: entry.id,
            kind: entry.kind,
            name: entry.name,
        };
        Ok((node, level, host))
    }
}

/// Every text in a value.
fn texts(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => drop(out.insert(text.clone())),
        Value::Array(all) => all.iter().for_each(|one| texts(one, out)),
        Value::Object(all) => all.values().for_each(|one| texts(one, out)),
        _ => {}
    }
}

/// Changes the IDs a test compares with into the ones in storage.
fn own_ids(test: &mut Test, own: &impl Fn(&mut Value)) {
    match test {
        Test::Only(only) if only.field == ID && only.is != Is::Has => match &mut only.value {
            Value::Array(all) => all.iter_mut().for_each(own),
            one => own(one),
        },
        Test::Only(_) => {}
        Test::All { all: tests } | Test::Any { any: tests } | Test::None { none: tests } => {
            tests.iter_mut().for_each(|test| own_ids(test, own));
        }
    }
}

#[async_trait]
impl Host for Eyes {
    async fn record(&self, _node: &str, kind: &str, id: &str) -> Answered<Option<Record>> {
        let found = self.one(kind, id).map_err(for_driver)?;
        Ok(found.1)
    }

    async fn records(&self, _node: &str, query: &Query) -> Answered<Vec<Record>> {
        let found = self.several(query).map_err(for_driver)?;
        Ok(found.1)
    }

    async fn tally(
        &self,
        _node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Answered<Vec<Tally>> {
        self.tallied(query, by, sums).map_err(for_driver)
    }

    async fn everyones(&self, _node: &str, query: &Query) -> Answered<Vec<(String, Record)>> {
        // Whatever else a driver does with nobody as the caller ends up in front
        // of others, such as the words to search for.
        if self.run.is_none() {
            return Err(Error::broken("only a runner may see what is personal"));
        }
        if is_ours(&query.kind) {
            return Ok(vec![]);
        }
        let found = self.tree.storage.records(&self.node, query);
        let found = found.map_err(|e| for_driver(self.tree.wrong(e)))?.it;
        let whose = |record: Record| {
            let user = record.id.split_once('/')?.0.to_owned();
            Some((user, self.shown(record)))
        };
        Ok(found.into_iter().filter_map(whose).collect())
    }

    async fn other(&self, node: &str) -> Answered<(Node, Level, Arc<dyn Host>)> {
        self.next(node).map_err(for_driver)
    }

    async fn peek(&self, node: &str) -> Answered<Node> {
        let peek = || {
            let needs = Level::Read;
            let caller = self.caller.as_ref();
            let me = self
                .tree
                .me(caller.ok_or(nbk_core::Error::NoAccess { needs })?)?;
            let found = self.tree.find_open(&me, &node.parse()?, true)?;
            found.whole()?;
            found.in_use(&me)?;
            Ok(Node {
                id: found.entry.id,
                kind: found.entry.kind,
                name: found.entry.name,
            })
        };
        peek().map_err(for_driver)
    }

    async fn look(&self, operation: &str, input: Value) -> Answered<Value> {
        let may = self.looks_around.load(Ordering::Acquire);
        let caller = self.caller.clone().filter(|_| may);
        let missing = || Error::broken("only an action that says so may look around");
        let caller = caller.ok_or_else(missing)?;
        let op = Op::parse(operation, input).map_err(for_driver)?;
        let tree = Tree(self.tree.clone());
        let looked = tree.wait(move |tree, work| tree.look_for(&caller, op, work));
        let answer = looked.await.map_err(for_driver)?;
        serde_json::to_value(answer).map_err(|e| Error::broken(e.to_string()))
    }

    async fn people(&self, text: &str) -> Answered<Vec<Person>> {
        let everybody = self.tree.everybody();
        let text = text.to_lowercase();
        let has = |name: &str| name.to_lowercase().contains(&text);
        // Those who left are found by their ID, so that they can still be named.
        let left = everybody.left.values().filter(|p| p.id.as_str() == text);
        let found = everybody.all.values().filter(|person| {
            person.id.as_str() == text || has(&person.account.name) || has(&person.email())
        });
        let shown = found.chain(left).map(|person| Person {
            id: person.id.to_string(),
            name: person.account.name.clone(),
            email: person.email(),
            ai: person.account.avatar,
            zone: person.zone(),
        });
        Ok(shown.collect())
    }

    async fn changed(
        &self,
        _node: &str,
        kind: &str,
        after: i64,
        limit: usize,
    ) -> Answered<Vec<Moved>> {
        if self.new || is_ours(kind) {
            return Ok(vec![]);
        }
        if self.is_personal(kind) {
            return Err(Error::unsupported("asking which personal records changed"));
        }
        let moved = self.tree.storage.changed(&self.node, kind, after, limit);
        Ok(moved.map_err(|e| for_driver(self.tree.wrong(e)))?.it)
    }

    async fn save(&self, _node: &str, outcome: Outcome) -> Answered<()> {
        let missing = || Error::broken("only a runner saves on the way");
        let run = self.run.clone().ok_or_else(missing)?;
        let eyes = self.this.upgrade().ok_or_else(missing)?;
        // Checking asks the driver again, and this thread is busy with it.
        let saving = move || eyes.tree.save_halfway(&eyes, &run, outcome);
        let saved = tokio::task::spawn_blocking(saving).await;
        saved
            .map_err(|e| Error::broken(e.to_string()))?
            .map_err(for_driver)
    }

    async fn contents(&self, _node: &str) -> Answered<Option<Body>> {
        if self.new {
            return Ok(None);
        }
        let found = self.tree.storage.contents(&self.node);
        let found = found.map_err(|e| for_driver(self.tree.wrong(e)))?;
        let Some(blob) = found.it else {
            return Ok(None);
        };
        let node = stored::id(&self.node).map_err(for_driver)?;
        self.tree.body_of(&node, &blob, 0).await.map(Some)
    }

    async fn contents_from(&self, _node: &str, from: u64) -> Answered<Option<(Blob, Body)>> {
        if self.new {
            return Ok(None);
        }
        let found = self.tree.storage.contents(&self.node);
        let found = found.map_err(|e| for_driver(self.tree.wrong(e)))?;
        let Some(blob) = found.it else {
            return Ok(None);
        };
        let from = from.min(blob.bytes);
        let bytes = match from {
            // From the start, damage is noticed.
            0 => self.tree.storage.read_blob(&blob.id),
            from => self.tree.storage.read_blob_from(&blob.id, from),
        };
        let bytes = bytes.map_err(|e| for_driver(self.tree.wrong(e)))?;
        let body = Body {
            bytes: Some(blob.bytes - from),
            from: Box::new(Waiting(bytes)),
        };
        Ok(Some((blob, body)))
    }

    async fn put_blob(&self, _node: &str, label: &str, bytes: Body) -> Answered<Blob> {
        let held = self.keep(label, bytes).await?;
        let blob = held.blob().clone();
        self.hold(held);
        Ok(blob)
    }

    /// Only a blob of this node, or one that came with this call. A driver may pass
    /// on whatever somebody typed.
    async fn blob(&self, _node: &str, id: &str) -> Answered<Body> {
        let held = hold(&self.held).iter().any(|held| held.blob().id == id);
        let its = || {
            let mentions = self.tree.storage.mentions(&self.node, id);
            mentions.map_err(|e| for_driver(self.tree.wrong(e)))
        };
        if !held && (self.new || !its()?) {
            let what = format!("blob {id}");
            return Err(Error::NotFound { what });
        }
        self.body(id, None).map_err(for_driver)
    }

    async fn settings(&self, _node: &str) -> Answered<Value> {
        if self.new {
            return Ok(Value::Null);
        }
        let id = self.node.parse().map_err(for_driver)?;
        let place = self.tree.place(&id).map_err(for_driver)?.0;
        Ok(place.bag.own.clone())
    }

    async fn still(&self, _node: &str, needs: Level) -> Answered<()> {
        // A runner of the node itself has nobody who could lose anything.
        let Some(caller) = &self.caller else {
            return Ok(());
        };
        let id = stored::id(&self.node).map_err(for_driver)?;
        let now = self.tree.me(caller);
        let now = now.and_then(|me| self.tree.again(&me, &id, needs));
        match now {
            Ok((_, at)) if at.place.in_trash().is_none() => Ok(()),
            Ok(_) | Err(nbk_core::Error::SignedOut | nbk_core::Error::CutOff) => {
                Err(Error::NoAccess { needs })
            }
            Err(e) => Err(for_driver(e)),
        }
    }

    async fn folder(&self, _node: &str) -> Answered<PathBuf> {
        self.only_replies()?;
        let entry = self.tree.storage.entry(&self.node);
        let entry = entry.map_err(|e| for_driver(self.tree.wrong(e)))?;
        if !self.tree.is_own(&entry.kind) {
            return Err(Error::unsupported("a folder for a kind that has none"));
        }
        self.at_folder.store(true, Ordering::Release);
        let folder = self.tree.storage.folder(&self.node);
        folder.map_err(|e| for_driver(self.tree.wrong(e)))
    }

    async fn secret(&self, _node: &str, name: &str) -> Answered<Option<String>> {
        let known = self.is_typed(name) || {
            let known = self.tree.storage.secret(&self.node, name);
            known.map_err(|e| for_driver(self.tree.wrong(e)))?.is_some()
        };
        if !known {
            return Ok(None);
        }
        let stand_in = self.tree.stand_in(&self.node, name);
        stand_in.map(Some).map_err(for_driver)
    }

    async fn name_secret(&self, _node: &str, field: &str, name: &str) -> Answered<()> {
        let mut typed = hold(&self.typed);
        let at = typed.iter().position(|typed| typed.name == field);
        let missing = || Error::broken(format!("nobody typed anything in {field}"));
        let mut one = typed.remove(at.ok_or_else(missing)?);
        typed.retain(|typed| typed.name != name);
        name.clone_into(&mut one.name);
        typed.push(one);
        hold(&self.forgotten).retain(|gone| gone != name);
        Ok(())
    }

    async fn forget_secret(&self, _node: &str, name: &str) -> Answered<()> {
        self.only_replies()?;
        hold(&self.typed).retain(|typed| typed.name != name);
        hold(&self.forgotten).push(name.to_owned());
        Ok(())
    }

    async fn connect(&self, _node: &str, to: &Server) -> Answered<Box<dyn Wire>> {
        self.only_replies()?;
        let allowed = self.tree.allowed().map_err(for_driver)?;
        let secrets = Mine::of(self.whole()?).map_err(for_driver)?;
        self.tree.reach().connect(to, &allowed, secrets).await
    }

    async fn connect_ssh(
        &self,
        _node: &str,
        to: &Server,
        sign_in: &SignIn,
    ) -> Answered<(Box<dyn Wire>, String)> {
        self.only_replies()?;
        let allowed = self.tree.allowed().map_err(for_driver)?;
        let secrets = Mine::of(self.whole()?).map_err(for_driver)?;
        let reach = self.tree.reach();
        reach.connect_ssh(to, sign_in, &allowed, secrets).await
    }

    async fn mac_for(
        &self,
        _node: &str,
        secret: &str,
        host: &str,
        before: &str,
        message: &[u8],
    ) -> Answered<[u8; 32]> {
        self.only_replies()?;
        let secrets = Mine::of(self.whole()?).map_err(for_driver)?;
        nbk_reach::mac_for(&*secrets, secret, host, before, message)
    }

    async fn lookup(&self, _node: &str, name: &str, kind: &str) -> Answered<Vec<String>> {
        self.tree.reach().lookup(name, kind).await
    }

    async fn known(&self, shape: &str, field: &str, value: &Value) -> Answered<Vec<Known>> {
        self.tree.known(shape, field, value).map_err(for_driver)
    }

    async fn mac(&self, _node: &str, secret: &str, bytes: &[u8]) -> Answered<Vec<u8>> {
        let owned = self.owned(secret).map_err(for_driver)?;
        let missing = || Error::not_found(secret.replace('_', " "));
        let key = owned.secret.ok_or_else(missing)?;
        crate::strangers::mac(&key, bytes).map_err(for_driver)
    }

    async fn key(&self, _node: &str, name: &str) -> Answered<Vec<u8>> {
        self.only_replies()?;
        let known = self.owned(name).map_err(for_driver)?.secret;
        if let Some(known) = known {
            return keys::public(&known).map_err(for_driver);
        }
        // Only what comes of an action is kept together with a secret.
        if self.lent || self.run.is_some() {
            return Err(Error::not_found(format!("the key {name}")));
        }
        // It takes a moment, and others wait for this thread.
        let made = tokio::task::spawn_blocking(keys::make).await;
        let made = made.map_err(|e| Error::broken(e.to_string()))?;
        let made = made.map_err(for_driver)?;
        let public = keys::public(&made).map_err(for_driver)?;
        hold(&self.typed).push(Typed {
            name: name.to_owned(),
            secret: made,
            servers: vec![],
        });
        Ok(public)
    }

    async fn sign(&self, _node: &str, name: &str, bytes: &[u8]) -> Answered<Vec<u8>> {
        let key = self.owned(name).map_err(for_driver)?.secret;
        let missing = || Error::not_found(format!("the key {name}"));
        keys::sign(&key.ok_or_else(missing)?, bytes).map_err(for_driver)
    }

    async fn lent(&self, node: &str) -> Answered<(Node, Arc<dyn Host>)> {
        self.tree.lent(node, &self.node).map_err(for_driver)
    }

    async fn leave(&self, _node: &str, arrival: Arrival, bytes: Vec<u8>) -> Answered<()> {
        self.only_replies()?;
        // It asks another driver, and this thread is busy with this one.
        let (tree, node) = (self.tree.clone(), self.node.clone());
        let bytes = Arc::new(bytes);
        let leaving = move || tree.leave_at(&node, &arrival, &bytes);
        let left = tokio::task::spawn_blocking(leaving).await;
        left.map_err(|e| Error::broken(e.to_string()))?
            .map_err(for_driver)
    }

    async fn memo(&self, _node: &str, runner: &str) -> Answered<Value> {
        // It is about everybody's work, and an action answers one person.
        if self.run.is_none() || self.user.is_some() {
            return Err(Error::broken(
                "only a runner may ask what another one knows",
            ));
        }
        let memo = self.tree.storage.memo(&self.node, runner);
        memo.map_err(|e| for_driver(self.tree.wrong(e)))
    }

    async fn seal(&self, _node: &str, about: &str, bytes: &[u8]) -> Answered<String> {
        let secret = Secret::new(bytes);
        let sealed = self.tree.storage.seal(&self.node, about, &secret);
        let sealed = sealed.map_err(|e| for_driver(self.tree.wrong(e)))?;
        Ok(BASE64.encode(sealed))
    }

    async fn unseal(&self, _node: &str, about: &str, sealed: &str) -> Answered<Vec<u8>> {
        // Which of the two it was is for whoever runs the server.
        let wrong = || Error::broken("something here cannot be opened");
        let bytes = BASE64.decode(sealed).map_err(|_| wrong())?;
        match self.tree.storage.unseal(&self.node, about, &bytes) {
            Ok(secret) => Ok(secret.reveal().to_vec()),
            Err(e) => {
                let node = &self.node;
                (self.tree.trouble)(&format!("something in node {node} cannot be opened: {e}"));
                Err(wrong())
            }
        }
    }

    async fn fetch(&self, _node: &str, ask: Ask, most: Option<u64>) -> Answered<Answer> {
        self.only_replies()?;
        let reach = self.tree.reach();
        if let Some(most) = most {
            return reach.fetch_public(ask, most).await;
        }
        let allowed = self.tree.allowed().map_err(for_driver)?;
        let secrets = Mine::of(self.whole()?).map_err(for_driver)?;
        reach.fetch(ask, &allowed, secrets).await
    }

    async fn behind(&self, _node: &str) -> Answered<Option<Behind>> {
        self.acts()?;
        if self.new {
            return Ok(None);
        }
        let id = self.node.parse().map_err(for_driver)?;
        let began = self.run.as_ref().map(|run| run.stood());
        self.tree.behind(&id, began).map_err(for_driver)
    }

    async fn happened(&self, _node: &str, after: Option<i64>, limit: usize) -> Answered<News> {
        self.acts()?;
        // Whoever uses an action may not open what the one behind it can.
        let run = self.run.as_ref().filter(|_| self.user.is_none());
        let run = run.ok_or_else(|| Error::broken("only a runner hears of other places"))?;
        let id = self.node.parse().map_err(for_driver)?;
        if self.tree.stood(&id).map_err(for_driver)? != run.stood() {
            // Somebody turned it on since this began. What happened would count as
            // heard, and nothing would come of it. So it begins again.
            let what = "whoever stands behind this now".into();
            return Err(Error::Unavailable { what });
        }
        self.tree
            .heard_elsewhere(&id, after, limit)
            .map_err(for_driver)
    }

    async fn named(&self, _node: &str, text: &str) -> Answered<String> {
        // Only what they typed, or a driver could try out what there is.
        let typed = hold(&self.said)
            .as_ref()
            .is_some_and(|said| said.contains(text));
        let caller = self.caller.as_ref().filter(|_| typed);
        let missing = || Error::broken("only what is in the input of an action has a name");
        let caller = caller.ok_or_else(missing)?;
        let me = self.tree.me(caller).map_err(for_driver)?;
        let target = text.parse().map_err(for_driver)?;
        let found = self.tree.find_open(&me, &target, false);
        Ok(found.map_err(for_driver)?.at().to_string())
    }

    async fn ask(&self, _node: &str, errand: Errand) -> Answered<Ran> {
        self.acts()?;
        let looks = self.looks_around.load(Ordering::Acquire);
        let asker = match (&self.run, &self.caller) {
            (Some(run), None) => Asker::Runner(run.stood()),
            (None, Some(caller)) if looks => Asker::Caller(caller.clone()),
            // Whatever else is asked ends up in front of others, or would be done
            // by nobody.
            _ => {
                let why = "only a runner can ask, and an action that looks around";
                return Err(Error::broken(why));
            }
        };
        let id = self.node.parse().map_err(for_driver)?;
        // It asks another driver, and this thread is busy with this one.
        let tree = self.tree.clone();
        let asking = move || tree.errand(&id, asker, errand);
        let asked = tokio::task::spawn_blocking(asking).await;
        asked
            .map_err(|e| Error::broken(e.to_string()))?
            .map_err(for_driver)
    }

    fn new_id(&self) -> String {
        // Without random numbers nothing else works either, and the next thing
        // that can fail says so.
        ids::record((self.tree.clock)()).unwrap_or_default()
    }
}

impl Inner {
    /// What a call to a driver can reach.
    pub fn host(&self, node: &str, known: &Kinds, me: Option<&Me>, new: bool) -> Arc<Eyes> {
        self.eyes_for(node, known, me, new, None, false)
    }

    /// Another node, for a driver that works for one which that node gives
    /// something to. It looks empty, and nothing can be saved in it.
    fn lent(&self, node: &str, to: &str) -> Result<(Node, Arc<dyn Host>)> {
        // The same answer if it is not there, or anybody could try.
        let no = || nbk_core::Error::not_found("a node that gives something to this one");
        let (place, entry) = self.place(&stored::id(node)?).map_err(|_| no())?;
        if place.in_trash().is_some() || !self.names(&entry, to)? {
            return Err(no());
        }
        let known = self.drivers.get(&entry.kind)?;
        let host = self.eyes_for(&entry.id, known, None, true, None, true);
        let node = Node {
            id: entry.id,
            kind: entry.kind,
            name: entry.name,
        };
        Ok((node, host))
    }

    /// The same for a runner.
    pub fn host_for(&self, node: &str, known: &Kinds, me: Option<&Me>, run: Arc<Run>) -> Arc<Eyes> {
        self.eyes_for(node, known, me, false, Some(run), false)
    }

    fn eyes_for(
        &self,
        node: &str,
        known: &Kinds,
        me: Option<&Me>,
        new: bool,
        run: Option<Arc<Run>>,
        lent: bool,
    ) -> Arc<Eyes> {
        let personal = known.kind.records.iter().filter(|r| r.personal);
        Arc::new_cyclic(|this| Eyes {
            tree: self.arc(),
            node: node.to_owned(),
            user: me.map(|me| me.id().to_string()),
            caller: me.map(|me| me.caller.clone()),
            brought_by: known.brought_by.clone(),
            is_acting: !known.kind.acts_by.is_empty(),
            said: Mutex::default(),
            personal: personal.map(|r| r.id.clone()).collect(),
            new,
            lent,
            ahead: Mutex::default(),
            adds: Mutex::default(),
            held: Mutex::default(),
            typed: Mutex::default(),
            forgotten: Mutex::default(),
            at_folder: AtomicBool::new(false),
            looks_around: AtomicBool::new(false),
            run,
            this: this.clone(),
        })
    }

    pub fn context(&self, me: &Me, node: Node, level: Level, host: Arc<Eyes>) -> Cx {
        Cx::new(node, self.driver_caller(me, level), me.now, host)
    }

    /// Somebody, as a driver knows them.
    pub fn driver_caller(&self, me: &Me, level: Level) -> Caller {
        if me.is_link() {
            return Caller::stranger();
        }
        let named =
            |c: &&nbk_core::Connection| matches!(c.kind, ConnectionKind::Ai | ConnectionKind::Key);
        let connection = me.connection.as_ref();
        let connection = connection.map(|one| self.connection(&me.person, one));
        Caller {
            user: Some(me.id().to_string()),
            name: me.person.account.name.clone(),
            email: me.person.email(),
            zone: me.zone(),
            through: connection.as_ref().filter(named).map(|c| c.name.clone()),
            ai: me.ai,
            by_itself: me.is_errand(),
            level,
            proved: me.proved(),
        }
    }

    /// The eyes of a caller on a node that is there. Nobody looks through them who
    /// only has a link: a driver would take them for whoever made it, and show
    /// what is only for that person.
    pub fn eyes(&self, me: &Me, at: &Found) -> Result<Arc<Eyes>> {
        if me.is_link() {
            let needs = Level::Read;
            return Err(nbk_core::Error::NoAccess { needs });
        }
        let known = self.drivers.get(&at.entry.kind)?;
        Ok(self.host(&at.entry.id, known, Some(me), false))
    }

    /// The same for using an action. Somebody who only has a link gets the eyes of
    /// nobody, so nothing in there is personal to them. Which actions they can use
    /// was looked at before.
    pub fn eyes_to_act(&self, me: &Me, at: &Found) -> Result<Arc<Eyes>> {
        if !me.is_link() {
            return self.eyes(me, at);
        }
        let known = self.drivers.get(&at.entry.kind)?;
        Ok(self.host(&at.entry.id, known, None, false))
    }

    pub fn cx_with(&self, me: &Me, at: &Found, eyes: Arc<Eyes>) -> Cx {
        let node = Node {
            id: at.entry.id.clone(),
            kind: at.entry.kind.clone(),
            name: at.entry.name.clone(),
        };
        self.context(me, node, at.level.unwrap_or(Level::Read), eyes)
    }

    /// For calls that only look.
    pub fn cx(&self, me: &Me, at: &Found) -> Result<Cx> {
        Ok(self.cx_with(me, at, self.eyes(me, at)?))
    }

    /// Whether storage says that somebody else was first.
    pub fn is_stale(e: &Stored) -> bool {
        matches!(e, Stored::Stale { .. })
    }
}
