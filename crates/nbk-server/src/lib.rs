//! The doors of node.black: how browsers, apps and scripts reach the core.
//!
//! A door translates and decides nothing. Who may do what is the core's
//! business, behind [`Core`](nbk_core::Core) and
//! [`Accounts`](nbk_core::Accounts). What a door does decide is who is calling,
//! and it finds that out in one place, `door`.
//!
//! - `operations` is every operation over HTTP, made from the one list.
//! - `contents` sends files, in a way that they cannot act as the app.
//! - `uploads` lets a large one go on after a break.
//! - `sign_in` has passkeys, codes, invitations and cookies. There are no
//!   passwords.
//! - `beside` lets a phone sign in the device next to it.
//! - `protocols` lets in Git and calendar apps, with a key for each.
//! - `ssh` passes on what nodes answer over SSH, such as Git.
//! - `live` is a connection that stays open, and `texts` one for each text that
//!   several people write in.
//! - `programs` lets in the ones that dial in and stand for a node, such as a
//!   computer, and passes streams between them and people.
//! - `connect` lets a program in through the browser, once a person said yes.
//! - `mcp` is the way in for an AI, with a few tools made from the same list.
//! - `open` shows one thing to anybody who has the link, and `strangers` limits
//!   how much they can send with one.
//! - `guard` slows down guessing.
//! - `relay` passes calls on between people in different networks.
//! - `crowd` decides who leaves when too many are connected.
//! - `left` takes the rest of a request that was answered early.

mod arriving;
mod authenticator;
mod beside;
mod codes;
mod connect;
mod contents;
mod cookies;
mod crowd;
mod door;
mod guard;
mod input;
mod kinds;
mod left;
mod live;
mod mcp;
mod open;
mod operations;
mod origin;
mod passing;
mod passkeys;
mod picture;
mod programs;
mod protocols;
mod relay;
mod reply;
mod serve;
mod sign_in;
mod ssh;
mod strangers;
mod texts;
mod uploads;
mod web;

pub use authenticator::code_at;
pub use codes::hash as code_hash;
pub use door::{Door, Settings};
pub use input::{needs_some as needs_input, read_input};
pub use picture::for_a_terminal as picture_for_a_terminal;
pub use programs::{Opened, Programs};
pub use relay::Relay;
pub use serve::{serve, serve_and_tell};
pub use ssh::{HostKey, ssh};
pub use web::Web;

/// Does something that waits for the disk or the processor, on a thread that
/// may.
pub(crate) async fn wait<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> nbk_core::Result<T> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|e| nbk_core::Error::broken(format!("work in the background: {e}")))
}

/// Finishes something even if whoever asked for it hangs up halfway.
pub(crate) async fn see_through<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
) -> nbk_core::Result<T> {
    let done = tokio::spawn(work).await;
    done.map_err(|e| nbk_core::Error::broken(format!("work in the background: {e}")))
}
