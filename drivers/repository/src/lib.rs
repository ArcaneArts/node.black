//! Repositories: node.black is the Git host.
//!
//! Built so far: [`git`], everything we do with a bare repository in a folder.
//! It knows nothing about nodes, users or access. The driver that connects it
//! to the tree comes next.

pub mod git;
