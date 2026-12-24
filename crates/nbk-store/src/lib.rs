//! Where node.black keeps everything: the central database, a small file for
//! the inside of each node that has one, blobs, and logs.
//!
//! One rule comes before all others: **a change is confirmed only when it is
//! safely on disk.** `docs/DESIGN.md` explains the layout, and lists what is
//! proven here and what is trusted.
//!
//! Built so far: opening files, versions, grouped writes, and blobs.

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "the first user comes with the central database")
)]

#[macro_use]
mod faults;

mod blobs;
mod db;
mod disk;
mod error;
#[cfg(test)]
mod tests;

pub use blobs::Held;
pub use error::{Error, Result};

use std::sync::{Mutex, MutexGuard};

/// Takes a lock, even if a thread panicked while it had it. Everything kept
/// behind these locks is put right by the next one to use it.
fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}
