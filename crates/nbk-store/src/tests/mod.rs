//! Tests that need to see inside: killing the program at every step, stores
//! that are broken on purpose, and settings read back.

#[cfg(unix)]
mod blobs;
#[cfg(unix)]
mod db;
mod disk;
pub(crate) mod faults;
#[cfg(unix)]
mod kill;
pub(crate) mod settings;
