use crate::{Level, Rev};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The one error list, the same through every door. A driver's
/// [`Error`](nbk_driver::Error) is written the same way, and has fewer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, thiserror::Error)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum Error {
    /// Nobody is signed in, or the sign-in has ended.
    #[error("this needs you to sign in")]
    SignedOut,
    /// Somebody cut this connection off, or turned the account off. Only said to
    /// whoever has a key that was real. A device then removes what it had kept.
    #[error("this was cut off")]
    CutOff,
    /// Somebody is signed in, and has to show once more that it is them. After that,
    /// the same request works for a few minutes.
    #[error("show that it is you first, with a passkey or a code from your app")]
    Prove,
    /// There is no such thing.
    #[error("{what} was not found")]
    NotFound {
        /// What was looked for.
        what: String,
    },
    /// The caller needs a higher level. Asking for a path that leads through a
    /// folder they cannot see gives this whether or not there is something.
    #[error("no access: this needs {}", word(*needs))]
    NoAccess {
        /// The level that would be enough.
        needs: Level,
    },
    /// The caller sent something that does not make sense.
    #[error("{field}: {why}")]
    BadInput {
        /// Which field is wrong.
        field: String,
        /// What is wrong with it, written for the person who sent it.
        why: String,
    },
    /// It makes sense, and it is not allowed the way things are now. Moving a
    /// folder into itself, or removing the last Admin.
    #[error("{why}")]
    Refused {
        /// Why, written for the person who tried.
        why: String,
    },
    /// Something with this name is there already.
    #[error("there is something called {name} here already")]
    Taken {
        /// The name that is in the way, as it is written there.
        name: String,
    },
    /// Someone else changed it first. Nothing was saved.
    #[error("{what} changed in the meantime")]
    Conflict {
        /// What changed.
        what: String,
        /// Its revision now, to look at before trying again.
        current: Option<Rev>,
    },
    /// It does not fit: a folder's quota is used up, or the disk is full.
    #[error("there is no room left in {what}")]
    Full {
        /// The folder with the quota, or the server.
        what: String,
    },
    /// This kind of node does not do that.
    #[error("not supported: {what}")]
    Unsupported {
        /// What was asked for.
        what: String,
    },
    /// Something is not answering. Trying again later may work.
    #[error("{what} is not answering")]
    Unavailable {
        /// What did not answer.
        what: String,
    },
    /// Something is wrong with node.black or one of its drivers. Whatever was
    /// asked for was not done.
    #[error("something is broken: {why}")]
    Broken {
        /// What went wrong, written for whoever can fix it.
        why: String,
    },
}

/// A result with the shared [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

fn word(level: Level) -> &'static str {
    match level {
        Level::Read => "Read",
        Level::Write => "Write",
        Level::Admin => "Admin",
    }
}

impl Error {
    /// See [`Error::NotFound`].
    pub fn not_found(what: impl Into<String>) -> Self {
        Self::NotFound { what: what.into() }
    }
    /// See [`Error::BadInput`].
    pub fn bad_input(field: impl Into<String>, why: impl Into<String>) -> Self {
        let (field, why) = (field.into(), why.into());
        Self::BadInput { field, why }
    }
    /// See [`Error::Refused`].
    pub fn refused(why: impl Into<String>) -> Self {
        Self::Refused { why: why.into() }
    }
    /// See [`Error::Unsupported`].
    pub fn unsupported(what: impl Into<String>) -> Self {
        Self::Unsupported { what: what.into() }
    }
    /// See [`Error::Broken`].
    pub fn broken(why: impl Into<String>) -> Self {
        Self::Broken { why: why.into() }
    }
}

impl From<nbk_driver::Error> for Error {
    fn from(e: nbk_driver::Error) -> Self {
        use nbk_driver::Error as Driver;
        match e {
            Driver::NotFound { what } => Self::NotFound { what },
            Driver::BadInput { field, why } => Self::BadInput { field, why },
            Driver::NoAccess { needs } => Self::NoAccess { needs },
            Driver::Conflict { what } => {
                let current = None;
                Self::Conflict { what, current }
            }
            Driver::Unsupported { what } => Self::Unsupported { what },
            Driver::Unavailable { what } => Self::Unavailable { what },
            Driver::Prove => Self::Prove,
            Driver::Broken { why } => Self::Broken { why },
        }
    }
}
