//! What two computers say to each other, as notes on a line of `nbk-link`.
//!
//! One opens a stream with [`Take`] and then says nothing more. The other answers with
//! [`Tells`], and after that come the bytes, from where the first one wanted them to
//! the end. If it is waiting for more itself, it says [`Tells`] again now and then. If
//! there is nothing, or no more, it stops the stream and does not say why.

use serde::{Deserialize, Serialize};

/// What a stream is for.
pub(crate) const WHAT: &str = "take";

/// Asks for something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Take {
    /// What the server gave for this. It also stands for what is wanted, so nobody has
    /// to say a name or a hash.
    pub permit: String,
    /// From this byte on.
    pub from: u64,
}

/// Says that it is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Tells {
    /// Whether all of it is.
    pub whole: bool,
    /// How much of it is.
    pub have: u64,
}
