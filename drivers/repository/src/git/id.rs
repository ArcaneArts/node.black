use super::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// The permanent ID of a commit, a folder, a file's contents or a tag: the hash
/// of what is in it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Id(pub(super) gix_hash::ObjectId);

impl Id {
    /// The first seven letters, for people.
    pub fn short(&self) -> String {
        self.0.to_hex_with_len(7).to_string()
    }

    /// The ID of a folder with nothing in it. Every Git knows it.
    pub(super) fn empty_folder() -> Self {
        Self(gix_hash::ObjectId::empty_tree(gix_hash::Kind::Sha1))
    }

    /// Reads an ID that Git wrote, where all zeros mean there is none.
    pub(super) fn from_git(text: &[u8]) -> Result<Option<Self>> {
        let id = gix_hash::ObjectId::from_hex(text)
            .map_err(|_| Error::damaged(format!("{} is no ID", String::from_utf8_lossy(text))))?;
        Ok((!id.is_null()).then_some(Self(id)))
    }

    /// The way Git writes an ID that may be missing.
    pub(super) fn or_zeros(id: Option<Self>) -> String {
        id.map_or_else(|| "0".repeat(40), |id| id.to_string())
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.to_hex().fmt(f)
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({})", self.short())
    }
}

impl FromStr for Id {
    type Err = Error;
    fn from_str(text: &str) -> Result<Self> {
        let id = (text.len() == 40).then(|| gix_hash::ObjectId::from_hex(text.as_bytes()));
        match id {
            Some(Ok(id)) if !id.is_null() => Ok(Self(id)),
            _ => Err(Error::bad(text, "is not the ID of anything in Git")),
        }
    }
}

impl TryFrom<String> for Id {
    type Error = Error;
    fn try_from(text: String) -> Result<Self> {
        text.parse()
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.to_string()
    }
}
