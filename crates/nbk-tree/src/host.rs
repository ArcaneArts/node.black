//! What a driver can reach during one call: one node, through the eyes of one
//! person.

use crate::drivers::{Known, OWNER};
use crate::find::Found;
use crate::people::Me;
use crate::{Inner, hold, ids, not_yet};
use nbk_core::{ConnectionKind, Level, Result};
use nbk_driver::{
    Answer, Ask, Blob, Caller, Change, Cx, Error, Host, Is, Node, Place, Query, Record, Server,
    Tally, Value, Wire, async_trait,
};
use nbk_store::{Error as Stored, Held};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The context of one call.
pub(crate) struct Eyes {
    tree: Arc<Inner>,
    node: String,
    /// Whose personal records they are, or `None` for a node by itself.
    user: Option<String>,
    personal: BTreeSet<String>,
    /// The node is only being made, so there is nothing in it yet.
    new: bool,
    /// Blobs that were stored for this call.
    held: Mutex<Vec<Held>>,
}

type Answered<T> = nbk_driver::Result<T>;

/// An error from the core, for a driver that asked for something.
fn for_driver(e: nbk_core::Error) -> Error {
    use nbk_core::Error as Core;
    match e {
        Core::NotFound { what } => Error::NotFound { what },
        Core::BadInput { field, why } => Error::BadInput { field, why },
        Core::NoAccess { needs } => Error::NoAccess { needs },
        Core::Conflict { what, .. } => Error::Conflict { what },
        Core::Unsupported { what } => Error::Unsupported { what },
        Core::Unavailable { what } => Error::Unavailable { what },
        other => Error::Broken {
            why: other.to_string(),
        },
    }
}

impl Eyes {
    /// Keeps a blob until the call is over.
    pub fn hold(&self, blob: Held) {
        hold(&self.held).push(blob);
    }

    pub fn held(&self) -> Vec<Held> {
        hold(&self.held).clone()
    }

    pub fn is_personal(&self, kind: &str) -> bool {
        self.personal.contains(kind)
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
        let mut query = query.clone();
        if self.is_personal(&query.kind) {
            let user = self.user.as_ref()?;
            query.after = query.after.map(|after| Place {
                id: format!("{user}/{}", after.id),
                ..after
            });
            query = query.only(OWNER, Is::Equal, user.as_str());
        }
        Some(query)
    }

    /// One record, and the revision it was read at.
    pub fn one(&self, kind: &str, id: &str) -> Result<(i64, Option<Record>)> {
        let Some(id) = self.stored_id(kind, id).filter(|_| !self.new) else {
            return Ok((0, None));
        };
        match self.tree.storage.record(&self.node, kind, &id) {
            Ok(seen) => Ok((seen.rev, seen.it.map(|record| self.shown(record)))),
            Err(e) => Err(self.tree.wrong(e)),
        }
    }

    pub fn several(&self, query: &Query) -> Result<(i64, Vec<Record>)> {
        let Some(query) = self.narrowed(query).filter(|_| !self.new) else {
            return Ok((0, vec![]));
        };
        let seen = self.tree.storage.records(&self.node, &query);
        let seen = seen.map_err(|e| self.tree.wrong(e))?;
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
        let seen = self.tree.storage.tally(&self.node, &query, by, sums);
        Ok(seen.map_err(|e| self.tree.wrong(e))?.it)
    }

    fn bytes(&self, id: &str) -> Result<Vec<u8>> {
        let blob = self.tree.storage.read_blob(id);
        let mut out = Vec::new();
        let read = blob.map_err(|e| self.tree.wrong(e))?.read_to_end(&mut out);
        read.map_err(|e| {
            (self.tree.trouble)(&format!("blob {id}: {e}"));
            nbk_core::Error::broken("saved bytes are damaged")
        })?;
        Ok(out)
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

    async fn contents(&self, _node: &str) -> Answered<Option<Vec<u8>>> {
        if self.new {
            return Ok(None);
        }
        let found = self.tree.storage.contents(&self.node);
        let found = found.map_err(|e| for_driver(self.tree.wrong(e)))?;
        let bytes = found.it.map(|blob| self.bytes(&blob.id));
        bytes.transpose().map_err(for_driver)
    }

    async fn put_blob(&self, _node: &str, label: &str, bytes: Vec<u8>) -> Answered<Blob> {
        let held = self.tree.storage.put_blob(label, &mut bytes.as_slice());
        let held = held.map_err(|e| for_driver(self.tree.wrong(e)))?;
        let blob = held.blob().clone();
        self.hold(held);
        Ok(blob)
    }

    /// The IDs a driver has are from its own records, or from input that was
    /// checked. So whatever it asks for here is something it may have.
    async fn blob(&self, _node: &str, id: &str) -> Answered<Vec<u8>> {
        self.bytes(id).map_err(for_driver)
    }

    async fn settings(&self, _node: &str) -> Answered<Value> {
        if self.new {
            return Ok(Value::Null);
        }
        let id = self.node.parse().map_err(for_driver)?;
        let place = self.tree.place(&id).map_err(for_driver)?.0;
        Ok(place.bag.own.clone())
    }

    async fn folder(&self, _node: &str) -> Answered<PathBuf> {
        not_yet("a folder of a node's own").map_err(for_driver)
    }

    async fn secret(&self, _node: &str, _name: &str) -> Answered<Option<String>> {
        Ok(None)
    }

    async fn connect(&self, _node: &str, _to: &Server) -> Answered<Box<dyn Wire>> {
        not_yet("connecting to another server").map_err(for_driver)
    }

    async fn fetch(&self, _node: &str, _ask: Ask) -> Answered<Answer> {
        not_yet("asking another server").map_err(for_driver)
    }

    fn new_id(&self) -> String {
        // Without random numbers nothing else works either, and the next thing
        // that can fail says so.
        ids::record((self.tree.clock)()).unwrap_or_default()
    }
}

impl Inner {
    /// What a call to a driver can reach.
    pub fn host(&self, node: &str, known: &Known, user: Option<&str>, new: bool) -> Arc<Eyes> {
        let personal = known.kind.records.iter().filter(|r| r.personal);
        Arc::new(Eyes {
            tree: self.arc(),
            node: node.to_owned(),
            user: user.map(str::to_owned),
            personal: personal.map(|r| r.id.clone()).collect(),
            new,
            held: Mutex::default(),
        })
    }

    pub fn context(&self, me: &Me, node: Node, level: Level, host: Arc<Eyes>) -> Cx {
        let named =
            |c: &&nbk_core::Connection| matches!(c.kind, ConnectionKind::Ai | ConnectionKind::Key);
        let connection = me.connection.as_ref();
        let connection = connection.map(|one| self.connection(&me.person, one));
        let caller = Caller {
            user: Some(me.id().to_string()),
            through: connection.as_ref().filter(named).map(|c| c.name.clone()),
            ai: me.ai,
            level,
        };
        Cx::new(node, caller, me.now, host)
    }

    /// The eyes of a caller on a node that is there.
    pub fn eyes(&self, me: &Me, at: &Found) -> Result<Arc<Eyes>> {
        let known = self.drivers.get(&at.entry.kind)?;
        Ok(self.host(&at.entry.id, known, Some(me.id().as_str()), false))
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
