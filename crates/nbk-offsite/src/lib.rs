//! Backups in a bucket, or on another server over SFTP.
//!
//! [`nbk_safe`] says what a backup is and asks little of the place it is in.
//! `nbk-mount` has the clients, which connected folders use as well. This crate puts
//! the two together: it signs in without a node or a tree, because a backup has to be
//! opened when there is neither, and it tries again when a server is busy.

mod address;
mod host;
mod place;

pub use address::{Address, SECRETS};
pub use place::Offsite;
