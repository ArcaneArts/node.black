use std::path::Path;

/// What can go wrong on a device.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The server said no, or could not be reached.
    #[error(transparent)]
    Server(#[from] nbk_core::Error),
    /// The disk of this device is full.
    #[error("there is no room left on this device")]
    Full,
    /// The disk or the operating system of this device refused.
    #[error("{file}: {why}")]
    Disk {
        /// Which file.
        file: String,
        /// What it said.
        why: String,
    },
    /// A file changed while it was being read. It is read again later.
    #[error("{file} is being changed right now")]
    Busy {
        /// Which file.
        file: String,
    },
    /// The server sent something else than it said it would. It is asked for
    /// again.
    #[error("{file} did not arrive the way it was sent")]
    Damaged {
        /// Which file.
        file: String,
    },
    /// Somebody else signed in, and what is here is not theirs. Every person needs a
    /// folder of their own on a device.
    #[error("what is on this device belongs to somebody else")]
    SomebodyElse,
    /// What this device holds was written by a newer version of this program.
    #[error("this was made by a newer version, please update")]
    Newer,
    /// Another program holds the same things.
    #[error("{folder} is in use by another program")]
    InUse {
        /// The folder.
        folder: String,
    },
    /// Something is wrong with this program, or with what it wrote down.
    #[error("something is broken on this device: {why}")]
    Broken {
        /// What went wrong, written for whoever can fix it.
        why: String,
    },
}

/// A result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn broken(why: impl Into<String>) -> Self {
        Self::Broken { why: why.into() }
    }

    /// An error from the operating system, about one file.
    pub(crate) fn io(path: &Path, e: &std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull {
            return Self::Full;
        }
        Self::Disk {
            file: path.display().to_string(),
            why: e.to_string(),
        }
    }

    /// Whether this only means that there is no connection, so that trying again
    /// later is all there is to do.
    pub(crate) fn is_offline(&self) -> bool {
        matches!(self, Self::Server(nbk_core::Error::Unavailable { .. }))
    }

    /// Whether nothing may be shown until the right person signs in.
    pub(crate) fn is_out(&self) -> bool {
        matches!(
            self,
            Self::Server(nbk_core::Error::SignedOut | nbk_core::Error::CutOff) | Self::SomebodyElse
        )
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DiskFull) => Self::Full,
            _ => Self::Disk {
                file: "device.db".into(),
                why: e.to_string(),
            },
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::broken(format!(
            "something that was written down does not make sense: {e}"
        ))
    }
}

/// For whoever talks to the device as if it was the server.
impl From<Error> for nbk_core::Error {
    fn from(e: Error) -> Self {
        match e {
            Error::Server(e) => e,
            Error::Full => Self::Full {
                what: "this device".into(),
            },
            Error::Busy { file } => Self::Unavailable { what: file },
            Error::SomebodyElse => Self::SignedOut,
            other => Self::broken(other.to_string()),
        }
    }
}
