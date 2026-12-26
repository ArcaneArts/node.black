use crate::{
    Answer, Ask, Behind, Blob, Body, Errand, Error, ID, Is, Level, Moved, News, Outcome, Query,
    Ran, Record, Result, Tally, Time,
};
use async_trait::async_trait;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};

/// Where a call is happening and who is behind it. The only way a driver can
/// reach anything, and it reaches one node.
#[derive(Clone)]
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
    /// The avatar's ID, or `None` when a runner is working by itself.
    pub user: Option<String>,
    /// What people call them.
    pub name: String,
    /// A mail address for them, such as for the author of a commit. If they gave
    /// none, one that is made up and leads nowhere.
    pub email: String,
    /// Their time zone, such as `Europe/Berlin`, for "today" and "at nine". For a
    /// runner it is `UTC`.
    pub zone: String,
    /// The program they are using, if it has a name.
    pub through: Option<String>,
    /// Whether this came over MCP, so an AI is doing it and nobody is there to ask.
    /// It may do what its avatar may, so never say no because of this.
    pub ai: bool,
    /// Whether a node does this for them, such as an automation. Nobody has seen
    /// what it does, so what reaches people outside waits for somebody who has.
    pub by_itself: bool,
    /// Their level on this node.
    pub level: Level,
    /// When they last showed who they are, if that was within the last hour. Use
    /// [`Cx::proved`].
    pub proved: Option<Time>,
    /// Letters that are the same as long as they come in the same way: a person who
    /// signs in, whatever device they use, or one AI, or one key. Whoever signs in to
    /// the same avatar later has others. For what goes on later, such as with
    /// [`wake_me`](crate::Outcome::wake_me): keep it as [`MARK`] beside the avatar, and
    /// look with [`asked_for`](Caller::asked_for) before going on. Otherwise somebody
    /// new would go on with what the one before them began. Empty for nobody.
    #[serde(default)]
    pub mark: String,
}

/// The field that [`Caller::mark`] is kept in, in a record that says for whom something
/// goes on.
pub const MARK: &str = "mark";

impl Caller {
    /// Nobody, for a runner that works by itself.
    pub fn nobody() -> Self {
        Self {
            user: None,
            name: String::new(),
            email: String::new(),
            zone: "UTC".into(),
            through: None,
            ai: false,
            by_itself: false,
            level: Level::Write,
            proved: None,
            mark: String::new(),
        }
    }
    /// Whether it was them who asked for this. `user` is the field with the avatar. A
    /// record from before there were marks has none, and then the avatar has to do.
    pub fn asked_for(&self, record: &Record, user: &str) -> bool {
        let mark = record.text(MARK);
        let same = mark.is_empty() || mark == self.mark;
        same && self.user.as_deref() == Some(record.text(user))
    }
}

impl Caller {
    /// Somebody without an avatar here, who has a link that leads to this node. See
    /// [`ActionDef::by_link`](crate::ActionDef::by_link).
    pub fn stranger() -> Self {
        Self {
            level: Level::Read,
            ..Self::nobody()
        }
    }
    /// Whether this is somebody without an avatar here, and not a runner.
    pub fn is_stranger(&self) -> bool {
        self.user.is_none() && self.level == Level::Read
    }
}

/// An avatar of the organization, as everyone here may know it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Person {
    /// Their ID.
    pub id: String,
    /// What people call them.
    pub name: String,
    /// See [`Caller::email`].
    pub email: String,
    /// The time zone of their avatar, as in [`Caller::zone`]. For a runner that
    /// works for everybody and does something at an hour of their day.
    pub zone: String,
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
    /// Never, also on the internet. Only for what everybody may read along and
    /// does not work otherwise, such as asking a name server. No secret goes out
    /// on it, and it says nothing about who is at the other end. That stays so
    /// after [`Wire::protect`], which then only keeps others on the way from
    /// reading along.
    Open,
}

/// A record of a [`shape`](crate::shapes) in some node, for [`Cx::known`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Known {
    /// The node it is in, by ID.
    pub node: String,
    /// Its own ID in there.
    pub id: String,
    /// Its values, by the names the shape has for them.
    pub fields: crate::Fields,
}

