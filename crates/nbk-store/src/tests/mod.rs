//! Tests that need to see inside: killing the program at every step, stores
//! that are broken on purpose, and settings read back.

mod attack;
mod away;
mod backups;
mod blobs;
mod crowd;
mod db;
mod disk;
mod dump;
pub(crate) mod faults;
mod fill;
#[cfg(target_os = "macos")]
mod gone;
mod holes;
mod kill;
mod kinds;
mod logs;
mod many;
mod moment;
mod more;
mod older;
#[cfg(target_os = "macos")]
mod power;
mod random;
mod saving;
mod sealed;
mod sealing;
pub(crate) mod settings;
mod shapes;
mod steps;
mod totals;
mod tree;
