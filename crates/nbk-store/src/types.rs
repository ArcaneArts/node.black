//! What goes in and comes out. Plain data, with nothing in it about files or
//! SQLite.

use crate::{Held, Secret};
use nbk_driver::{Blob, Fields, Kind, Level, Outcome, Time, Undo, Value};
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
    /// The person behind it, when somebody acts as this user: "Dana, as Sam".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub really: Option<String>,
    /// The time.
    pub at: Time,
    /// A unique ID for this one request. If a request with the same ID was
    /// saved before, nothing is done and the first answer is given again.
    #[serde(skip)]
    pub request: Option<String>,
    /// What a wake that is [theirs](nbk_driver::Wake::mine) and a job are kept with, in
    /// place of `through`. It says more about who it is than people read.
    #[serde(skip)]
    pub way: Option<String>,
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
    /// The user who did it, if that is not whoever makes the change. For things
    /// that are found out later, such as what happened in a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// Tells a user something, saved together with the change it is about.
///
/// A driver says "everyone" or "admins" in its [`Outcome`]. Who that is, and who
/// does not want to know, are questions about access, so the core answers them
/// before it saves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tell {
    /// The user, by ID.
    pub user: String,
    /// If they were told something with the same group in this node and have
    /// not seen it, this takes its place and counts up. Ten refused calls are
    /// one notice.
    pub group: Option<String>,
    /// What they are told. The store does not look inside.
    pub value: Value,
    /// A blob that goes with it. One this node has, or one that comes with the
    /// same change. It stays for as long as the notice does, even if the node
    /// is deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<Blob>,
}

/// Makes a node, together with what its driver wants in it.
#[derive(Debug, Clone)]
pub struct Create {
    /// Its permanent ID: lowercase letters, digits, `-` and `_`.
    pub id: String,
    /// The node it is in. Only the top of the tree has none.
    pub parent: Option<String>,
    /// Its name. No two in the same place may have the same
    /// [key](nbk_core::name_key).
    pub name: String,
    /// Its kind.
    pub kind: Arc<Kind>,
    /// Who makes it.
    pub by: By,
    /// What the driver returned.
    pub outcome: Outcome,
    /// The blobs the outcome mentions.
    pub blobs: Vec<Held>,
    /// What else to set in the same step, such as the account and the first
    /// share of a new user. All of it is part of the first revision.
    pub also: Vec<To>,
    /// Lines for the activity list that are not from the driver.
    pub said: Vec<Line>,
    /// Whom to tell.
    pub tell: Vec<Tell>,
    /// When it was last changed, if that was before it came here.
    pub dated: Option<Time>,
}

/// Saves what a driver returned: all of it or nothing.
///
/// Contents and records are kept in different files, so one save cannot change
/// both. Any node can have records, also one with contents.
#[derive(Debug, Clone)]
pub struct Save {
    /// The node.
    pub node: String,
    /// Its kind.
    pub kind: Arc<Kind>,
    /// Who changes it.
    pub by: By,
    /// What the change was based on: for records, the revision of the inside.
    pub base: Base,
    /// The runner that did this, if one did. Its memo is saved as well.
    pub runner: Option<String>,
    /// If this is from a runner that was asked to run: which one, and the number
    /// from the list of what is [due](crate::Storage::due). That one is used up
    /// with this save. Also set for a run as somebody, which keeps no memo and
    /// so has no `runner` above.
    pub woken: Option<(String, i64)>,
    /// What the driver returned.
    pub outcome: Outcome,
    /// The blobs it mentions that this node did not have before.
    pub blobs: Vec<Held>,
    /// Whom to tell. Instead of the notices in the outcome, which are refused if
    /// they are still there, so none can get lost.
    pub tell: Vec<Tell>,
    /// The user, if this touches nothing but one person's own records, such as
    /// how far they have read. Then the node does not count as changed for
    /// others, and the list of changes says whose it was.
    pub only_for: Option<String>,
    /// How this can be taken back. Kept with the change, because the action that
    /// made it knows and nobody else does.
    pub undo: Undo,
    /// The level somebody needed for it, if the action that made it says so. Then
    /// taking it back needs the same.
    pub needs: Option<Level>,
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
    /// Whom to tell.
    pub tell: Vec<Tell>,
}