/// Something that came in from outside, for a runner that runs when something
/// [arrives](crate::When::Arrives). A stranger wrote all of it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Arrival {
    /// Who sent it, as far as they said. For a mail, where to say that it did not
    /// arrive, and empty if that is what it is about.
    pub from: String,
    /// The address here that it was for.
    pub to: String,
    /// The thing itself, by the ID of its blob.
    pub blob: String,
    /// Why the door does not believe it, if it does not.
    #[serde(default)]
    pub doubt: Option<String>,
}

impl Arrival {
    /// Reads what a runner got.
    pub fn read(memo: Value) -> Result<Self> {
        let wrong = |e| Error::broken(format!("something arrived that cannot be read: {e}"));
        serde_json::from_value(memo).map_err(wrong)
    }
}

/// How to sign in at a server over SSH, for [`Cx::connect_ssh`]. The texts are
/// stand-ins from [`Cx::secret`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignIn {
    /// The name.
    pub user: String,
    /// The password, if there is one. Also for a server that asks for it in words of
    /// its own.
    pub password: Option<String>,
    /// A private key, in any of the usual ways to write one.
    pub key: Option<String>,
    /// The password that this key is locked with.
    pub phrase: Option<String>,
    /// The key that the server showed the first time, as `SHA256:…`. With another one,
    /// it is not the same server, and nothing is sent. Without this, any will do.
    pub known: Option<String>,
    /// What to talk to there, such as `sftp`.
    pub subsystem: String,
}

