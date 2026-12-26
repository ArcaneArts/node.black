//! Workflows, written the way GitHub Actions wants them.
//!
//! This reads them and works out what they say. It does nothing outside: the server
//! asks it what to run, and a computer asks it what the texts of a step come to. All it
//! reads was written by whoever can push, so nothing in here trusts a file.
//! `docs/COMPUTERS.md` says how the rest works.

pub mod contained;
pub mod cron;
pub mod expr;
pub mod fill;
pub mod matrix;
pub mod place;
pub mod read;
pub mod said;
pub mod script;
pub mod when;
pub mod yaml;

pub use read::{Note, Workflow, action, workflow};
