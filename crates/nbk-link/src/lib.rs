//! The connection between a computer and its server.
//!
//! The computer dials out, so nobody has to open a port. Everything here works
//! over anything that carries whole messages in both directions, which in real
//! life is a WebSocket. `docs/COMPUTERS.md` has the protocol in words.
//!
//! - [`keys`] is who somebody is: a pair of keys, and never a name.
//! - [`code`] is what lets a computer in once.
//! - [`shake`] is how both ends find out who the other one is, and agree on keys
//!   for this one connection.
//! - [`link`] is what comes after that: many streams over one line, each with an
//!   end, a way to stop it, and a limit to how much may be on its way.
//! - [`words`] is what the two say to each other, and [`terminal`], [`files`] and
//!   [`screen`] what is said in the streams of those.
//!
//! Neither end believes the other. Whatever does not fit ends the connection.

pub mod code;
pub mod files;
pub mod keys;
pub mod link;
pub mod screen;
pub mod shake;
pub mod terminal;
pub mod words;

pub use code::Code;
pub use keys::{Pair, Public};
pub use link::{Heard, In, Link, Out, Piece, Side, Stream};
pub use shake::{Coming, Shaken};

use tokio::sync::mpsc;

/// The version of what the two ends say to each other.
pub const SPEAKS: u8 = 1;

/// The largest message on the line. Noise allows no more.
pub const LARGEST: usize = 65535;

/// What carries messages: one way out and one way in. Dropping it hangs up.
#[derive(Debug)]
pub struct Pipe {
    /// What goes out.
    pub to: mpsc::Sender<Vec<u8>>,
    /// What comes in. The end means that the other side is gone.
    pub from: mpsc::Receiver<Vec<u8>>,
}

impl Pipe {
    /// Two ends that lead to each other, for tests and for whoever stands between
    /// this and a socket.
    pub fn pair() -> (Self, Self) {
        // Little waits here, so that what is urgent does not wait behind it.
        let (a, b) = (mpsc::channel(4), mpsc::channel(4));
        let one = Self { to: a.0, from: b.1 };
        let other = Self { to: b.0, from: a.1 };
        (one, other)
    }
}

/// What can go wrong on the line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The other side hung up, or cannot be reached any more.
    #[error("the connection ended")]
    Gone,
    /// The other side ended it, and said why.
    #[error("{0}")]
    Bye(String),
    /// The other side is not who it says, or somebody changed what it said.
    #[error("the other side could not show who it is")]
    Stranger,
    /// The other side does something that this protocol does not have.
    #[error("the other side does not follow the protocol: {0}")]
    Nonsense(&'static str),
    /// The two are too far apart in their versions.
    #[error("the other side speaks version {0} of the protocol, and this one {SPEAKS}")]
    Version(u8),
    /// The other side let go of one stream without a word, such as because it is
    /// ending. Whether what it was for should end as well, nobody said.
    #[error("nobody is there any more")]
    Left,
    /// The other side ended one stream, and said why.
    #[error("{0}")]
    Stopped(String),
}

/// The short form.
pub type Result<T, E = Error> = std::result::Result<T, E>;