/// A connection to another server.
///
/// A stand-in from [`Cx::secret`] that is written to it is replaced with the
/// real secret on the way out, also anywhere inside Base64, as `AUTH PLAIN` wants
/// it. Write the line it is in all at once. Until the connection is protected,
/// it is an error.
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
    /// Everybody's personal records, with whose they are.
    async fn everyones(&self, node: &str, query: &Query) -> Result<Vec<(String, Record)>>;
    /// Counts records and adds up some of their fields.
    async fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Vec<Tally>>;
    /// Another node of the same driver, for a caller who can open it.
    async fn other(&self, node: &str) -> Result<(Node, Level, Arc<dyn Host>)>;
    /// What a node is, for a caller who can open it.
    async fn peek(&self, node: &str) -> Result<Node> {
        Err(Error::not_found(node))
    }
    /// Any operation that only looks, as the caller. See [`Cx::look`].
    async fn look(&self, _operation: &str, _input: Value) -> Result<Value> {
        Err(Error::unsupported("looking around in other nodes"))
    }
    /// Avatars with this ID, or with this in their name or address.
    async fn people(&self, text: &str) -> Result<Vec<Person>>;
    /// Which records changed after a revision.
    async fn changed(&self, node: &str, kind: &str, after: i64, limit: usize)
    -> Result<Vec<Moved>>;
    /// Saves something in the middle of a run.
    async fn save(&self, node: &str, outcome: Outcome) -> Result<()>;
    /// The node's contents, or `None` if it has none yet.
    async fn contents(&self, node: &str) -> Result<Option<Body>>;
    /// The node's contents from a byte on, and which they are.
    async fn contents_from(&self, node: &str, from: u64) -> Result<Option<(Blob, Body)>>;
    /// Saves bytes under a label that storage use is broken down by.
    async fn put_blob(&self, node: &str, label: &str, bytes: Body) -> Result<Blob>;
    /// Saved bytes.
    async fn blob(&self, node: &str, id: &str) -> Result<Body>;
    /// The node's settings.
    async fn settings(&self, node: &str) -> Result<Value>;
    /// The folder of a node that syncs in its own way.
    async fn folder(&self, node: &str) -> Result<PathBuf>;
    /// Whether the caller still has this level.
    async fn still(&self, node: &str, needs: Level) -> Result<()>;
    /// Whether somebody still comes in the way that left this mark.
    async fn still_in(&self, _user: &str, _mark: &str) -> Result<bool> {
        Ok(true)
    }
    /// A stand-in for a secret.
    async fn secret(&self, node: &str, name: &str) -> Result<Option<String>>;
    /// Keeps what was typed in a field under another name.
    async fn name_secret(&self, _node: &str, _field: &str, _name: &str) -> Result<()> {
        Err(Error::unsupported("naming a secret"))
    }
    /// Forgets a secret.
    async fn forget_secret(&self, _node: &str, _name: &str) -> Result<()> {
        Err(Error::unsupported("forgetting a secret"))
    }
    /// Opens a connection to another server.
    async fn connect(&self, node: &str, to: &Server) -> Result<Box<dyn Wire>>;
    /// Signs in at another server over SSH. Also gives the key that it showed.
    async fn connect_ssh(
        &self,
        node: &str,
        to: &Server,
        sign_in: &SignIn,
    ) -> Result<(Box<dyn Wire>, String)>;
    /// The HMAC with SHA-256 of a message, for a server that a secret belongs to.
    async fn mac_for(
        &self,
        node: &str,
        secret: &str,
        host: &str,
        before: &str,
        message: &[u8],
    ) -> Result<[u8; 32]>;
    /// Asks the name servers of the world about a name.
    async fn lookup(&self, node: &str, name: &str, kind: &str) -> Result<Vec<String>>;
    /// Records of a shape with a value in a field, in any node.
    async fn known(&self, shape: &str, field: &str, value: &Value) -> Result<Vec<Known>>;
    /// Signs bytes with a secret, as HMAC with SHA-256.
    async fn mac(&self, node: &str, secret: &str, bytes: &[u8]) -> Result<Vec<u8>>;
    /// The public half of a pair of keys, which is made if there is none.
    async fn key(&self, node: &str, name: &str) -> Result<Vec<u8>>;
    /// Signs bytes with the other half.
    async fn sign(&self, node: &str, name: &str, bytes: &[u8]) -> Result<Vec<u8>>;
    /// Another node that names this one in a shape, for its keys and secrets.
    async fn lent(&self, node: &str) -> Result<(Node, Arc<dyn Host>)>;
    /// Brings something to an address that a node has.
    async fn leave(&self, node: &str, arrival: Arrival, bytes: Vec<u8>) -> Result<()>;
    /// What a runner of this node remembers.
    async fn memo(&self, node: &str, runner: &str) -> Result<Value>;
    /// Seals bytes with the key of the server.
    async fn seal(&self, _node: &str, _about: &str, _bytes: &[u8]) -> Result<String> {
        Err(Error::unsupported("sealing"))
    }
    /// Opens what was sealed.
    async fn unseal(&self, _node: &str, _about: &str, _sealed: &str) -> Result<Vec<u8>> {
        Err(Error::unsupported("sealing"))
    }
    /// Asks another server something over HTTP. With `most`, only on the public
    /// internet, and at most that many bytes.
    async fn fetch(&self, node: &str, ask: Ask, most: Option<u64>) -> Result<Answer>;
    /// Who the node acts for.
    async fn behind(&self, _node: &str) -> Result<Option<Behind>> {
        Ok(None)
    }
    /// What happened at the places the node was given.
    async fn happened(&self, _node: &str, _after: Option<i64>, _limit: usize) -> Result<News> {
        Err(Error::unsupported("hearing of other nodes"))
    }
    /// What a path or a ref in the input leads to.
    async fn named(&self, _node: &str, text: &str) -> Result<String> {
        Ok(text.to_owned())
    }
    /// Does something in another node.
    async fn ask(&self, _node: &str, _errand: Errand) -> Result<Ran> {
        Err(Error::unsupported("doing something in another node"))
    }
    /// A new unique ID.
    fn new_id(&self) -> String;
}

