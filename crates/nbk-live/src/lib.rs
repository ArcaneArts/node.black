//! Several people in one text at the same time.
//!
//! The server holds the text while somebody has the file open. It puts everyone's
//! changes in one order, and each editor moves its own over those that came
//! first. The file itself stays an ordinary file: nothing has to be kept beside
//! it, and an AI or another program can write it at any moment.
//!
//! - **Nothing typed is lost.** A change is confirmed once it is on the server's
//!   disk. Until then the editor keeps it and sends it again.
//! - **The file is always one that people wrote.** It is saved as a whole, a
//!   moment after somebody stops typing.
//!
//! [`Live`] is what a server uses. It needs [`Files`], which reads and saves, and
//! any connection that passes on text in order.

mod bytes;
mod change;
mod journal;
mod live;
mod room;
mod say;

pub use change::{Change, Wrong, length};
pub use live::{File, Files, Live, Pace, Reply, Save, Seat, Trouble};
pub use say::{Ask, Guest, Join, Tell, Update, Who, Why};

#[cfg(test)]
extern crate self as nbk_live;
#[cfg(test)]
#[path = "../tests/editor/mod.rs"]
mod editor;
#[cfg(test)]
mod stops;
