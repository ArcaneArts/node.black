//! For a node that does things in other nodes, such as an automation.
//!
//! It never does so by itself. Somebody [stands behind](Stand::Behind) it, for
//! the places it names, and from then on it acts for them with no more than
//! they may do there. That ends when anything it goes by is changed, whoever
//! changed it and however. See [`Kind::acts_by`](crate::Kind::acts_by).

use crate::{Fields, Record, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Who lets a node act for them. Goes in [`Outcome::stand`](crate::Outcome::stand),
/// and only for an action that says so with
/// [`ActionDef::stands`](crate::ActionDef::stands).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
    /// Whoever uses this action does. If they came through an AI or a script,
    /// the node has no more than that, and it ends when that is cut off.
    Behind {
        /// The nodes it may use, with everything in them, as refs. All others
        /// are closed to it, whatever ends up in its hands later.
        places: Vec<String>,
        /// Those of them that it changes something in. Whoever it acts for needs
        /// Write there, and finds out now and not at the first run.
        #[serde(default)]
        changes: Vec<String>,
        /// Another avatar to act as, in place of whoever uses the action. It has to
        /// be one they look after, the same as for connecting an AI to it.
        #[serde(default)]
        avatar: Option<String>,
    },
    /// Nobody does any more. Anybody who may use the action can say so.
    Down,
}

/// Who a node acts for right now, from [`Cx::behind`](crate::Cx::behind).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Behind {
    /// The avatar it acts as, by ID.
    pub user: String,
    /// Who said so. Another one if it acts as an avatar that somebody looks after.
    pub by: String,
    /// When they said so.
    pub at: Time,
    /// The nodes it may use, as refs.
    pub places: Vec<String>,
    /// Those of them that whoever it acts for cannot open any more.
    #[serde(default)]
    pub closed: Vec<String>,
    /// Why it does nothing at the moment, or `None` if it works.
    pub stopped: Option<Stopped>,
}

/// Why a node cannot act for somebody any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// What it goes by is different from what they stood behind.
    Changed,
    /// They are gone or turned off, or what they came through was cut off.
    Gone,
}

/// One thing to do somewhere else, for [`Cx::ask`](crate::Cx::ask).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Errand {
    /// The operation, by its name in the list that everybody uses, such as
    /// `call` or `create`. Not all of them can be used: nothing that decides who
    /// has access, that is about avatars or passwords, that deletes for good, or
    /// that changes another node of this sort.
    pub op: String,
    /// Its input.
    pub input: Fields,
    /// Its own ID, for one that changes something. Sent again, it is not done
    /// again, and gives the first answer. So make it from what it is for, such as
    /// the run and the step.
    pub id: String,
    /// How many others of these are behind this one, see
    /// [`Happening::rounds`].
    #[serde(default)]
    pub rounds: u32,
    /// A record of this node, as `ask/a1`, if this may do no more than each of
    /// those who wrote it. For what somebody set off by hand. The core knows who
    /// they were, so nobody can say it was somebody else.
    #[serde(default)]
    pub with: Option<String>,
    /// Files that go in its input, and where each of them is. They are read there
    /// first, with the same access as everything else.
    #[serde(default)]
    pub files: Vec<FileAt>,
}

/// A file somewhere else, for [`Errand::files`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct FileAt {
    /// Where it is, as a ref: a file, something a driver lists, such as what came
    /// with a mail, or a record that mentions a blob.
    pub at: String,
    /// The blob, by its ID, if `at` is something that mentions it.
    #[serde(default)]
    pub blob: Option<String>,
    /// Where in the input the ID of its blob goes, as a JSON pointer: `/blob` or
    /// `/input/files/0`. There has to be something there, such as null.
    pub into: String,
}

/// What came of an [`Errand`]. An error from [`Cx::ask`](crate::Cx::ask) itself
/// means that nobody knows, and that it can be asked again.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Ran {
    /// The answer of the operation.
    pub answer: Value,
    /// The numbers of the changes it made, to take them back.
    pub changes: Vec<i64>,
    /// The nodes and records it added, as refs.
    pub made: Vec<String>,
    /// Why nothing was done, if nothing was. Asking again would not help.
    pub refused: Option<Refused>,
}

/// Why an [`Errand`] was not done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Refused {
    /// Which error it is, from the list that everybody gets, such as
    /// `no_access`.
    pub error: String,
    /// The input that is wrong, if it is one.
    pub field: Option<String>,
    /// The same in words. This can have something in it from the other node. So it
    /// is for whoever stands behind this one, and not for everybody who can open
    /// it.
    pub why: String,
    /// Set if the node does nothing any more, until somebody stands behind it
    /// again.
    pub stopped: Option<Stopped>,
}

/// What happened at the places a node was given, from
/// [`Cx::happened`](crate::Cx::happened).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct News {
    /// What happened, the first first.
    pub items: Vec<Happening>,
    /// Where to go on. Save it with whatever comes of this.
    pub last: i64,
    /// Whether there is more already.
    pub more: bool,
    /// How many records were left out, because one change touched too many.
    pub left_out: u64,
}

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Happening {
    /// The number of the change.
    pub number: i64,
    /// When.
    pub at: Time,
    /// The node, as a ref.
    pub node: String,
    /// Its kind.
    pub kind: String,
    /// Which of the places it is in or is, as refs. A node may wait at one of them
    /// and only use the others.
    #[serde(default)]
    pub places: Vec<String>,
    /// What was done to it.
    pub what: Done,
    /// Who did it, by ID. `None` for a runner.
    pub user: Option<String>,
    /// How many nodes that act by themselves are behind this. 0 if a person or a
    /// program did it. What the node did itself is never in the list.
    pub rounds: u32,
    /// The last of those, as a ref.
    pub through: Option<String>,
}

/// What was done, in [`Happening::what`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Done {
    /// It was made.
    Made,
    /// Its contents were replaced.
    Wrote,
    /// It was moved here, moved around in here, or renamed.
    Moved,
    /// Somebody was given access, or lost it.
    Shared,
    /// It was put in the trash.
    Trashed,
    /// It was taken out of the trash.
    Restored,
    /// A record in it was added.
    Added {
        /// The record as it was then.
        record: Record,
    },
    /// Some fields of a record changed.
    Changed {
        /// The record as it was after that.
        record: Record,
        /// What the fields that changed held before.
        before: Fields,
    },
    /// A record was removed.
    Removed {
        /// The record as it was before.
        record: Record,
    },
}
