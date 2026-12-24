use crate::{Answer, Ask, Blob, Error, Level, Query, Record, Result, Tally, Time};
use async_trait::async_trait;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};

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
    /// Whether an AI is doing this, on somebody's account or on its own.
    pub ai: bool,
    /// Their level on this node.
    pub level: Level,
}

/// Another server, for [`Cx::connect`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Server {
    /// Its name.
    pub host: String,
    /// Its port.
    pub port: u16,
    /// How the connection is protected.
    pub tls: Tls,
}

/// How a connection is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tls {
    /// From the first byte.
    Always,
    /// After some talk in the open: the driver calls [`Wire::protect`].
    Later,
    /// Never. Only for a server on the same computer or network.
    Never,
}

/// A connection to another server.
///
/// A stand-in from [`Cx::secret`] that is written to it is replaced with the
/// real secret on the way out, also when it was put in Base64 by itself. Until
/// the connection is protected, that is an error.
#[async_trait]
pub trait Wire: AsyncRead + AsyncWrite + Send + Unpin {
    /// Turns on TLS, for protocols that ask for it halfway.
    async fn protect(&mut self) -> Result<()>;
}

/// What the core provides. Drivers use [`Cx`] and never this.
#[async_trait]
pub trait Host: Send + Sync {
    /// One record.
    async fn record(&self, node: &str, kind: &str, id: &str) -> Result<Option<Record>>;
    /// Several records.
    async fn records(&self, node: &str, query: &Query) -> Result<Vec<Record>>;
    /// Counts records and adds up some of their fields.
    async fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Vec<Tally>>;
    /// The node's contents, or `None` if it has none yet.
    async fn contents(&self, node: &str) -> Result<Option<Vec<u8>>>;
    /// Saves bytes under a label that storage use is broken down by.
    async fn put_blob(&self, node: &str, label: &str, bytes: Vec<u8>) -> Result<Blob>;
    /// Saved bytes.
    async fn blob(&self, node: &str, id: &str) -> Result<Vec<u8>>;
    /// The node's settings.
    async fn settings(&self, node: &str) -> Result<Value>;
    /// The folder of a node that syncs in its own way.
    async fn folder(&self, node: &str) -> Result<PathBuf>;
    /// A stand-in for a secret.
    async fn secret(&self, node: &str, name: &str) -> Result<Option<String>>;
    /// Opens a connection to another server.
    async fn connect(&self, node: &str, to: &Server) -> Result<Box<dyn Wire>>;
    /// Asks another server something over HTTP.
    async fn fetch(&self, node: &str, ask: Ask) -> Result<Answer>;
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
        let found = self.find(kind, id).await?;
        found.ok_or_else(|| Error::not_found(format!("{kind} {id}")))
    }
    /// One record, if there is one.
    pub async fn find(&self, kind: &str, id: &str) -> Result<Option<Record>> {
        self.host.record(&self.node.id, kind, id).await
    }
    /// Several records, as they were before this call.
    pub async fn records(&self, query: &Query) -> Result<Vec<Record>> {
        self.host.records(&self.node.id, query).await
    }
    /// Every record a query finds, page by page. For types that never grow
    /// large.
    pub async fn all(&self, mut query: Query) -> Result<Vec<Record>> {
        query.limit = 500;
        let mut out = Vec::new();
        loop {
            let page = self.records(&query).await?;
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == query.limit;
            out.extend(page);
            if !full {
                return Ok(out);
            }
        }
    }
    /// How many records a query finds, whatever its limit.
    pub async fn count(&self, query: &Query) -> Result<u64> {
        let all = self.tally(query, None, &[]).await?;
        Ok(all.first().map_or(0, |all| all.count))
    }
    /// Counts what a query finds, whatever its limit, for each value of a field
    /// or all together, and adds up other fields. Sorted by value.
    pub async fn tally(
        &self,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Vec<Tally>> {
        self.host.tally(&self.node.id, query, by, sums).await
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
    /// A real folder on the server that belongs to this node. Only for
    /// [`SyncWay::Own`](crate::SyncWay::Own). The core counts its size and
    /// backs it up, and cannot undo what happens in it.
    pub async fn folder(&self) -> Result<PathBuf> {
        self.host.folder(&self.node.id).await
    }
    /// A stand-in for a secret somebody typed in a field that holds a
    /// [`Secret`](crate::Holds::Secret), by that field's ID. It is text that
    /// means nothing. Sent through [`connect`](Cx::connect) or
    /// [`fetch`](Cx::fetch), it becomes the real one. So a driver can use a
    /// password and never see it.
    pub async fn secret(&self, name: &str) -> Result<Option<String>> {
        self.host.secret(&self.node.id, name).await
    }
    /// Opens a connection to another server. The core does the TLS, and logs
    /// where the node connects to.
    pub async fn connect(&self, to: &Server) -> Result<Box<dyn Wire>> {
        self.host.connect(&self.node.id, to).await
    }
    /// Asks another server something over HTTP, following redirects.
    /// [`Ask::path`] is the whole address.
    pub async fn fetch(&self, ask: Ask) -> Result<Answer> {
        self.host.fetch(&self.node.id, ask).await
    }
    /// A new unique ID for a record.
    pub fn new_id(&self) -> String {
        self.host.new_id()
    }
}
