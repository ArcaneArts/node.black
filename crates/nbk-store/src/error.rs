use crate::Rev;
use std::path::Path;

/// What can go wrong when storing something.
///
/// An error about the disk means a change was **not confirmed**. It is almost
/// always not saved, but if the very last flush failed and the program then
/// died, it can still turn up. Repeating it with the same request ID is safe
/// either way.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// There is no such thing.
    #[error("{what} was not found")]
    NotFound {
        /// What was looked for.
        what: String,
    },
    /// Somebody else changed it first. Nothing was saved.
    #[error("{what} changed in the meantime, the current revision is {current}")]
    Stale {
        /// What changed.
        what: String,
        /// The node's current revision.
        current: Rev,
    },
    /// This cannot be saved the way it was asked. Nothing was.
    #[error("{why}")]
    Refused {
        /// What is wrong with it.
        why: String,
    },
    /// A change mentions a blob that was not stored for this node. Nothing was
    /// saved. After a restart that can be one that was stored and not used yet, so
    /// storing it again helps.
    #[error("blob {hash} was never saved for this node")]
    NoBlob {
        /// Its hash.
        hash: String,
    },
    /// Something else in the same place has this name, or one that some computers
    /// take for the same.
    #[error("there is something called {name} here already")]
    Taken {
        /// The name that is there.
        name: String,
    },
    /// Another program, or another part of this one, has the store open.
    #[error("{folder} is in use by another program")]
    InUse {
        /// The store's folder.
        folder: String,
    },
    /// Something was being put into the store as a whole, and that never ended.
    /// It was not touched. See [`Unfinished`](crate::Unfinished).
    #[error("{folder} was never completed. Remove what is in it and start again")]
    Unfinished {
        /// The store's folder.
        folder: String,
    },
    /// The file is not where it has to be, or there is nothing in it.
    #[error("{file} is missing or empty")]
    Missing {
        /// Which file.
        file: String,
    },
    /// The key of the organization is not there. No other one is made, because
    /// nothing in the store would open with it.
    #[error(
        "the key of this organization is not at {file}. Its files are sealed with it. Put the file \
         back, or type the key with `nbk key --put-back`"
    )]
    NoKey {
        /// Where it should be.
        file: String,
    },
    /// This is a key, and the one of another organization.
    #[error("{file} is not the key of this organization")]
    WrongKey {
        /// Where it is.
        file: String,
    },
    /// The file was made by a newer version of this program. It was not
    /// touched.
    #[error("{file} has version {version}, and this program only knows versions up to {known}")]
    Newer {
        /// Which file.
        file: String,
        /// The file's version.
        version: u32,
        /// The newest version this program can use.
        known: u32,
    },
    /// The file cannot be trusted.
    #[error("{file} is damaged: {why}")]
    Damaged {
        /// Which file.
        file: String,
        /// What is wrong with it.
        why: String,
    },
    /// The disk is full.
    #[error("there is no room left for {file}")]
    Full {
        /// Which file could not grow.
        file: String,
    },
    /// The disk or the operating system refused.
    #[error("{file}: {why}")]
    Disk {
        /// Which file.
        file: String,
        /// What it said.
        why: String,
    },
    /// Whatever the contents were being read from stopped early.
    #[error("the contents stopped arriving: {why}")]
    Source {
        /// What it said.
        why: String,
    },
    /// A bug ended the write this one was grouped with.
    #[error("the write was interrupted")]
    Interrupted,
}

/// A result with the store's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn not_found(what: impl Into<String>) -> Self {
        Self::NotFound { what: what.into() }
    }

    pub(crate) fn refused(why: impl Into<String>) -> Self {
        Self::Refused { why: why.into() }
    }

    /// For whoever looked for the key: a file that is missing is the key.
    pub(crate) fn no_key(self) -> Self {
        match self {
            Self::Missing { file } => Self::NoKey { file },
            e => e,
        }
    }

    /// Whether this was an answer about the change itself, so it is certain
    /// that nothing was saved.
    pub(crate) fn is_refusal(&self) -> bool {
        matches!(
            self,
            Self::NotFound { .. }
                | Self::Stale { .. }
                | Self::Refused { .. }
                | Self::NoBlob { .. }
                | Self::Taken { .. }
        )
    }

    /// An error from the operating system, about one file.
    pub(crate) fn io(path: &Path, e: &std::io::Error) -> Self {
        let file = name(path);
        match e.kind() {
            std::io::ErrorKind::StorageFull => Self::Full { file },
            std::io::ErrorKind::NotFound => Self::Missing { file },
            _ => Self::Disk {
                file,
                why: e.to_string(),
            },
        }
    }

    /// Says which file it was about, if that was not known yet.
    pub(crate) fn about(mut self, path: &Path) -> Self {
        match &mut self {
            Self::Damaged { file, .. } | Self::Full { file } | Self::Disk { file, .. }
                if file.is_empty() =>
            {
                *file = name(path);
            }
            _ => {}
        }
        self
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseCorrupt, DiskFull, NotADatabase};
        let (file, why) = (String::new(), e.to_string());
        match e.sqlite_error_code() {
            Some(DiskFull) => Self::Full { file },
            Some(DatabaseCorrupt | NotADatabase) => Self::Damaged { file, why },
            // "disk I/O error" can be forty things. The number says which one:
            // <https://www.sqlite.org/rescode.html#extrc>
            _ => match e.sqlite_error().map(|e| e.extended_code.get()) {
                Some(code) if code > 0xff => {
                    let why = format!("{why} (SQLite says {code})");
                    Self::Disk { file, why }
                }
                _ => Self::Disk { file, why },
            },
        }
    }
}

fn name(path: &Path) -> String {
    path.display().to_string()
}
