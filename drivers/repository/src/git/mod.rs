//! Git, on a bare repository in a folder.
//!
//! Plain Rust that waits: no async, and nothing here knows about nodes or
//! access. Call it from a thread that is allowed to wait.
//!
//! # Who does what
//!
//! | Job | Done by | Why |
//! | --- | --- | --- |
//! | Looking up names, reading commits, folders and files | [gitoxide], in this process | A screen or an index reads many objects, and starting a program for each takes milliseconds instead of microseconds. It is Rust, so a broken object is an error and not a hole. |
//! | Serving clone, fetch and push | `git upload-pack`, `git receive-pack` | gitoxide has no server side |
//! | Merging, walking history, renames, blame, search, archives, import | `git` | The answers have to be the ones people get from their own Git |
//! | Changing branches and tags | `git update-ref` | It takes the same locks as a push that arrives at that moment |
//! | Comparing the lines of two files | [imara-diff], in this process | It gives lines, where Git gives text to take apart |
//!
//! libgit2 is not used. It would be a second opinion on every one of these
//! questions, in C, reading files other people made.
//!
//! [gitoxide]: https://github.com/GitoxideLabs/gitoxide
//! [imara-diff]: https://github.com/pascalkuthe/imara-diff
//!
//! # How `git` is run
//!
//! With an empty environment and none of this computer's Git settings, so it
//! behaves the same everywhere. It cannot ask for a password, use the network
//! or run hooks other than ours. Everything has a time limit except serving,
//! which lasts as long as whoever is connected.
//!
//! Nothing checks beforehand whether `git` is there or new enough. When a call
//! fails, [`Error::NoGit`] or [`Error::OldGit`] says so.

mod archive;
mod blame;
mod care;
mod commits;
mod compare;
mod disk;
mod error;
mod graph;
mod id;
mod import;
mod merge;
mod mirror;
mod objects;
mod path;
mod refs;
mod run;
mod scratch;
mod search;
mod serve;
mod tree;
mod write;

pub use archive::{Archive, Format};
pub use blame::{Blame, Blamed};
pub use care::Tidy;
pub use commits::{Commit, Log, LogPage, LogPlace, Past, Person, Row, Seek};
pub use compare::{Changes, Draw, FileChange, FileDiff, Hunk, Line, LineKind, Shown, What};
pub use error::{Error, Result};
pub use graph::Strand;
pub use id::Id;
pub use merge::{Check, Conflict, Conflicts, How, Merge, Merged, Part, Side, Solved, Take};
pub use mirror::{Carry, Mirrored, Request};
pub use path::RepoPath;
pub use refs::{Branch, Branches, Move, RefChange, Tag};
pub use search::{Found, FoundLine, Matches, Search};
pub use serve::{Door, Input, Output, Service, Session, Style, gunzip};
pub use tree::{Entry, EntryKind, Folder, Submodule};
pub use write::{Content, Edit, NewCommit};

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The `git` program. Cheap to copy.
#[derive(Debug, Clone)]
pub struct Git {
    program: Arc<Path>,
}

impl Default for Git {
    /// The `git` that is found on the `PATH`.
    fn default() -> Self {
        Self::at("git")
    }
}

impl Git {
    /// A particular `git`.
    pub fn at(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into().into(),
        }
    }

    /// Makes a new, empty, bare repository. `folder` must be missing or empty.
    /// `main` is the name of the branch people start on.
    pub fn make(&self, folder: &Path, main: &str) -> Result<Repo> {
        import::make(self, folder, main)
    }

    /// Makes a repository with the branches, tags and notes of another one: a
    /// folder with a repository in it, or a Git bundle. The source is only
    /// read. If this fails, nothing is left behind.
    pub fn import(&self, from: &Path, folder: &Path) -> Result<Repo> {
        import::import(self, from, folder)
    }

    /// Makes a repository beside another one, or opens it if it is there. It
    /// can use every object of the other one, and the other one knows nothing
    /// about it.
    pub fn beside(&self, other: &Path, folder: &Path) -> Result<Repo> {
        import::beside(self, other, folder)
    }

    /// Opens a bare repository.
    pub fn open(&self, folder: &Path) -> Result<Repo> {
        Repo::open(self, folder)
    }

    /// What `git --version` says, such as `2.54.0`.
    pub fn version(&self) -> Result<String> {
        run::version(self).map(|(text, _)| text)
    }
}

/// A bare repository. Can be used from many threads at once, and next to other
/// programs that use the same folder. Cheap to copy.
#[derive(Clone)]
pub struct Repo {
    git: Git,
    folder: PathBuf,
    /// Whose name goes in the record of where branches were.
    who: Option<String>,
    /// Whether a job of a workflow does it for them.
    by_job: bool,
    objects: Arc<gix_odb::Store>,
}

impl Repo {
    fn open(git: &Git, folder: &Path) -> Result<Self> {
        let folder = std::path::absolute(folder).map_err(|e| Error::disk(folder, &e))?;
        let missing = || Error::NotARepository {
            folder: folder.display().to_string(),
        };
        let objects = objects::store(&folder.join("objects")).map_err(|_| missing())?;
        let repo = Self {
            git: git.clone(),
            folder: folder.clone(),
            who: None,
            by_job: false,
            objects,
        };
        // Every repository has this, also an empty one.
        repo.default_branch().map_err(|_| missing())?;
        Ok(repo)
    }

    /// Where it is.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The same repository, used by someone in particular. Git notes them down
    /// next to every branch they move, and [`moves`](Repo::moves) reads it.
    pub fn used_by(mut self, who: &str) -> Self {
        self.who = Some(who.into());
        self
    }

    /// The same, when a job does it for them with the key of its run.
    pub fn by_job(mut self) -> Self {
        self.by_job = true;
        self
    }

    /// The `git` it uses.
    pub fn git(&self) -> &Git {
        &self.git
    }
}

impl std::fmt::Debug for Repo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Repo").field(&self.folder).finish()
    }
}

/// Repositories are shared between the threads of a server.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Repo>();
};
