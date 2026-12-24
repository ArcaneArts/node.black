use super::Id;
use std::path::Path;

/// What can go wrong with a repository.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The `git` program could not be started.
    #[error("Git is needed for this, and {program} could not be started: {why}")]
    NoGit {
        /// What was started.
        program: String,
        /// What the operating system said.
        why: String,
    },
    /// The `git` program does not know how to do this yet. Found out because it
    /// failed.
    #[error("this needs Git {needs} or newer, and {program} is {has}")]
    OldGit {
        /// What was started.
        program: String,
        /// Its version.
        has: String,
        /// The first version that can do it.
        needs: String,
    },
    /// There is no repository in the folder.
    #[error("{folder} is not a Git repository")]
    NotARepository {
        /// Which folder.
        folder: String,
    },
    /// No such branch, tag, commit or file.
    #[error("{what} was not found")]
    NotFound {
        /// What was looked for.
        what: String,
    },
    /// A branch, tag or file is not what the caller last saw.
    #[error("{name} changed in the meantime")]
    Changed {
        /// Which one.
        name: String,
        /// Where a branch or tag points now, if it is still there.
        now: Option<Id>,
    },
    /// The name is in use, or something is in the way. There cannot be a branch
    /// `fix` next to a branch `fix/login`, nor a file where a folder is.
    #[error("{name} cannot be used, because {by} exists")]
    Taken {
        /// The name that was wanted.
        name: String,
        /// What is there already.
        by: String,
    },
    /// What was asked does not make sense.
    #[error("{what}: {why}")]
    BadInput {
        /// Which part.
        what: String,
        /// What is wrong with it.
        why: String,
    },
    /// The two sides have no commit in common, so there is no telling what
    /// either of them changed.
    #[error("the two have no history in common")]
    Unrelated,
    /// Bigger than the limit for this.
    #[error("{what} has {bytes} bytes, and the limit here is {limit}")]
    TooBig {
        /// What it is.
        what: String,
        /// How big it is.
        bytes: u64,
        /// How big it may be.
        limit: u64,
    },
    /// It was stopped after a while.
    #[error("{what} took too long and was stopped")]
    TookTooLong {
        /// What was running.
        what: String,
    },
    /// An object is missing or cannot be read.
    #[error("the repository is damaged: {why}")]
    Damaged {
        /// What is wrong.
        why: String,
    },
    /// The disk or the operating system refused.
    #[error("{file}: {why}")]
    Disk {
        /// Which file.
        file: String,
        /// What it said.
        why: String,
    },
    /// Whoever is connected went away, or sent something that makes no sense.
    #[error("the connection broke: {why}")]
    Connection {
        /// What happened.
        why: String,
    },
    /// Anything else Git said.
    #[error("{what} failed: {why}")]
    Git {
        /// The command, such as `git merge-tree`.
        what: String,
        /// Its own words.
        why: String,
    },
}

/// A result with this module's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(super) fn disk(file: &Path, e: &std::io::Error) -> Self {
        Self::Disk {
            file: file.display().to_string(),
            why: e.to_string(),
        }
    }
    pub(super) fn not_found(what: impl Into<String>) -> Self {
        Self::NotFound { what: what.into() }
    }
    pub(super) fn bad(what: impl Into<String>, why: impl Into<String>) -> Self {
        Self::BadInput {
            what: what.into(),
            why: why.into(),
        }
    }
    pub(super) fn damaged(why: impl ToString) -> Self {
        Self::Damaged {
            why: why.to_string(),
        }
    }
}
