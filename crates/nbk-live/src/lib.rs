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
//! # For the server
//!
//! [`Live`] is what a server uses. It needs [`Files`], which reads and saves, a
//! folder of its own on the disk, and any connection that passes on text in
//! order, such as a WebSocket.
//!
//! 1. The first message of a connection is a [`Join`]. Check that this person may
//!    read the file, and pass it to [`Live::join`] with whether they may write.
//!    [`Who`] has to come from their session and never from the message. An editor
//!    is the account and the name it gives itself together, because everybody in
//!    a text hears those names.
//! 2. Every message after that goes to [`Seat::ask`]. It checks nothing but the
//!    form, so tell [`Seat::allow`] when their access changes, and drop the seat
//!    when they may not read any more or the connection ends.
//! 3. Call [`Live::changed`] when anybody saves the file in another way, and
//!    [`Live::settle`] before anybody reads or writes it in another way. Then an
//!    AI sees what was typed a moment ago, and people see what it wrote.
//! 4. Call [`Live::stop`] before the program ends. If it is killed instead,
//!    [`Live::open`] saves what was left.
//!
//! [`Files::write`] saves in the name of everybody in [`Save::by`]. The same
//! `request` twice must save once, because after a crash the same save is sent
//! again to find out whether it had worked.

pub mod bytes;
mod change;
mod journal;
mod live;
mod room;
mod say;

pub use change::{Change, Wrong, length};
pub use live::{File, Files, Live, Nonsense, Pace, Reply, Save, Seat, Trouble};
pub use say::{Ask, Guest, Join, Tell, Update, Who, Why};

#[cfg(test)]
extern crate self as nbk_live;
#[cfg(test)]
#[path = "../tests/editor/mod.rs"]
mod editor;
#[cfg(test)]
mod stops;
