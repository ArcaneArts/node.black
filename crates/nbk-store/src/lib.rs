//! Where node.black keeps everything: the central database, a small file for
//! the inside of each node that has one, blobs, and logs.
//!
//! One rule comes before all others: **a change is confirmed only when it is
//! safely on disk.** `docs/DESIGN.md` explains the layout, and lists what is
//! proven here and what is trusted.
//!
//! [`Storage`] is everything the core may ask for, and [`Store`] is the one
//! implementation of it.
//!
//! Nothing here has a thread of its own. The core calls [`Storage::tidy`] every
//! minute or so, and [`Storage::clean_up`] once a day.

#[macro_use]
mod faults;

mod blobs;
mod central;
mod db;
mod disk;
mod error;
mod inside;
mod key;
mod logs;
mod note;
mod seal;
mod storage;
mod store;
#[cfg(test)]
mod tests;
mod types;

pub use blobs::{Held, NewBlob, NewBlobs};
pub use error::{Error, Result};
pub use key::{Key, NotAKey, key_file, move_key, put_key_back};
pub use seal::Secret;
pub use storage::Storage;
pub use store::{Database, Filling, Limits, Moment, Store, Unfinished, not_sealed, say_restored};
pub use types::*;

/// What the jobs that drivers ask for are [kept](Storage::kept_by) under, with no
/// owner, until somebody takes them: `{"node": …, "by": …, "job": …}`. The
/// key is the ID of the job.
pub const JOBS: &str = "job";

pub(crate) use blobs::Hash;

use std::sync::{Mutex, MutexGuard};

/// Takes a lock, even if a thread panicked while it had it. Everything kept
/// behind these locks is put right by the next one to use it.
fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}
