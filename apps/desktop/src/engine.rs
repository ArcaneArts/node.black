//! What the desktop needs from the sync engine, and nothing more of it.

use crate::places::Chosen;
use nbk_core::{Error, NodeId, Time};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// The engine that keeps this computer in step. Everything here answers from this computer, with or
/// without a connection.
pub trait Engine: Send + Sync {
    /// How it is doing.
    fn status(&self) -> Result<Status, Error>;
    /// Stops all traffic, or lets it go on. What is changed meanwhile waits.
    fn pause(&self, on: bool) -> Result<(), Error>;
    /// Tries what is stuck again, now.
    fn again(&self) -> Result<(), Error>;
    /// The folders of the tree that somebody chose to always sync.
    fn chosen(&self) -> Result<Vec<Chosen>, Error>;
    /// Makes a node from a folder somebody has, and keeps both in step. The folder stays where it
    /// is. Without `into` it goes in the person's own folder. Answers with the new node.
    fn bring(&self, folder: &Path, into: Option<&NodeId>) -> Result<Brought, Error>;
    /// Puts what is in a node in a folder that this app makes, and keeps both in step.
    fn put(&self, node: &NodeId, folder: &Path) -> Result<(), Error>;
    /// Takes a folder this app made off the disk. Only files whose exact contents the server has
    /// confirmed go, and the engine looks at each once more before that. Everything else stays, and
    /// the folder is [`PutAway`](FolderState::PutAway) with it.
    ///
    /// Nobody but the engine may move or delete what is in a folder. It alone knows what the server
    /// has.
    fn put_away(&self, folder: &str) -> Result<(), Error>;
    /// Stops keeping a folder in step. The files on the disk stay as they are.
    fn let_go(&self, folder: &str) -> Result<(), Error>;
    /// Somebody said where a folder is now.
    fn moved(&self, folder: &str, to: &Path) -> Result<(), Error>;
    /// Somebody said what it means that much of a folder is gone.
    fn decide(&self, folder: &str, what: Decide) -> Result<(), Error>;
    /// Writes the work that a [`Note::Kept`] is about to a file. Never over one that is there.
    fn save(&self, note: i64, to: &Path) -> Result<(), Error>;
    /// Forgets a note, once somebody has read it. The work it kept goes with it.
    fn dismiss(&self, note: i64) -> Result<(), Error>;
    /// When this person wants to be left alone.
    fn quiet(&self) -> nbk_core::NoticeSettings;
    /// Rings whenever something is different, so that whoever shows it asks again.
    fn hear(&self) -> Receiver<Heard>;
}

/// Something is different.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// Look at [`Engine::status`] again.
    Different,
    /// The server has a notice for this person.
    Notice(Box<nbk_core::Notice>),
}

/// How this computer is doing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// Whether the server answered the last time.
    pub online: bool,
    /// Whether the key to the server still works.
    pub signed_out: bool,
    /// Whether somebody paused it.
    pub paused: bool,
    /// How many changes wait to go out.
    pub waiting: usize,
    /// How many things are still to come.
    pub coming: usize,
    /// What is on its way right now.
    pub moving: Vec<Moving>,
    /// The folders on this disk that are kept in step.
    pub folders: Vec<Folder>,
    /// What the server did not take, and why.
    pub stuck: Vec<Stuck>,
    /// What people should know.
    pub notes: Vec<(i64, Note)>,
    /// What is wrong with this computer itself.
    pub trouble: Option<Trouble>,
    /// What changed last, newest first.
    pub lately: Vec<Change>,
}

/// Something on its way.
#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    /// The same for as long as it moves.
    pub id: u64,
    /// The node, if the server knows it already.
    pub node: Option<NodeId>,
    /// What it is called.
    pub name: String,
    /// Whether it goes to the server. Otherwise it comes from there.
    pub up: bool,
    /// How big it is.
    pub bytes: u64,
    /// How much of that is there.
    pub done: u64,
    /// How many bytes a second.
    pub speed: u64,
}

/// Something the server did not take.
#[derive(Debug, Clone, PartialEq)]
pub struct Stuck {
    /// The node.
    pub node: Option<NodeId>,
    /// What it is called.
    pub name: String,
    /// Why.
    pub why: Error,
}

/// A folder on this disk that is kept in step with a node.
#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    /// Which one, for as long as it is connected.
    pub id: String,
    /// Where it is, or was.
    pub path: PathBuf,
    /// What it is in step with.
    pub node: NodeId,
    /// What that is called.
    pub name: String,
    /// Whether this app made the folder. Otherwise somebody had it before.
    pub made: bool,
    /// How it is doing.
    pub state: FolderState,
    /// How many files are left to do.
    pub left: usize,
    /// What is wrong with single files.
    pub problems: Vec<Problem>,
}

/// How a folder is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderState {
    /// Both sides are the same.
    InStep,
    /// Something is still to do.
    Working,
    /// It is not where it was: its disk is unplugged, or somebody moved it. Nothing is removed on
    /// the server because of that.
    Away,
    /// Much of it is gone at once. Nothing happens until somebody says what that means.
    Asks {
        /// How many files are gone.
        gone: usize,
        /// How many there were.
        of: usize,
    },
    /// This person cannot open the node any more. The files stay on this disk.
    Lost,
    /// Nobody keeps it any more, and some files stayed, because the server does not have them.
    PutAway {
        /// How many.
        kept: usize,
    },
}

/// Something about one file that keeps it from being in step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Which file, from the folder on.
    pub file: String,
    /// What is wrong.
    pub why: Why,
}

/// Why one file is not in step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// This disk cannot have a file of that name.
    Name,
    /// The name, or the way to it, is too long for this disk.
    TooLong,
    /// For this disk it is the same name as another one here.
    SameName(String),
    /// It only leads to another file.
    Leads,
    /// It is a repository, and Git takes care of those.
    Repository,
    /// The system does not let us read or write it.
    NotAllowed,
    /// It is in another cloud, and not on this disk.
    Elsewhere,
}

/// What it means that much of a folder is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decide {
    /// It was a mistake. Everything comes back from the server.
    PutBack,
    /// It was meant. It goes in the trash for everybody.
    RemoveEverywhere,
}

/// Something wrong with this computer, which keeps all of it from going on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The disk is full.
    Full,
    /// Something else refused.
    Broken(String),
}

/// Something people should know. It stays until somebody has read it.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// A file was changed here and elsewhere. Both are there, side by side.
    BothKept {
        /// The node that has what came from elsewhere.
        node: NodeId,
        /// What it is called.
        name: String,
        /// What the version from this computer is called now.
        fresh: String,
    },
    /// Something was thrown away here and changed elsewhere, so it is still there.
    Spared {
        /// What.
        node: NodeId,
        /// What it is called.
        name: String,
    },
    /// Work of this person has no place on the server any more. It stays on this computer.
    Kept {
        /// What it was called.
        name: String,
    },
    /// The server said no to a change, and it was taken back.
    Refused {
        /// What it was about.
        node: Option<NodeId>,
        /// What that is called.
        name: String,
        /// Why.
        why: Error,
    },
}

/// Something that changed, on either side.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// What.
    pub node: NodeId,
    /// What it is called.
    pub name: String,
    /// Who did it. Nobody when it was this person.
    pub who: Option<String>,
    /// What they did, as it goes before `by Dana`: `changed` or `added`.
    pub did: String,
    /// When.
    pub at: Time,
}

/// What came of [`Engine::bring`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Brought {
    /// The node it became.
    pub node: NodeId,
    /// What that is called.
    pub name: String,
    /// The path to it in the tree.
    pub place: String,
}
