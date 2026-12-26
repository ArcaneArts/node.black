//! The program on a computer that belongs to an organization in node.black.
//! `docs/COMPUTERS.md` says how all of it works.
//!
//! It dials out to its server and stays connected, so nobody opens a port. What it
//! gives, and to whom, is in a file on this computer, and [`Rules`] is the one
//! place that decides by it. The server has looked already whether somebody may.
//! That is not believed here: a server that somebody took over can ask for
//! anything, and gets what the file says and nothing more.
//!
//! What a stream does once it is allowed is a [`Gives`]. Each is a module of its
//! own, and none of them asks again who somebody is.

pub mod desktop;
mod dial;
mod facts;
pub mod files;
pub mod github;
mod home;
pub mod jobs;
mod log;
mod rules;
mod run;
mod settings;
mod steps;
pub mod terminal;

pub use dial::address;
pub use facts::facts;
pub use home::{Home, Joined};
pub use log::Log;
pub use rules::{Allowed, Rules};
pub use run::{Asked, Gives, Say, Worker, join};
pub use settings::{Desktop, Files, Folder, Jobs, Settings, Terminal};

/// What goes wrong, in words for whoever sits at this computer.
pub type Result<T, E = String> = std::result::Result<T, E>;
