//! A state: everything at one moment.

use crate::backup::Backup;
use crate::stream::{Stream, Writing};
use crate::{Error, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Goes up when an older program could not restore it any more.
pub(crate) const FORMAT: u32 = 1;
/// How long a piece of a list may be.
const LIST: usize = 256 << 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct State {
    pub format: u32,
    /// When it was made, in milliseconds since 1970.
    pub at: i64,
    /// Which version of the program made it.
    pub made_by: String,
    /// The number of the last change in it.
    pub last_change: i64,
    /// [`Database`] lines, sorted by name.
    pub databases: Stream,
    /// The SHA-256 of every blob, sorted, 32 bytes each.
    pub blobs: Stream,
    /// [`InFolder`] lines, sorted by node and path.
    pub folders: Stream,
    /// How many databases, blobs and files in folders, and how many bytes the
    /// databases and folders have together.
    pub counts: Counts,
    /// What was wrong with the organization when this was made, in words. Whatever
    /// that was about is not in this state, or only as it was before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub troubles: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) struct Counts {
    pub databases: u64,
    pub blobs: u64,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Database {
    /// Its path in the store, such as `org.db`.
    pub name: String,
    pub stream: Stream,
}

/// Something in the folder of a node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct InFolder {
    pub node: String,
    /// Its path in that folder.
    pub path: String,
    /// The bytes of the path, if they are not text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    pub it: It,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum It {
    Folder,
    /// A link to this path.
    Link(String),
    File {
        stream: Stream,
        /// Whether it is a program.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        runs: bool,
    },
}

/// Writes a sorted list, one JSON line each.
pub(crate) struct Lines(Writing);

impl Lines {
    pub fn new() -> Self {
        Self(Writing::new(LIST))
    }

    pub fn add(&mut self, to: &mut Backup, key: &str, line: &impl Serialize) -> Result<()> {
        let text = serde_json::to_string(line);
        let text = text.map_err(|e| Error::Refused(format!("a line cannot be written: {e}")))?;
        self.0.write(to, text.as_bytes())?;
        self.0.write(to, b"\n")?;
        // Where a piece ends depends on the line itself, so a new line changes one
        // piece and not all that come after it.
        if Sha256::digest(key.as_bytes())[0] == 0 {
            self.0.cut(to)?;
        }
        Ok(())
    }

    pub fn finish(self, to: &mut Backup) -> Result<Stream> {
        self.0.finish(to)
    }
}

/// Reads such a list.
pub(crate) fn lines<T: DeserializeOwned>(from: &Backup, stream: &Stream) -> Result<Vec<T>> {
    let text = stream.read_all(from)?;
    let lines = text
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    let lines = lines.map(serde_json::from_slice);
    let lines: serde_json::Result<Vec<T>> = lines.collect();
    lines.map_err(|e| Error::damaged("a list", e.to_string()))
}

/// Writes the names of blobs, which have to come sorted.
pub(crate) struct Blobs(Writing);

impl Blobs {
    pub fn new() -> Self {
        Self(Writing::new(LIST))
    }

    pub fn add(&mut self, to: &mut Backup, blob: [u8; 32]) -> Result<()> {
        self.0.write(to, &blob)?;
        if blob[31] == 0 {
            self.0.cut(to)?;
        }
        Ok(())
    }

    pub fn finish(self, to: &mut Backup) -> Result<Stream> {
        self.0.finish(to)
    }
}

pub(crate) fn blobs(from: &Backup, stream: &Stream) -> Result<Vec<[u8; 32]>> {
    let all = stream.read_all(from)?;
    let all = all.chunks(32).map(|blob| blob.try_into());
    let all: std::result::Result<Vec<_>, _> = all.collect();
    all.map_err(|_| Error::damaged("the list of blobs", "a name is cut off"))
}
