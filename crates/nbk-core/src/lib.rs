//! What can be done in node.black, by whom, and what comes back. No I/O: this
//! says what there is, and `nbk-tree` does it.
//!
//! - [`op`] is the one list of operations. HTTP, MCP, the command line and the
//!   TypeScript client are made from [`OPERATIONS`] and [`catalog`].
//! - [`Core`] and [`Accounts`] are what those doors talk to.
//! - [`Ref`] and [`Target`] say what something is about.
//! - [`Reach`] works out who may do what.
//! - [`Error`] is the one error list.
//!
//! Nothing in here knows a kind of node by name. A test looks for them.

mod access;
mod answers;
mod door;
mod error;
mod hidden;
mod list;
mod names;
pub mod op;
mod refs;

pub use access::{Gate, Grant, Lasts, Limits, Reach, Share, Spot};
pub use answers::*;
pub use door::*;
pub use error::*;
pub use hidden::Hidden;
pub use list::{Body, Does, Needs, Operation, Request, catalog};
pub use names::{LONGEST_NAME, check_name, free_name, has_invisible, name_key};
pub use nbk_driver::{Level, Time};
pub use op::{Answer, Ask, OPERATIONS, Op};
pub use refs::{NodeId, Part, Ref, Target, TreePath, UserId};

/// A revision. The first change to something makes it 1, and every change after
/// that adds 1.
pub type Rev = i64;
