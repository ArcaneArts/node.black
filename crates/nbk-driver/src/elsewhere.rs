//! A folder on another server, such as a bucket or a disk at home.

use crate::{Body, Cx, Error, Fields, Result, Time, Value};
use async_trait::async_trait;
use std::sync::Arc;

/// What a driver does for a folder that is [on another
/// server](crate::Kind::elsewhere). It speaks the protocol and nothing more.
///
/// The core does the rest. What somebody has seen in such a folder is an ordinary
/// file or folder in the tree, so access, comments, links, undo, search and syncing
/// work as everywhere. The core remembers what it last heard about each of them,
/// looks again, and carries over what people changed here.
///
/// - A path is made of the names over there, below the connected folder, with a
///   `/` between two. It never starts with one. The folder itself is empty.
/// - None of these is about somebody. The caller is nobody, and access was
///   checked before.
/// - Each may be asked again after the program died in the middle of it, or after
///   the connection broke and nobody knows whether it happened.
/// - An error is for people, so it never has a path in it. Whoever reads it may not
///   know the folders above.
///
/// | Error | Means |
/// | --- | --- |
/// | [`NotFound`](Error::NotFound) | It is not there |
/// | [`Conflict`](Error::Conflict) | It is not the version that was asked for, or something is there already |
/// | [`Unavailable`](Error::Unavailable) | The server does not answer. It is tried again. |
/// | [`BadInput`](Error::BadInput) | The server says no, and why |
#[async_trait]
pub trait Elsewhere: Send + Sync {
    /// Connects with what somebody typed, before anything is saved. The answer is
    /// what to keep as the settings, with whatever was found out on the way, such
    /// as the key a server showed. Secrets are not in there.
    async fn meet(&self, cx: &Cx, settings: Fields) -> Result<Fields>;

    /// What such a folder can promise, going by its settings.
    fn promises(&self, settings: &Value) -> Promises;

    /// Which folder on which server this is, going by its settings: the same text
    /// for the same folder, whoever connects to it. With other settings it still
    /// has to be the same one, or the core would take everything in it for gone.
    fn place(&self, settings: &Value) -> String;

    /// What is in a folder, in any order. Goes on after what
    /// [`Listed::next`] said the last time.
    async fn list(&self, cx: &Cx, at: &str, next: Option<&str>) -> Result<Listed>;

    /// One thing, or `None` if it is not there.
    async fn look(&self, cx: &Cx, at: &str) -> Result<Option<There>>;

    /// Reads a file from a byte on. [`Body::bytes`] is how much follows.
    /// [`Error::Conflict`] if it is not this version any more, as far as the
    /// server can tell.
    async fn read(&self, cx: &Cx, at: &str, version: &str, from: u64) -> Result<Body>;

    /// Writes a file, all of it or nothing: until the end whoever looks over there
    /// sees what was there before.
    async fn write(&self, cx: &Cx, put: Put) -> Result<There>;

    /// Makes a folder. If there is one, that is fine.
    async fn make_folder(&self, cx: &Cx, at: &str) -> Result<()>;

    /// Moves or renames a file, or a folder with all that is in it.
    ///
    /// [`Error::Conflict`] if something is there already. [`Error::NotFound`] if what
    /// somebody has seen is not where it should come from any more: nothing is, or
    /// something else. Also if that is because an earlier try worked, since what is at
    /// the other end by now could be something else, and the core finds that out. If a
    /// folder takes more than one step and was interrupted, this goes on with the rest.
    async fn rename(&self, cx: &Cx, from: &str, to: &str, what: Seen<'_>) -> Result<()>;

    /// Removes a file if it still is this version, or a folder if it is empty. If
    /// nothing is there, that is fine.
    async fn remove(&self, cx: &Cx, at: &str, what: Seen<'_>) -> Result<()>;
}

/// What can be relied on in a folder on another server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Promises {
    /// The server keeps every version of a file that was replaced or removed, and
    /// [`Elsewhere::read`] gives them later on. Then nothing has to be kept here.
    pub versions: bool,
    /// The server itself refuses to write over a version that nobody has seen.
    /// Without this there is a moment between looking and writing.
    pub guarded: bool,
}

/// One page of what is in a folder over there.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Listed {
    /// What is in it.
    pub things: Vec<There>,
    /// How to ask for the next page, if there is one.
    pub next: Option<String>,
    /// Names of what is there although the server does not say what it is, such as
    /// one that it may not show. What is in neither list counts as gone.
    pub unsure: Vec<String>,
}

/// A file or a folder over there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct There {
    /// Its own name, without the way to it.
    pub name: String,
    /// What is known about a file, or `None` for a folder.
    pub file: Option<FileThere>,
}

/// What a server says about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileThere {
    /// How long it is.
    pub bytes: u64,
    /// When it was last written.
    pub changed: Option<Time>,
    /// Another text as soon as the contents are others, as far as the server can
    /// tell, and the same after it was renamed or moved, if possible.
    pub version: String,
}

/// What somebody has seen over there, and wants to do something with. If it is
/// something else by now, that is not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen<'a> {
    /// A folder.
    Folder,
    /// This version of a file.
    File(&'a str),
}

/// What a file over there may be written over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Over {
    /// Nothing. There must be no file with this name.
    Nothing,
    /// This version, and no other.
    Version(String),
}

/// A file on its way to another server.
pub struct Put {
    /// Where it goes.
    pub at: String,
    /// What it may take the place of. Anything else is [`Error::Conflict`].
    pub over: Over,
    /// How long it is.
    pub bytes: u64,
    /// The SHA-256 of all of it, in lowercase hex.
    pub sha256: String,
    /// The bytes, from anywhere.
    pub from: Arc<dyn Source>,
    /// What an earlier try left, or null.
    pub before: Value,
    /// Notes how far this one got, for the next try. A few times for each file, and
    /// not for every piece of it.
    pub progress: Arc<dyn Progress>,
}

/// Bytes that can be read more than once.
#[async_trait]
pub trait Source: Send + Sync {
    /// All of them after this many.
    async fn open(&self, from: u64) -> Result<Body>;
}

/// Takes down how far something got.
#[async_trait]
pub trait Progress: Send + Sync {
    /// On disk when this returns.
    async fn got(&self, so_far: Value) -> Result<()>;
}

impl There {
    /// A folder.
    pub fn folder(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            file: None,
        }
    }
}

impl Error {
    /// See [`Error::Unavailable`].
    pub fn unavailable(what: impl Into<String>) -> Self {
        Self::Unavailable { what: what.into() }
    }
    /// See [`Error::Conflict`].
    pub fn conflict(what: impl Into<String>) -> Self {
        Self::Conflict { what: what.into() }
    }
}
