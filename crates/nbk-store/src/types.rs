//! What goes in and comes out. Plain data, with nothing in it about files or
//! SQLite.

use crate::Held;
use nbk_driver::{Blob, Fields, Kind, Level, Outcome, Time, Value};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A revision. The first change to something makes it 1, and every change after
/// that adds 1.
pub type Rev = i64;

/// Who does something, when, and how to recognize it if it is sent again.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct By {
    /// The user, or `None` when a runner works by itself.
    pub user: Option<String>,
    /// The app or AI they use, if it has a name.
    pub through: Option<String>,
    /// The time.
    pub at: Time,
    /// A unique ID for this one request. If a request with the same ID was
    /// saved before, nothing is done and the first answer is given again.
    #[serde(skip)]
    pub request: Option<String>,
}

/// What a change was based on. If somebody else got there first it is refused,
/// with the current revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    /// Refuse if anything in the node changed since this revision. Right for
    /// most changes, because a driver may have looked at everything.
    Whole(Rev),
    /// Refuse only if something this change touches was changed since. For work
    /// that takes long and does not depend on the rest, such as importing mail
    /// while somebody reads it.
    Touched(Rev),
}

/// One line for the activity list, with its sentence, so it can still be read
/// if the driver is gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Which kind of line.
    pub id: String,
    /// The sentence after the person's name: `moved {title} to {start}`.
    pub text: String,
    /// The values the sentence mentions.
    pub values: Fields,
}

/// Makes a node, together with what its driver wants in it.
#[derive(Debug, Clone)]
pub struct Create {
    /// Its permanent ID: lowercase letters, digits, `-` and `_`.
    pub id: String,
    /// The node it is in. Only the top of the tree has none.
    pub parent: Option<String>,
    /// Its name. No two in the same place may be equal.
    pub name: String,
    /// Its kind.
    pub kind: Arc<Kind>,
    /// Who makes it.
    pub by: By,
    /// What the driver returned.
    pub outcome: Outcome,
    /// The blobs the outcome mentions.
    pub blobs: Vec<Held>,
    /// Lines for the activity list that are not from the driver.
    pub said: Vec<Line>,
}

/// Saves what a driver returned: all of it or nothing.
#[derive(Debug, Clone)]
pub struct Save {
    /// The node.
    pub node: String,
    /// Its kind.
    pub kind: Arc<Kind>,
    /// Who changes it.
    pub by: By,
    /// What the change was based on.
    pub base: Base,
    /// The runner that did this, if one did. Its memo is saved as well.
    pub runner: Option<String>,
    /// What the driver returned.
    pub outcome: Outcome,
    /// The blobs it mentions that this node did not have before.
    pub blobs: Vec<Held>,
}

/// Changes a node's place in the tree, or something else about it that has
/// nothing to do with its kind.
#[derive(Debug, Clone)]
pub struct Edit {
    /// The node.
    pub node: String,
    /// Who changes it.
    pub by: By,
    /// The node's revision this was based on.
    pub base: Rev,
    /// What to change.
    pub to: To,
    /// Lines for the activity list.
    pub said: Vec<Line>,
}

/// What an [`Edit`] changes.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// Its name, the node it is in, or both.
    Place {
        /// The node it goes in.
        parent: String,
        /// Its name there.
        name: String,
    },
    /// Its settings.
    Settings(Value),
    /// What one user may do here, or `None` to take that back.
    Share {
        /// The user.
        user: String,
        /// What they get.
        share: Option<Share>,
    },
    /// Makes the node a user, changes the account, or removes it.
    Account(Option<Account>),
}

/// What one user may do in a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    /// Their level.
    pub level: Level,
    /// Whether it stops at this node, and does not count for what is in it.
    pub only_here: bool,
    /// When it ends by itself.
    pub until: Option<Time>,
}

/// A user of the organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Account {
    /// Whether this is an avatar, the account of an AI.
    pub avatar: bool,
    /// When it was disabled, if it is.
    pub disabled: Option<Time>,
}

/// Removes a node for good, with its history. It must be empty. The trash is
/// not this: something in the trash is still a node.
#[derive(Debug, Clone)]
pub struct Delete {
    /// The node.
    pub node: String,
    /// Who removes it.
    pub by: By,
    /// The node's revision this was based on.
    pub base: Rev,
    /// Lines for the activity list.
    pub said: Vec<Line>,
}

