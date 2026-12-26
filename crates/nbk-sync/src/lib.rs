//! What a device holds, and how it stays in step with the server.
//!
//! A [`Device`] is the copy that an app reads from and writes to. It answers at
//! once, with or without a connection, in the same language as the server: the
//! operations of `nbk-core`. What is changed waits in a queue on disk until the
//! server has confirmed it.
//!
//! The one rule is that nothing anybody saved gets lost. `clash` has what
//! happens when two sides did something different, and `docs/DESIGN.md` explains
//! it.
//!
//! A real folder on this computer can be [connected](Device::connect) to a node,
//! and is kept in step both ways.
//!
//! This runs inside the desktop app and inside every phone app. So it has no
//! window and no server, and reaches the server through one trait, [`Server`],
//! and folders through another, [`Disk`]. It waits for both, and brings its own
//! threads.

#[macro_use]
mod faults;

mod about;
mod cache;
mod clash;
mod command;
mod db;
mod device;
mod door;
mod error;
mod folder;
mod hear;
mod near;
mod nodes;
mod notes;
mod older;
mod query;
mod records;
mod send;
mod server;
mod status;
#[cfg(test)]
mod tests;
mod waiting;
mod work;

pub use command::{Line, Sync, sync};
pub use device::{Clock, Device, Settings, Step};
pub use door::Ran;
pub use error::{Error, Result};
pub use folder::disk::{Disk, NewFile, Seen, Shape, Source, ThisDisk};
pub use folder::names::name_anywhere;
pub use folder::own::{OwnState, OwnWay};
pub use folder::{Away, Connect, Decision, Folder, FolderState, Problem, Why};
pub use near::{Held, Near, Shelf};
pub use nodes::Keep;
pub use notes::{NoPlace, Note};
pub use server::Server;
pub use status::{Heard, Moving, Status, Stuck, Way};

use std::sync::{Mutex, MutexGuard};

/// Takes a lock, even if a thread panicked while it had it. What is behind these
/// is only about the running program, and is never the only copy of anything.
fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}
