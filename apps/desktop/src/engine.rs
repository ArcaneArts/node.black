//! What the desktop needs from the sync engine, and nothing more of it.
//!
//! What is about folders and notes comes from the engine as it is. So a reason that is new there
//! has no words here, and this does not compile until it has some.

use crate::places::Chosen;
use nbk_core::{Error, NodeId, Time};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::mpsc::Receiver;

pub use nbk_sync::{Away, Folder, FolderState, NoPlace, Note, Problem, Why};

/// The engine that keeps this computer in step. Everything here answers from this computer, with or
/// without a connection, unless it says otherwise.
pub trait Engine: Send + Sync {
    /// How it is doing.
    fn status(&self) -> Result<Status, Error>;
    /// Stops all traffic, or lets it go on. What is changed meanwhile waits.
    fn pause(&self, on: bool) -> Result<(), Error>;
    /// Tries what is stuck again, now.
    fn again(&self) -> Result<(), Error>;
    /// The server was put back from a backup, and this person looked who can open what. So it gets
    /// what only this computer still has.
    fn give_back(&self) -> Result<(), Error>;
    /// The folders of the tree that somebody chose to always sync.
    fn chosen(&self) -> Result<Vec<Chosen>, Error>;
    /// Chooses whether to always sync a node.
    fn always(&self, node: &NodeId, on: bool) -> Result<(), Error>;
    /// Makes a node from a folder somebody has, and keeps both in step. The folder stays where it
    /// is. Without `into` the node goes in their own folder in the tree, where only they can open
    /// it.
    fn bring(&self, folder: &Path, into: Option<&NodeId>) -> Result<Brought, Error>;
    /// Puts what is in a node in a folder that this app makes, and keeps both in step.
    fn put(&self, node: &NodeId, folder: &Path) -> Result<(), Error>;
    /// Takes a folder this app made off the disk, and does not always sync its node any more. What
    /// was changed in it goes out first. Then only files whose exact contents the server has
    /// confirmed go, and the engine looks at each once more before that. Everything else stays.
    ///
    /// Nobody but the engine may move or delete what is in a folder. It alone knows what the server
    /// has.
    fn put_away(&self, folder: i64) -> Result<(), Error>;
    /// Stops keeping a folder in step. The files on the disk stay as they are.
    fn let_go(&self, folder: i64) -> Result<(), Error>;
    /// Somebody said where a folder is now.
    fn moved(&self, folder: i64, to: &Path) -> Result<(), Error>;
    /// Somebody said what it means that much of a folder is gone.
    fn decide(&self, folder: i64, what: Decide) -> Result<(), Error>;
    /// Writes the work that a [`Note::Kept`] is about to a file, whole or not at all.
    fn save(&self, note: i64, to: &Path) -> Result<(), Error>;
    /// Forgets a note, once somebody has read it. The work it kept goes with it.
    fn dismiss(&self, note: i64) -> Result<(), Error>;
    /// When this person wants to be left alone, as far as this computer knows.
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
    /// Whether nobody is signed in here any more.
    pub signed_out: bool,
    /// Whether somebody cut this computer off, or turned the account off.
    pub cut_off: bool,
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
    /// Whether it only waits for somebody to say that it may go: see [`Engine::give_back`].
    pub held: bool,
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

/// Something that changed, on either side.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// What.
    pub node: NodeId,
    /// What it is called.
    pub name: String,
    /// Who did it. Nobody when it was this person.
    pub who: Option<String>,
    /// What they did, as it goes after a name: `added it`, `moved Launch to Friday`.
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
    /// Whether it is in their own folder.
    pub mine: bool,
}
