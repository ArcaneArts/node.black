//! What is said in the stream of files.
//!
//! One question at a time, and its answer before the next one. Bytes are the
//! contents of a file, in both directions.
//!
//! A path begins with the name of a folder that is given, such as `sam/notes/a.md`.
//! A name that is no text, which Linux allows, is written with a sign of its own for
//! each byte that is none, so that it leads back to the same file.

use serde::{Deserialize, Serialize};

/// What [`Open::ask`](crate::words::Open::ask) is for files.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ask {}

/// A question, or something to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Do {
    /// What is in a folder, by name. With an empty path, the folders that are given.
    List {
        /// The folder.
        at: String,
        /// The name after which to begin.
        after: Option<String>,
        /// How many at most.
        limit: usize,
    },
    /// One thing.
    Get {
        /// Its path.
        at: String,
    },
    /// The contents of a file, or a part of them.
    Read {
        /// The file.
        at: String,
        /// The first byte.
        from: u64,
        /// The byte to stop before.
        to: Option<u64>,
        /// Only if it still has this mark.
        same: Option<String>,
    },
    /// New contents. The answer is how much of them is there from an earlier try, and
    /// the rest comes after that as bytes.
    Put {
        /// The file.
        at: String,
        /// Whose bytes these are. The same for every try, and never for others.
        id: String,
        /// How many there are in the end.
        bytes: u64,
        /// Whether something may be there already.
        over: bool,
        /// Only over something that still has this mark.
        same: Option<String>,
    },
    /// A new folder.
    Folder {
        /// Its path.
        at: String,
    },
    /// Another name or another folder.
    Move {
        /// What.
        at: String,
        /// Its new path. Nothing may be there.
        to: String,
    },
    /// Into the trash of that computer.
    Trash {
        /// What.
        at: String,
    },
}

/// What something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Has more in it.
    Folder,
    /// Can be read.
    File,
    /// Neither, such as a device, a pipe, or a link that leads nowhere or out of what
    /// is given.
    Other,
}

/// Something on a computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thing {
    /// Its path.
    pub path: String,
    /// What it is. For a link, what it leads to.
    pub what: What,
    /// Whether it is a link.
    #[serde(default)]
    pub link: bool,
    /// How large it is, if it is a file.
    pub bytes: Option<u64>,
    /// When it changed, in milliseconds.
    pub changed: Option<i64>,
    /// Another one whenever its contents are.
    pub mark: String,
    /// Whether it may be changed.
    pub change: bool,
}

/// Why something was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// It is not there.
    Missing,
    /// Something else is there.
    Taken,
    /// It is not the same any more.
    Changed,
    /// It is not given, or the system does not allow it.
    Closed,
    /// There is no room.
    Full,
    /// Anything else.
    Other,
}

/// An answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// The first thing in the stream.
    Open {},
    /// Some of what is in a folder. More may follow, until it is done.
    Things(Vec<Thing>),
    /// One thing: what was asked for, or how it is after the change.
    One(Thing),
    /// What comes next are the contents of this, from the byte that was asked for.
    Head(Thing),
    /// So many bytes are there already. Go on from here.
    Have(u64),
    /// That was all.
    Done {},
    /// It was not done.
    No {
        /// Why.
        why: Why,
        /// The same in words.
        text: String,
    },
}
