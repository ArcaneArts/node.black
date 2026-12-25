use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The one error list, shared by drivers and every door.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, thiserror::Error)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum Error {
    /// There is no such thing, or the caller may not know there is.
    #[error("{what} was not found")]
    NotFound {
        /// What was looked for.
        what: String,
    },
    /// The caller sent something that does not make sense.
    #[error("{field}: {why}")]
    BadInput {
        /// Which field is wrong.
        field: String,
        /// What is wrong with it, written for the person who sent it.
        why: String,
    },
    /// The caller needs a higher access level.
    #[error("no access: this needs {needs:?}")]
    NoAccess {
        /// The level that would be enough.
        needs: crate::Level,
    },
    /// Someone else changed it first.
    #[error("{what} changed in the meantime")]
    Conflict {
        /// What changed.
        what: String,
    },
    /// This driver does not do that.
    #[error("not supported: {what}")]
    Unsupported {
        /// What was asked for.
        what: String,
    },
    /// Something outside is not answering. Trying again later may work.
    #[error("{what} is not answering")]
    Unavailable {
        /// What did not answer.
        what: String,
    },
    /// Whoever is asking has to show first who they are. A screen asks them, and
    /// then the same call works. See [`Cx::proved`](crate::Cx::proved).
    #[error("show that it is you first, with a passkey or a code from your app")]
    Prove,
    /// A bug in the driver.
    #[error("driver bug: {why}")]
    Broken {
        /// What went wrong, written for the driver's author.
        why: String,
    },
}

/// A result with the shared [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// See [`Error::NotFound`].
    pub fn not_found(what: impl Into<String>) -> Self {
        Self::NotFound { what: what.into() }
    }
    /// See [`Error::BadInput`].
    pub fn bad_input(field: impl Into<String>, why: impl Into<String>) -> Self {
        Self::BadInput {
            field: field.into(),
            why: why.into(),
        }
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
