//! The server, as a device sees it.

use crate::{Near, Result, Shelf};
use nbk_core::op::{Answer, Ask, Read, Watch};
use nbk_core::{Bytes, Contents, Event, NodeId, Request};
use nbk_driver::Blob;
use std::io::Cursor;

/// The way to the server. An app brings one that talks HTTP, and a test one that
/// is the server.
///
/// It is the list of operations and nothing more. Everything here may wait, so
/// it is never called while something else on the device has to wait for it.
///
/// If there is no connection, or it ended before the answer was there, the error
/// is [`Unavailable`](nbk_core::Error::Unavailable). The request may have been
/// done all the same. It is sent again with the same ID, so that is fine.
pub trait Server: Send + Sync {
    /// Does one operation.
    fn run(&self, request: Request) -> nbk_core::Result<Answer>;

    /// Does an operation that takes bytes.
    fn send(&self, request: Request, bytes: Bytes) -> nbk_core::Result<Answer>;

    /// Opens contents to read them bit by bit.
    fn open(&self, read: Read) -> nbk_core::Result<(Contents, Bytes)>;

    /// Starts to listen. Each event is handed out as it comes, until there are no
    /// more because the connection ended. While nothing happens there is a `None`
    /// every second or so, because whoever listens has to be able to stop.
    fn watch(
        &self,
        watch: Watch,
    ) -> nbk_core::Result<Box<dyn Iterator<Item = Option<Event>> + Send>>;

    /// Other computers in the same network that may have the contents of a file, if
    /// there is a way to them. This is asked before a file is read from the server, and
    /// the answer is kept until all of it is here.
    fn near(&self, _node: &NodeId, _blob: &Blob) -> Option<Box<dyn Near>> {
        None
    }

    /// The device began to work, and can give this to other computers from now on. Or
    /// it ends, and gives nothing any more.
    fn shelf(&self, _shelf: Option<Shelf>) {}
}

/// Asks something and gives its own type of answer.
pub(crate) fn ask<A: Ask>(server: &dyn Server, ask: A, id: Option<String>) -> Result<A::Answer> {
    let answer = server.run(Request { op: ask.into(), id })?;
    typed::<A>(answer)
}

/// The same with bytes.
pub(crate) fn send<A: Ask>(server: &dyn Server, ask: A, bytes: Vec<u8>) -> Result<A::Answer> {
    send_from(server, ask, Box::new(Cursor::new(bytes)))
}

/// The same with bytes that are not all in memory.
pub(crate) fn send_from<A: Ask>(server: &dyn Server, ask: A, bytes: Bytes) -> Result<A::Answer> {
    typed::<A>(server.send(Request::from(ask.into()), bytes)?)
}

fn typed<A: Ask>(answer: Answer) -> Result<A::Answer> {
    A::answer(answer).ok_or_else(|| {
        let id = A::OPERATION.id;
        nbk_core::Error::broken(format!("{id} got the answer of another operation")).into()
    })
}