/// What an [`Edit`] changes.
///
/// Something that is in the trash keeps its place, and its name is free for
/// others.
#[derive(Debug, Clone, PartialEq)]
pub enum To {
    /// Its name, the node it is in, or both.
    Place {
        /// The node it goes in. Empty for the top, which is in nothing and can only
        /// get another name.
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
    /// Puts it in the trash, or takes it out again.
    Trashed(bool),
    /// Limits it to its own list of who has access, or stops that.
    Limited(bool),
    /// Makes it a link that leads somewhere, or stops that.
    Link(Option<String>),
    /// How it looks, for everybody who sees it.
    Look {
        /// What there is to say about that, or `null` for nothing. The store does not
        /// look inside.
        look: Value,
        /// The blob in there, if it has one. It is one that this node had before, or
        /// the one in `held`.
        picture: Option<String>,
        /// The blob, if it was stored for this. Every one that a node ever had stays
        /// as long as the node does, because taking a change back needs it.
        held: Option<Held>,
    },
    /// A password or key for another service, or `None` to forget it. It is
    /// encrypted on disk, and history only says that it changed.
    Secret {
        /// What it is called in this node.
        name: String,
        /// The secret.
        secret: Option<Secret>,
    },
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

/// An avatar of the organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Account {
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
    /// Its revision now. For a [`Save`] that changes records, the revision of
    /// what is inside it.
    pub rev: Rev,
    /// Its number in the list of changes, for undo. None if nothing changed, or if
    /// the list has not heard of it yet.
    pub change: Option<i64>,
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
    /// The revision of what is inside, if there is a file for that. It has its
    /// own number because one number cannot be kept in two files. A node that
    /// is not made of records gets its file with the first one, such as a
    /// comment.
    pub inside: Option<Rev>,
    /// The size of its contents, if it has any.
    pub bytes: Option<u64>,
    /// The ID of the blob with its contents, if it has any.
    pub hash: Option<String>,
    /// Where those contents are.
    pub lies: Lies,
    /// Whether anybody was given access at this very node, at this revision. Hardly
    /// any file has that, so a list does not have to ask for each.
    pub shared: bool,
    /// Whether it has settings, in the same way.
    pub has_settings: bool,
    /// Whether it is limited to its own list of who has access.
    pub limited: bool,
    /// Where it leads, if it is a link.
    pub link: Option<String>,
    /// How it looks. `null` if nobody said.
    pub look: Value,
    /// Whether anything is in it that is not in the trash.
    pub filled: bool,
    /// When it was put in the trash, if it was. Something in a folder that was
    /// put there does not say so itself.
    pub trashed: Option<Time>,
    /// When it was made.
    pub made: Time,
    /// When it, or something inside it, last changed.
    pub changed: Time,
    /// Who did that.
    pub changed_by: By,
    /// Bytes it uses together with everything below it.
    pub total: Usage,
    /// How many of the bytes that are there now belong to something below it that
    /// is in the trash.
    pub in_trash: u64,
}

/// Something that was read, and the revision it was read at. Base a change on
/// the lowest one you saw.
#[derive(Debug, Clone, PartialEq, Default)]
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
    /// `made`, `contents`, `inside`, `place`, `settings`, `share`, `account`,
    /// `trashed`, `limited`, `link`, `look`, `secret` or `deleted`.
    pub what: String,
    /// The revision before. For `inside`, of what is inside.
    pub before: Rev,
    /// The revision after.
    pub after: Rev,
    /// What it replaced, as far as that is not kept elsewhere.
    pub was: Value,
    /// The user, if it is only about their own records. Nobody else needs to
    /// know.
    pub only_for: Option<String>,
    /// How it can be taken back.
    pub undo: Undo,
    /// The level somebody needed for it, if that is known.
    pub needs: Option<Level>,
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
    /// Where they are.
    pub lies: Lies,
}

/// Where the bytes of some contents are.
///
/// A folder can be on another server. Then what is in its files is over there,
/// and only read when somebody opens one. Such contents take up no room here,
/// and cleaning up and backups do not look for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lies {
    /// In this store.
    #[default]
    Here,
    /// Somewhere else. There may still be a copy here, and nobody relies on it.
    There,
    /// Somewhere else, and nobody has read them so far. So [`Blob::id`] is not
    /// their hash. It is a mark, and other contents have another one.
    Unread,
}

