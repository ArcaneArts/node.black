use serde::{Deserialize, Serialize};

/// Why a file could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum Error {
    /// It is something else, whatever its name says.
    #[error("this is not {what}")]
    NotThat {
        /// What was expected, such as `a calendar file`.
        what: String,
    },
    /// It is the right kind of file, and broken.
    #[error("this file is damaged: {why}")]
    Damaged {
        /// What is wrong with it.
        why: String,
    },
    /// It uses something we chose not to read.
    #[error("{what} cannot be read here")]
    Unsupported {
        /// What it uses.
        what: String,
    },
    /// The file has no such part.
    #[error("there is no {what} in this file")]
    Missing {
        /// What was asked for.
        what: String,
    },
    /// Reading it would take more than it may.
    #[error("reading this file takes too much {0}", limit.word())]
    TooMuch {
        /// What ran out.
        limit: Limit,
    },
    /// The reader died on it. That is a bug in the reader, and the file is
    /// worth keeping.
    #[error("the reader crashed on this file")]
    Crashed {
        /// The reader's last words, for a log and not for people. They may
        /// hold a bit of the file.
        how: String,
    },
    /// The process that reads files did not start or did not make sense.
    /// Nothing is wrong with the file.
    #[error("the file reader is not working: {why}")]
    NotWorking {
        /// What happened.
        why: String,
    },
}

/// What a file can take too much of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// It took too long.
    Time,
    /// It needed too much memory.
    Memory,
    /// The file is too large to read.
    Input,
    /// The answer would be too large.
    Output,
    /// Things inside things inside things.
    Nesting,
}

impl Limit {
    fn word(self) -> &'static str {
        match self {
            Self::Time => "time",
            Self::Memory => "memory",
            Self::Input => "room",
            Self::Output => "room to show",
            Self::Nesting => "nesting",
        }
    }
}

/// A result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// See [`Error::NotThat`].
    pub fn not_that(what: impl Into<String>) -> Self {
        Self::NotThat { what: what.into() }
    }
    /// See [`Error::Damaged`].
    pub fn damaged(why: impl Into<String>) -> Self {
        Self::Damaged { why: why.into() }
    }
    /// See [`Error::Unsupported`].
    pub fn unsupported(what: impl Into<String>) -> Self {
        Self::Unsupported { what: what.into() }
    }
    /// See [`Error::Missing`].
    pub fn missing(what: impl Into<String>) -> Self {
        Self::Missing { what: what.into() }
    }
    /// See [`Error::TooMuch`].
    pub fn too_much(limit: Limit) -> Self {
        Self::TooMuch { limit }
    }
    /// See [`Error::NotWorking`].
    pub fn not_working(why: impl ToString) -> Self {
        Self::NotWorking {
            why: why.to_string(),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::damaged(e.to_string())
    }
}

/// So a driver can use `?` on a reader.
impl From<Error> for nbk_driver::Error {
    fn from(e: Error) -> Self {
        match e {
            Error::Unsupported { what } => Self::unsupported(what),
            Error::Missing { what } => Self::not_found(what),
            Error::NotWorking { .. } => Self::Unavailable {
                what: "the file reader".into(),
            },
            other => Self::bad_input("file", other.to_string()),
        }
    }
}