async fn all_of(mut body: Body) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let read = body.from.read_to_end(&mut bytes).await;
    read.map_err(|e| Error::broken(format!("the bytes could not be read: {e}")))?;
    Ok(bytes)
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
    /// Everybody's records of a [`personal`](crate::RecordDef::personal) type,
    /// with whose they are. Only for a runner, such as one that sends reminders
    /// or a message somebody wrote for later. Sorted by avatar after what the
    /// query sorts by, and without [`Query::after`].
    pub async fn everyones(&self, query: &Query) -> Result<Vec<(String, Record)>> {
        if self.caller.user.is_some() {
            return Err(Error::broken("only a runner may see what is personal"));
        }
        self.host.everyones(&self.node.id, query).await
    }
    /// The records with these IDs, in one question, as far as they exist and in
    /// no particular order. For looking up about a thousand at a time.
    pub async fn find_all(&self, kind: &str, ids: &[&str]) -> Result<Vec<Record>> {
        let ids: Vec<Value> = ids.iter().map(|id| Value::from(*id)).collect();
        let query = Query::of(kind, ids.len()).only(ID, Is::OneOf, ids);
        self.records(&query).await
    }
    /// Another node with a kind of the same driver, to read from and nothing
    /// else, such as the table that a field leads to. Takes its ID or a ref.
    /// [`Error::NoAccess`] if the caller cannot open it, and always for a runner
    /// that is nobody.
    pub async fn other(&self, node: &str) -> Result<Self> {
        let id = node.strip_prefix("node:").unwrap_or(node);
        let id = id.split(['#', '/']).next().unwrap_or(id);
        if self.caller.user.is_none() {
            let needs = Level::Read;
            return Err(Error::NoAccess { needs });
        }
        let (node, level, host) = self.host.other(id).await?;
        let caller = Caller {
            level,
            ..self.caller.clone()
        };
        Ok(Self::new(node, caller, self.now, host))
    }
    /// What another node is and what it is called, whoever's driver it belongs to.
    /// For something that whoever is asking has chosen, such as one of their
    /// calendars. Takes its ID or a ref. An error if they cannot open it, and
    /// always for a caller who is nobody.
    pub async fn peek(&self, node: &str) -> Result<Node> {
        if self.caller.user.is_none() {
            let needs = Level::Read;
            return Err(Error::NoAccess { needs });
        }
        self.host.peek(node).await
    }
    /// Does an operation from the one list, such as `query` or `describe`, on any
    /// node, as whoever is asking and with what they may open. Only what looks
    /// works here, and `call` for an action that changes nothing. Takes and gives
    /// what every door does.
    ///
    /// Only for an action that [`looks_around`](crate::ActionDef::looks_around),
    /// which may not save anything. For a node of the same driver there is
    /// [`other`](Cx::other).
    pub async fn look(&self, operation: &str, input: Value) -> Result<Value> {
        self.host.look(operation, input).await
    }
    /// An avatar by ID.
    pub async fn person(&self, id: &str) -> Result<Option<Person>> {
        let found = self.host.people(id).await?;
        Ok(found.into_iter().find(|p| p.id == id))
    }
    /// Avatars with this in their name or address, in any letter case. For a CSV or
    /// a mail that says "Dana".
    pub async fn people(&self, text: &str) -> Result<Vec<Person>> {
        self.host.people(text).await
    }
    /// Which records of a type changed after a revision, the earliest first, each
    /// once with its last change. Also what an undo or an offline device changed,
    /// which is how a driver finds out what it still has to pass on. Start with 0
    /// and go on from the last [`Moved::rev`].
    pub async fn changed(&self, kind: &str, after: i64, limit: usize) -> Result<Vec<Moved>> {
        let node = &self.node.id;
        self.host.changed(node, kind, after, limit).await
    }
    /// Saves something in the middle of a run, only for runners. When it returns,
    /// the changes are safely on disk, and reading shows them. So a runner can
    /// say "sending" before it sends, and know after a crash that it was
    /// interrupted. [`Outcome::memo`] is saved with it.
    pub async fn save(&self, outcome: Outcome) -> Result<()> {
        self.host.save(&self.node.id, outcome).await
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
        match self.open_contents().await? {
            Some(body) => all_of(body).await.map(Some),
            None => Ok(None),
        }
    }
    /// The node's contents, to read bit by bit.
    pub async fn open_contents(&self) -> Result<Option<Body>> {
        self.host.contents(&self.node.id).await
    }
    /// The node's contents from a byte on, and which they are, for a driver that
    /// needs only a part of something large. [`Blob::bytes`] is how long all of it
    /// is, and [`Body::bytes`] how much follows. Damage is only noticed by whoever
    /// reads it from the start to the end.
    pub async fn contents_from(&self, from: u64) -> Result<Option<(Blob, Body)>> {
        self.host.contents_from(&self.node.id, from).await
    }
    /// Saves bytes, to be named in a [`Change`](crate::Change) or a field.
    /// Bytes that end up in neither are cleaned up. The label is what people
    /// see when they ask what is using the space, such as `attachments`.
    pub async fn put_blob(&self, label: &str, bytes: Vec<u8>) -> Result<Blob> {
        self.put_blob_from(label, Body::of(bytes)).await
    }
    /// The same, with bytes that arrive bit by bit and are never all in memory.
    pub async fn put_blob_from(&self, label: &str, bytes: Body) -> Result<Blob> {
        self.host.put_blob(&self.node.id, label, bytes).await
    }
    /// Bytes saved earlier by this node.
    pub async fn blob(&self, id: &str) -> Result<Vec<u8>> {
        all_of(self.open_blob(id).await?).await
    }
    /// The same, to read bit by bit.
    pub async fn open_blob(&self, id: &str) -> Result<Body> {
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
    /// Looks again whether the caller may do this, and gives
    /// [`Error::NoAccess`] if not. By now they may have less access, or none, or
    /// the node may be in the trash.
    ///
    /// For [`answer`](crate::Driver::answer), where somebody decides how long
    /// their request takes. Ask right before something changes. Everywhere else
    /// the core looks again by itself before it saves.
    pub async fn still(&self, needs: Level) -> Result<()> {
        self.host.still(&self.node.id, needs).await
    }
    /// Makes sure that the person who is asking showed who they are within this
    /// time, with a passkey or a code from their app, and gives [`Error::Prove`]
    /// if not. For what somebody at an unlocked computer that is not theirs must
    /// not get, such as a password in a vault. Ask in every call that gives it
    /// out, and not only in the one that opens a screen.
    ///
    /// The core remembers it for an hour, so a longer time is the same as an
    /// hour. It counts for the browser or the app they did it in and for no other.
    /// An AI, a script and a runner never showed anything, and neither did
    /// somebody who acts as someone else.
    pub fn proved(&self, within: Duration) -> Result<()> {
        let within = Time::try_from(within.as_millis()).unwrap_or(Time::MAX);
        let ago = |at: Time| self.now.saturating_sub(at);
        match self.caller.proved.map(ago) {
            Some(ago) if (0..=within).contains(&ago) && !self.caller.ai => Ok(()),
            _ => Err(Error::Prove),
        }
    }
    /// Whether whoever left this [`mark`](Caller::mark) still comes in that way. If not,
    /// nobody will ever go on with what they asked for, and it can say so.
    pub async fn still_in(&self, user: &str, mark: &str) -> Result<bool> {
        self.host.still_in(user, mark).await
    }
    /// A stand-in for a secret somebody typed in a field that holds a
    /// [`Secret`](crate::Holds::Secret), by that field's ID. It is text that
    /// means nothing. Sent through [`connect`](Cx::connect) or
    /// [`fetch`](Cx::fetch), it becomes the real one. So a driver can use a
    /// password and never see it.
    pub async fn secret(&self, name: &str) -> Result<Option<String>> {
        self.host.secret(&self.node.id, name).await
    }
    /// Keeps what somebody just typed in a field under a name of its own, in place of
    /// the ID of the field. For a node that has as many secrets as people want, such as
    /// those for the workflows of a repository. From then on it is
    /// [`secret`](Cx::secret) with that name. Only in the action it was typed in.
    pub async fn name_secret(&self, field: &str, name: &str) -> Result<()> {
        self.host.name_secret(&self.node.id, field, name).await
    }
    /// Forgets a secret, once this action has worked. Taking the action back does not
    /// bring it back.
    pub async fn forget_secret(&self, name: &str) -> Result<()> {
        self.host.forget_secret(&self.node.id, name).await
    }
    /// Opens a connection to another server that somebody with Admin on the node
    /// chose. The core does the TLS. One in a private network has to be allowed by
    /// an Admin of the organization, and an error says so. A secret goes to the
    /// servers it was tried with while it was typed, and to no others, so try it
    /// before saving anything. If the server repeats it,
    /// you read `(hidden)`. Never show a stand-in to anybody.
    pub async fn connect(&self, to: &Server) -> Result<Box<dyn Wire>> {
        self.host.connect(&self.node.id, to).await
    }
    /// Signs in at a server over SSH, and talks to one of its subsystems, such as
    /// `sftp`. The core does the encryption, makes sure that it is the same server as
    /// the last time, and fills in the secrets, so the same rules hold for them and for
    /// the server as in [`connect`](Cx::connect). The answer has the key that the
    /// server showed, to keep it and give it as [`SignIn::known`] from then on. What
    /// [`Server::tls`] says does not count.
    pub async fn connect_ssh(
        &self,
        to: &Server,
        sign_in: &SignIn,
    ) -> Result<(Box<dyn Wire>, String)> {
        self.host.connect_ssh(&self.node.id, to, sign_in).await
    }
    /// The same as [`mac`](Cx::mac) for a secret that belongs to a server, such as the
    /// password of a bucket: `secret` is its stand-in, and `host` the server that hears
    /// of it, which has to be one that the secret is for. The key is `before` and then
    /// the secret, just as somebody typed it. S3 wants `AWS4` before it and the day as
    /// the message.
    pub async fn mac_for(
        &self,
        secret: &str,
        host: &str,
        before: &str,
        message: &[u8],
    ) -> Result<[u8; 32]> {
        self.host
            .mac_for(&self.node.id, secret, host, before, message)
            .await
    }
    /// What the name servers of the world say about a name: `MX` of `example.org`,
    /// each answer written the way a zone file has it, with names that end in a
    /// dot. Empty if there is nothing, [`Error::Unavailable`] if nobody could be
    /// asked, which is also what happens without the internet.
    ///
    /// Whoever runs the name servers sees what is asked, so ask only when somebody
    /// wanted that.
    pub async fn lookup(&self, name: &str, kind: &str) -> Result<Vec<String>> {
        self.host.lookup(&self.node.id, name, kind).await
    }
    /// Records of a [`shape`](crate::shapes) with this value in one of its
    /// fields, in any node of the organization that is not in the trash, this one
    /// included. It is how kinds of different drivers meet, and how something is
    /// found that there may be only one of, such as who looks after a domain.
    /// Those in the node that was made first are in front. If there are two after
    /// all, that one counts, or anybody could take a name from somebody else.
    ///
    /// It does not ask who may open those nodes. So never show anybody more of it
    /// than they have to know, and never where it is.
    pub async fn known(
        &self,
        shape: &str,
        field: &str,
        value: impl Into<Value>,
    ) -> Result<Vec<Known>> {
        self.host.known(shape, field, &value.into()).await
    }
    /// Signs bytes with a secret somebody typed, by the name [`secret`](Cx::secret)
    /// has for it: HMAC with SHA-256. If the secret is Base64, as such keys are,
    /// what it stands for is the key. For protocols where both sides prove that
    /// they know a key and neither says it.
    pub async fn mac(&self, secret: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        self.host.mac(&self.node.id, secret, bytes).await
    }
    /// The public half of a pair of keys that belongs to this node, by a name of
    /// your choice. The core makes the pair if there is none and keeps the other
    /// half, which nobody ever gets. In an action it is there once that has
    /// worked. RSA with 2048 bits, written as `SubjectPublicKeyInfo` in DER, the
    /// one that every mail server can check.
    pub async fn key(&self, name: &str) -> Result<Vec<u8>> {
        self.host.key(&self.node.id, name).await
    }
    /// Signs bytes with the half that stays with the core, as RSA with SHA-256
    /// (PKCS #1 v1.5). [`Error::NotFound`] if there are no such keys.
    pub async fn sign(&self, name: &str, bytes: &[u8]) -> Result<Vec<u8>> {
        self.host.sign(&self.node.id, name, bytes).await
    }
    /// Another node that gives something to this one, by its ID: one with a record
    /// of a [`shape`](crate::shapes) that names this node, such as a domain with an
    /// address that leads here. Whoever wrote that record wanted it so.
    ///
    /// What works there is [`connect`](Cx::connect) with its
    /// [`secret`](Cx::secret)s, [`sign`](Cx::sign) with its keys, and
    /// [`leave`](Cx::leave). There seems to be nothing else in it.
    pub async fn lent(&self, node: &str) -> Result<Self> {
        let (node, host) = self.host.lent(node).await?;
        Ok(Self::new(node, Caller::nobody(), self.now, host))
    }
    /// Brings something to an address of the shape `addresses` that this node has,
    /// as [`Arrival::to`]. Whoever it leads to gets it the way they get everything
    /// from [outside](crate::When::Arrives), and it is saved when this returns.
    /// [`Error::NotFound`] if nobody has that address.
    ///
    /// For something from one address of a domain to another one, which has no
    /// reason to go over the internet. Works for a node that was
    /// [`lent`](Cx::lent).
    pub async fn leave(&self, arrival: Arrival, bytes: Vec<u8>) -> Result<()> {
        self.host.leave(&self.node.id, arrival, bytes).await
    }
    /// What another runner of this node [remembers](Outcome::memo), or null. Only for
    /// a runner.
    pub async fn memo(&self, runner: &str) -> Result<Value> {
        self.host.memo(&self.node.id, runner).await
    }

    /// Encrypts bytes with the key of the server, for a field of a record. It is
    /// the key that passwords for other services are kept with. So neither the
    /// database nor a backup has them in the open, and they come back with one.
    ///
    /// For what a driver has to give back to people, such as a password in a
    /// vault. What only goes to another server is a [`secret`](Cx::secret), which
    /// no driver ever sees. `about` says what it is, such as `entry/e1`, and it
    /// only opens with the same words in the same node. Every time gives another
    /// text, so the same thing twice cannot be noticed.
    pub async fn seal(&self, about: &str, bytes: &[u8]) -> Result<String> {
        self.host.seal(&self.node.id, about, bytes).await
    }
    /// Opens what [`seal`](Cx::seal) made. [`Error::Broken`] if it was not made
    /// here, for this, or if somebody changed it.
    pub async fn unseal(&self, about: &str, sealed: &str) -> Result<Vec<u8>> {
        self.host.unseal(&self.node.id, about, sealed).await
    }
    /// Asks another server something over HTTP, following redirects.
    /// [`Ask::path`] is the whole address. A stand-in for a secret may be in the
    /// address, a header or the body. Only for addresses that somebody with Admin
    /// on the node chose.
    pub async fn fetch(&self, ask: Ask) -> Result<Answer> {
        self.host.fetch(&self.node.id, ask, None).await
    }
    /// The same for an address that a stranger wrote, such as a picture in a
    /// mail. It only reaches the public internet and never this network, also
    /// after a redirect, and ends in an error after `most` bytes.
    pub async fn fetch_public(&self, ask: Ask, most: u64) -> Result<Answer> {
        self.host.fetch(&self.node.id, ask, Some(most)).await
    }
    /// Who this node acts for, if somebody stands behind it. Only for a kind that
    /// [acts](crate::Kind::acts_by).
    pub async fn behind(&self) -> Result<Option<Behind>> {
        self.host.behind(&self.node.id).await
    }
    /// What happened at the places this node was given, as far as whoever stands
    /// behind it may know. Only for a runner.
    ///
    /// Starts after a number, and without one at the moment somebody stood behind
    /// it. Nothing from before that is ever in here. Keep [`News::last`] in the
    /// [memo](Outcome::memo), saved with what comes of this. Then nothing is
    /// missed and nothing is taken twice, wherever the program ends.
    pub async fn happened(&self, after: Option<i64>, limit: usize) -> Result<News> {
        self.host.happened(&self.node.id, after, limit).await
    }
    /// The ref of something that whoever uses this action named, by its path or by
    /// a ref. The same as the core does by itself for a field that holds a
    /// [`Node`](crate::Holds::Node), for one that is somewhere inside
    /// [`Any`](crate::Holds::Any). An error if they cannot open it, or if it is not
    /// in the input of this very call.
    pub async fn named(&self, text: &str) -> Result<String> {
        self.host.named(&self.node.id, text).await
    }
    /// Does one operation in another node.
    ///
    /// A runner does it for whoever stands behind this node. They are looked up
    /// each time, and so is whether they still do.
    ///
    /// In an action that [`looks_around`](crate::ActionDef::looks_around) this can only
    /// look, as the caller. Everywhere else it is refused.
    pub async fn ask(&self, errand: Errand) -> Result<Ran> {
        self.host.ask(&self.node.id, errand).await
    }
    /// A new unique ID for a record.
    pub fn new_id(&self) -> String {
        self.host.new_id()
    }
}
