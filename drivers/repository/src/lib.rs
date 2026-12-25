//! Repositories: node.black is the Git host.
//!
//! [`git`] is everything we do with a bare repository in a folder. It knows
//! nothing about nodes, users or access. [`Repositories`] is the driver that
//! puts it in the tree.

mod driver;
pub mod git;

pub use driver::Repositories;
