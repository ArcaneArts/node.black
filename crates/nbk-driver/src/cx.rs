use crate::{Blob, Error, Level, Query, Record, Result, Time};
use async_trait::async_trait;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

/// Where a call is happening and who is behind it. The only way a driver can
/// reach anything, and it reaches one node.
pub struct Cx {
    /// The node.
    pub node: Node,
    /// Who is asking.
    pub caller: Caller,
    /// The time. Use this and not the system clock.
    pub now: Time,
    host: Arc<dyn Host>,
}

/// The node a call is about.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Node {
    /// Its permanent ID.
    pub id: String,
    /// Its kind.
    pub kind: String,
    /// Its name right now.
    pub name: String,
}

/// Who is asking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Caller {
    /// The user's ID, or `None` when a runner is working by itself.
    pub user: Option<String>,
    /// The app or AI they are using, if it has a name.
    pub through: Option<String>,
    /// Their level on this node.
    pub level: Level,
}

/// What the core provides. Drivers use [`Cx`] and never this.
#[async_trait]
pub trait Host: Send + Sync {
    /// One record.
    async fn record(&self, node: &str, kind: &str, id: &str) -> Result<Option<Record>>;
    /// Several records.
    async fn records(&self, node: &str, query: &Query) -> Result<Vec<Record>>;
    /// The node's contents, or `None` if it has none yet.
    async fn contents(&self, node: &str) -> Result<Option<Vec<u8>>>;
    /// Saves bytes under a label that storage use is broken down by.
    async fn put_blob(&self, node: &str, label: &str, bytes: Vec<u8>) -> Result<Blob>;
    /// Saved bytes.
    async fn blob(&self, node: &str, id: &str) -> Result<Vec<u8>>;
    /// The node's settings.
    async fn settings(&self, node: &str) -> Result<Value>;
    /// A new unique ID.
    fn new_id(&self) -> String;
}

impl Cx {
    /// Made by the core for each call.
    pub fn new(node: Node, caller: Caller, now: Time, host: Arc<dyn Host>) -> Self {
        Self {
            node,
            caller,
            now,
            host,
        }
    }
    /// One record, or [`Error::NotFound`].
    pub async fn record(&self, kind: &str, id: &str) -> Result<Record> {
        let found = self.host.record(&self.node.id, kind, id).await?;
        found.ok_or_else(|| Error::not_found(format!("{kind} {id}")))
    }
    /// Several records, as they were before this call.
    pub async fn records(&self, query: &Query) -> Result<Vec<Record>> {
        self.host.records(&self.node.id, query).await
    }
    /// The node's contents, or `None` if it has none yet.
    pub async fn contents(&self) -> Result<Option<Vec<u8>>> {
        self.host.contents(&self.node.id).await
    }
    /// Saves bytes, to be named in a [`Change`](crate::Change) or a field.
    /// Bytes that end up in neither are cleaned up. The label is what people
    /// see when they ask what is using the space, such as `attachments`.
    pub async fn put_blob(&self, label: &str, bytes: Vec<u8>) -> Result<Blob> {
        self.host.put_blob(&self.node.id, label, bytes).await
    }
    /// Bytes saved earlier by this node.
    pub async fn blob(&self, id: &str) -> Result<Vec<u8>> {
        self.host.blob(&self.node.id, id).await
    }
    /// What someone chose in this node's settings.
    pub async fn settings(&self) -> Result<Value> {
        self.host.settings(&self.node.id).await
    }
    /// A new unique ID for a record.
    pub fn new_id(&self) -> String {
        self.host.new_id()
    }
}