/// The answer to a change that is safely on disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    /// The node.
    pub node: String,
    /// Its revision now. For a [`Save`] in a node with a file of its own, the
    /// revision of what is inside it.
    pub rev: Rev,
    /// The driver's answer for the caller.
    pub reply: Value,
    /// The request was saved before, and this is what it was told then.
    pub repeated: bool,
    /// Whether the rest of the store has heard. If not, the change is safe all
    /// the same, and folders and totals show it a little later.
    pub shown: bool,
}

/// One node, as the tree knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its permanent ID.
    pub id: String,
    /// The node it is in.
    pub parent: Option<String>,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: String,
    /// The revision of its place, settings, access and contents.
    pub rev: Rev,
    /// The revision of what is inside, if that has a file of its own. It has
    /// its own number because one number cannot be kept in two files.
    pub inside: Option<Rev>,
    /// The size of its contents, if it has any.
    pub bytes: Option<u64>,
    /// When it was made.
    pub made: Time,
    /// When it, or something inside it, last changed.
    pub changed: Time,
}

/// Something that was read, and the revision it was read at. Base a change on
/// the lowest one you saw.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen<T> {
    /// The node's revision at that moment.
    pub rev: Rev,
    /// What was there.
    pub it: T,
}

/// One entry in the list of changes that syncing reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    /// Its place in the list. Later changes have higher numbers.
    pub number: i64,
    /// The node.
    pub node: String,
    /// Who changed it and when.
    pub by: By,
    /// `made`, `contents`, `inside`, `place`, `settings`, `share`, `account` or
    /// `deleted`.
    pub what: String,
    /// The revision before. For `inside`, of what is inside.
    pub before: Rev,
    /// The revision after.
    pub after: Rev,
    /// What it replaced, as far as that is not kept elsewhere.
    pub was: Value,
}

/// Bytes a node uses under one label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Usage {
    /// What is there now, at full size, even if identical bytes are kept once.
    pub now: u64,
    /// What only older versions still have.
    pub old: u64,
}

/// One change to a record.
#[derive(Debug, Clone, PartialEq)]
pub struct Was {
    /// The revision that changed it.
    pub rev: Rev,
    /// Who, and when.
    pub by: By,
    /// What happened to it.
    pub did: Did,
    /// The values that were replaced, by field. Null means it had none. For a
    /// record that was removed, everything it had.
    pub before: Fields,
}

/// What a change did to a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Did {
    /// It was not there before.
    Added,
    /// Some fields changed.
    Changed,
    /// It is gone.
    Removed,
}

/// One version of a node's contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// The revision that made it.
    pub rev: Rev,
    /// The contents.
    pub blob: Blob,
}

/// Somebody opened something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// The node.
    pub node: String,
    /// What in it, such as one record, if it was not the node itself.
    pub item: Option<String>,
    /// Who, and when.
    pub by: By,
}

/// Which part of the logs to read. Newest first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ask {
    /// Only about this node. What is in its children is not included.
    pub node: Option<String>,
    /// Only by this user.
    pub user: Option<String>,
    /// Only what comes after this one in the list, which is older: the time and
    /// number of the last line on the page before.
    pub before: Option<(Time, i64)>,
    /// How many at most.
    pub limit: usize,
}

/// One line of the activity list.
#[derive(Debug, Clone, PartialEq)]
pub struct Logged {
    /// Its number. Later changes have higher ones.
    pub number: i64,
    /// The node.
    pub node: String,
    /// Who, and when.
    pub by: By,
    /// What they did.
    pub line: Line,
}

/// One line of the access log. Opening the same thing again within five minutes
/// is the same line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opening {
    /// Its number within the month.
    pub number: i64,
    /// The node.
    pub node: String,
    /// What in it.
    pub item: Option<String>,
    /// Who.
    pub user: Option<String>,
    /// The app or AI they used.
    pub through: Option<String>,
    /// The first time.
    pub first: Time,
    /// The last time.
    pub last: Time,
    /// How many times in all.
    pub times: i64,
}

/// What cleaning up removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cleaned {
    /// How many blobs.
    pub blobs: u64,
    /// How many bytes they took.
    pub bytes: u64,
}
