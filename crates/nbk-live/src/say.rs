//! What a browser and the server say to each other, as JSON. Any connection
//! will do that keeps messages in order.

use crate::Change;
use serde::{Deserialize, Serialize};

/// Somebody who can be in a text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    /// Their account. If something else types for them, such as an AI, it says
    /// that as well, so that the two are not the same.
    pub id: String,
    /// What people call them.
    pub name: String,
    /// Whether what they type is never saved together with what others type. For
    /// an AI, so that the history of the file says which words were its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
}

/// The first thing somebody says.
#[derive(Debug, Clone, Deserialize)]
pub struct Join {
    /// One editor. It keeps this name when it comes back. Another account can use
    /// the same one, and is another editor.
    pub client: String,
    /// The session it was in before, if any.
    #[serde(default)]
    pub session: Option<String>,
    /// How far it had got there.
    #[serde(default)]
    pub version: u64,
}

/// What an editor says after that.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Ask {
    /// Somebody changed something. The next push waits for the answer to this one.
    Push {
        /// The version these are for.
        version: u64,
        /// One after the other.
        changes: Vec<Change>,
    },
    /// Where their cursor is.
    At {
        /// The version these places are in.
        version: u64,
        /// Where each selection starts and ends. Nothing when they look away.
        ranges: Vec<(usize, usize)>,
    },
}

/// One change that everybody has, or gets now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Update {
    /// The editor it came from. Empty when it came from somewhere else, such as
    /// an AI or a program that wrote the file.
    pub client: String,
    /// Who did it.
    pub by: String,
    /// Whether that is somebody whose changes are saved [apart](Who::apart).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
    /// What.
    pub change: Change,
}

/// Somebody in the text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Guest {
    /// Their editor.
    pub client: String,
    /// Who they are.
    pub who: Who,
    /// Where their cursor is.
    pub ranges: Vec<(usize, usize)>,
}

/// What the server says.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Tell {
    /// The answer to joining.
    Welcome {
        /// What this editor is called here, in updates and among the guests.
        client: String,
        /// This time of working on the text.
        session: String,
        /// Where it is now.
        version: u64,
        /// The saved version of the file this grew from.
        revision: i64,
        /// The whole text, unless the editor only missed a few updates.
        text: Option<String>,
        /// What it missed.
        updates: Vec<Update>,
        /// Everybody here.
        here: Vec<Guest>,
        /// Whether this person may change it.
        can_write: bool,
        /// How many changes of this editor have been taken so far, in this
        /// session and in those before. It sends the others.
        accepted: u64,
    },
    /// Changes, in the order everybody gets them. Safe on the server's disk.
    Updates {
        /// The version before the first of them.
        version: u64,
        /// The changes.
        updates: Vec<Update>,
    },
    /// The file now has everything up to this version.
    Saved {
        /// Up to here.
        version: u64,
        /// The new version of the file.
        revision: i64,
    },
    /// Somebody came, moved or left. This is everybody.
    Here {
        /// The version their places are in.
        version: u64,
        /// Who.
        here: Vec<Guest>,
    },
    /// This person may do more or less now.
    Access {
        /// Whether they may change it.
        can_write: bool,
    },
    /// The file could not be saved just now. Nothing is lost, and the server
    /// goes on trying.
    Trouble {
        /// Why.
        why: String,
    },
    /// It is over. What was not confirmed is still in the editor.
    Closed {
        /// Why.
        why: Why,
    },
}

/// Why nobody can work on a text together, or not any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// The file is gone, or this person cannot open it any more.
    Gone,
    /// It is too large for this.
    Large,
    /// The server is stopping, or its disk failed. Joining again is right.
    Stopped,
}