/// What [`Storage::settle`](crate::Storage::settle) found out about one version
/// of a node's contents.
#[derive(Debug, Clone)]
pub enum Settled {
    /// Its bytes are somewhere else by now, and are not needed here any more.
    There,
    /// Its bytes were brought here. If it only had a mark so far, it has their
    /// hash from now on.
    Here(Held),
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
    /// Only what happened in this folder or anywhere below it. What counts is
    /// where something was at the time.
    pub below: Option<String>,
    /// Only what happened in one of these or below it, if there are any. For the
    /// activity list. Each is looked up by itself, so what happened in a few quiet
    /// places is found without going through what happened everywhere else.
    pub within: Vec<String>,
    /// Only by this user.
    pub user: Option<String>,
    /// Only through this app or AI.
    pub through: Option<String>,
    /// Only since this time.
    pub since: Option<Time>,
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
    /// The node and every folder it was in at the time, from the inside out.
    /// Empty for lines from before this was remembered.
    pub above: Vec<String>,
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
    /// The person behind it, when somebody acted as this user.
    pub really: Option<String>,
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

/// Which of the files that people put in the store are sealed on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealedSoFar {
    /// None. Only in a store from before files were sealed.
    Nothing,
    /// The new ones, and not every older one yet.
    NewOnes,
    /// All of them.
    Everything,
}

/// What sealing older files did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sealed {
    /// How many were sealed.
    pub blobs: u64,
    /// How many bytes are in them.
    pub bytes: u64,
    /// The SHA-256 of those that are damaged. They stay as they were.
    pub damaged: Vec<String>,
    /// Whether it has to be called again: it was told to stop before the end, or
    /// somebody was still writing a file that is not sealed.
    pub stopped: bool,
}

/// Something a user was told.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    /// Its number. Later ones have higher numbers.
    pub number: i64,
    /// The node.
    pub node: String,
    /// Its group, if it has one.
    pub group: Option<String>,
    /// How often it happened before it was seen.
    pub times: u64,
    /// What they were told, the last time.
    pub value: Value,
    /// The blob that goes with it.
    pub blob: Option<Blob>,
    /// Who did it, and when, the last time.
    pub by: By,
    /// When it was seen, if it was.
    pub seen: Option<Time>,
}

/// Which notices somebody has seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// All of them.
    All,
    /// These, by number.
    These(Vec<i64>),
    /// Everything about one node, because they opened it.
    Node(String),
}

/// A runner that was asked to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    /// The node.
    pub node: String,
    /// The runner.
    pub runner: String,
    /// The user it runs as, if it was asked for with [`Wake::mine`]. Make the
    /// save it leads to as this user too.
    ///
    /// [`Wake::mine`]: nbk_driver::Wake::mine
    pub user: Option<String>,
    /// The app or AI they asked through, if it has a name. It may do less than
    /// they may, or may have been cut off since.
    pub through: Option<String>,
    /// When.
    pub at: Time,
    /// Its number, for [`Save::woken`]. Unique, so it also makes a good request
    /// ID. Then a run that is repeated after a crash changes nothing.
    pub number: i64,
}

/// Something the core keeps that is in no node, such as an invitation.
#[derive(Debug, Clone, PartialEq)]
pub struct Keep {
    /// What sort of thing it is.
    pub kind: String,
    /// Its name among those.
    pub key: String,
    /// The node it goes with, if there is one. When that is deleted, so is this.
    pub owner: Option<String>,
    /// What to keep, or `None` to forget it.
    pub value: Option<Value>,
}

/// Something that was kept with [`Keep`].
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// Its name.
    pub key: String,
    /// The node it goes with.
    pub owner: Option<String>,
    /// What was kept.
    pub value: Value,
}

/// Something that points at something else. Both are refs, see [`nbk_core::Ref`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pointer {
    /// A node, or a record in one.
    pub from: String,
    /// What it points at.
    pub to: String,
}

/// How the disk of a store is. See [`Storage::disk`](crate::Storage::disk).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiskIs {
    /// It is there and takes what is written.
    There,
    /// It is not there, or takes nothing. Nothing can be saved.
    Gone {
        /// What the system said, for whoever runs this.
        why: String,
    },
    /// It was gone and is there again. The files that were open are of no use any
    /// more, so this store has to be opened again.
    Back,
}
