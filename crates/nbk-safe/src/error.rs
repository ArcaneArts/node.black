use std::io::ErrorKind;
use std::path::Path;

/// What can go wrong with a backup.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The place is not there, such as a disk that is not plugged in. It is never
    /// made again by itself, or the backup would go to the wrong disk.
    #[error("{}", not_there(.place))]
    NotThere {
        /// Where it should be.
        place: String,
    },
    /// This key was not used for this backup.
    #[error("this is not the key of this backup")]
    WrongKey,
    /// A newer version of this program made it.
    #[error("this backup was made by a newer version of this program")]
    Newer,
    /// Something in it cannot be read any more.
    #[error("{what} is damaged: {why}")]
    Damaged {
        /// What.
        what: String,
        /// How that shows.
        why: String,
    },
    /// Something it needs is not in it any more.
    #[error("{what} is missing")]
    Missing {
        /// What.
        what: String,
    },
    /// The place is full.
    #[error("there is no room left for {file}")]
    Full {
        /// Which file did not fit.
        file: String,
    },
    /// The disk or the system refused.
    #[error("{file}: {why}")]
    Disk {
        /// Which file.
        file: String,
        /// What it said.
        why: String,
    },
    /// The server with the backup does not answer, or says no.
    #[error("{place}: {why}")]
    Server {
        /// Where.
        place: String,
        /// What it said, or that it said nothing.
        why: String,
    },
    /// Whoever signs in at the server with the backup may not do this.
    #[error("{place} does not let us {what}")]
    NotAllowed {
        /// Where.
        place: String,
        /// Such as `remove states/one`.
        what: String,
    },
    /// Something that was typed is wrong.
    #[error("{field}: {why}")]
    Input {
        /// Which field.
        field: String,
        /// Why, for whoever typed it.
        why: String,
    },
    /// This cannot be done the way it was asked.
    #[error("{0}")]
    Refused(String),
    /// Somebody asked to stop.
    #[error("it was stopped before it was done")]
    Stopped,
    /// The organization itself could not be read or written.
    #[error(transparent)]
    Store(#[from] nbk_store::Error),
}

fn not_there(place: &str) -> String {
    match place.contains("://") {
        true => format!("there is no backup at {place}"),
        false => format!("there is no backup at {place}. If it is on a disk, is that connected?"),
    }
}

/// A result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn io(path: &Path, e: &std::io::Error) -> Self {
        let file = path.display().to_string();
        match e.kind() {
            ErrorKind::StorageFull => Self::Full { file },
            ErrorKind::NotFound => Self::Missing { what: file },
            _ => Self::Disk {
                file,
                why: e.to_string(),
            },
        }
    }

    pub(crate) fn damaged(what: impl Into<String>, why: impl Into<String>) -> Self {
        Self::Damaged {
            what: what.into(),
            why: why.into(),
        }
    }

    /// Whether only one thing in the backup is wrong, so others can still be read.
    pub(crate) fn is_about_one_thing(&self) -> bool {
        matches!(self, Self::Damaged { .. } | Self::Missing { .. })
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self::Disk {
            file: "the list of what is in the backup".into(),
            why: e.to_string(),
        }
    }
}
