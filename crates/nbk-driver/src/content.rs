use crate::{Error, Fields, Result, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fmt;
use tokio::io::{AsyncRead, AsyncReadExt};

/// One record inside a node, such as an event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Record {
    /// The type of record, from the manifest.
    pub kind: String,
    /// Unique inside the node.
    pub id: String,
    /// Its values.
    pub fields: Fields,
}

impl Record {
    /// A record with nothing in it yet.
    pub fn new(kind: &str, id: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            id: id.into(),
            fields: Fields::new(),
        }
    }
    /// Sets a field.
    pub fn with(mut self, field: &str, value: impl Into<crate::Value>) -> Self {
        self.fields.insert(field.into(), value.into());
        self
    }
    /// A field's text, or an empty string.
    pub fn text(&self, field: &str) -> &str {
        self.fields
            .get(field)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
    }
    /// A field's number or time.
    pub fn number(&self, field: &str) -> Option<i64> {
        self.fields.get(field).and_then(|v| v.as_i64())
    }
    /// Whether a field says yes.
    pub fn yes(&self, field: &str) -> bool {
        self.fields.get(field).and_then(|v| v.as_bool()) == Some(true)
    }
    /// The texts in a field that holds several.
    pub fn texts(&self, field: &str) -> Vec<&str> {
        let all = self.fields.get(field).and_then(|v| v.as_array());
        all.into_iter()
            .flatten()
            .filter_map(|v| v.as_str())
            .collect()
    }
}

/// A file as it is, or would be, on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct File {
    /// Its name, with the ending.
    pub name: String,
    /// Its contents.
    pub bytes: Vec<u8>,
}

/// Saved bytes. Returned by [`Cx::put_blob`](crate::Cx::put_blob).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Blob {
    /// The hash of the contents.
    pub id: String,
    /// How big it is.
    pub bytes: u64,
}

/// Something a driver lists below its node without storing it as a record, such
/// as a branch or a file in a repository.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Thing {
    /// Its path below the node: `main/src/lib.rs`. Never starts with a `/`.
    pub path: String,
    /// What it is.
    pub what: What,
    /// How big it is, if that is known without much work.
    pub bytes: Option<u64>,
    /// When it last changed.
    pub changed: Option<Time>,
    /// Anything else worth showing, such as the last commit.
    pub facts: Fields,
}

/// What a [`Thing`] is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Has more things in it.
    Folder,
    /// Can be read.
    File,
    /// Something of the driver's own, such as `commit`. Can be read or listed
    /// if the driver says so when asked.
    Other(String),
}

/// Something that happened to a [`Thing`], such as a commit that changed a file.
/// The core keeps no history of what it does not store, so the driver tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Past {
    /// Its name in this history, such as the ID of a commit. Whoever wants what
    /// came before it asks with this.
    pub id: String,
    /// When it happened.
    pub at: Time,
    /// Who did it.
    pub who: Author,
    /// What they did, in a few words, such as the first line of a commit.
    pub text: String,
}

/// Who did something that the core has not seen happen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Author {
    /// The ID of the avatar, if the driver knows that it was one of them.
    pub user: Option<String>,
    /// What they are called where it happened. Often somebody without an avatar
    /// here, such as the author of a commit that was imported.
    pub name: String,
}

/// One record that is about to change, for [`Driver::check`] and
/// [`Driver::follow`].
///
/// [`Driver::check`]: crate::Driver::check
/// [`Driver::follow`]: crate::Driver::follow
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Edit {
    /// What it is now, or `None` if it is new.
    pub before: Option<Record>,
    /// What it will be, or `None` if it is being removed.
    pub after: Option<Record>,
}

impl Edit {
    /// The record as it will be, or as it was if it is being removed.
    pub fn record(&self) -> Option<&Record> {
        self.after.as_ref().or(self.before.as_ref())
    }
}

/// That a record changed, see [`Cx::changed`](crate::Cx::changed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Moved {
    /// The record's ID.
    pub id: String,
    /// The revision of the node that changed it last.
    pub rev: i64,
    /// Whether it is gone.
    pub removed: bool,
}

/// Bytes that arrive bit by bit.
pub type Stream = Box<dyn AsyncRead + Send + Unpin>;

/// Something to read, below a node or from another server.
pub struct Body {
    /// How long it is, if that is known.
    pub bytes: Option<u64>,
    /// The bytes.
    pub from: Stream,
}

impl Body {
    /// Bytes that are already here.
    pub fn of(bytes: impl Into<Vec<u8>>) -> Self {
        let bytes = bytes.into();
        Self {
            bytes: Some(bytes.len() as u64),
            from: Box::new(std::io::Cursor::new(bytes)),
        }
    }
    /// Nothing.
    pub fn empty() -> Self {
        Self::of(Vec::new())
    }
    /// Passes over so many bytes, or over all there are. [`Body::bytes`] stays.
    pub async fn skip(&mut self, bytes: u64) -> Result<()> {
        let mut passed = (&mut self.from).take(bytes);
        let read = tokio::io::copy(&mut passed, &mut tokio::io::sink()).await;
        read.map_err(|e| Error::broken(format!("the bytes could not be read: {e}")))?;
        Ok(())
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Body({:?} bytes)", self.bytes)
    }
}

/// A request in a protocol of its own, such as Git over HTTP or SSH. Or one to
/// another server, see [`Cx::fetch`](crate::Cx::fetch).
#[derive(Debug)]
pub struct Ask {
    /// `GET`, `POST` and so on, or `SSH`.
    pub method: String,
    /// For the driver, what comes after the node's own address:
    /// `info/refs`. For SSH, the command: `git-upload-pack`. For another
    /// server, the whole address.
    pub path: String,
    /// What comes after the `?`.
    pub query: String,
    /// Names in lowercase. Over SSH, what the client set in `GIT_PROTOCOL` is
    /// `git-protocol`, as it is over HTTP.
    pub headers: Vec<(String, String)>,
    /// What was sent. Over SSH it keeps coming while the answer goes out.
    pub body: Body,
}

impl Ask {
    /// The first header with this name, given in lowercase.
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
}

/// The answer to an [`Ask`].
#[derive(Debug)]
pub struct Answer {
    /// The HTTP status. Over SSH, 200 means it worked.
    pub status: u16,
    /// Names in lowercase.
    pub headers: Vec<(String, String)>,
    /// What to send back.
    pub body: Body,
}

impl Answer {
    /// The first header with this name, given in lowercase.
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
}

fn header<'a>(all: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = all.iter().find(|(n, _)| n == name);
    found.map(|(_, value)| value.as_str())
}
