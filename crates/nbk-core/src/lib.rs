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
mod way_in;

pub use access::{Gate, Grant, Lasts, Limits, Reach, Share, Spot};
pub use answers::*;
pub use door::*;
pub use error::*;
pub use hidden::Hidden;
pub use list::{Body, Does, Needs, Operation, Request, catalog};
pub use names::{LONGEST_NAME, check_name, free_name, has_invisible, name_key};
pub use nbk_driver::{JobState, Level, Time};
pub use op::{Answer, Ask, OPERATIONS, Op};
pub use refs::{NodeId, Part, Ref, Target, TreePath, UserId};
pub use way_in::{Authenticator, Passkey, WayIn, plain_code};

/// The version of what a server and an app say to each other: the operations,
/// signing in, uploads and live changes. A server tells it to anybody who asks,
/// at `GET /auth/about`, so an app knows before anybody signs in whether the two
/// understand each other. If they do not, the one with the smaller number is the
/// old one. See [`fits`].
///
/// It goes up only when something breaks for the other side, and not with every
/// release. A new operation or a new field in an answer breaks nobody. Taking one
/// away does, and so does asking for a new field in an input. An app that asks for
/// an operation its server does not have yet gets `not_found` and can cope.
pub const SPEAKS: u32 = 2;

/// The oldest [version](SPEAKS) this still understands. It goes up when the code
/// for an old one is removed. 2 is when passwords went away.
pub const SINCE: u32 = 2;

/// Whether this side and another one understand each other. The other one says
/// what it [`SPEAKS`] and [since](SINCE) when.
///
/// [`Less`](std::cmp::Ordering::Less) means that the other one is too old for us,
/// and [`Greater`](std::cmp::Ordering::Greater) that we are too old for it.
pub const fn fits(speaks: u32, since: u32) -> std::cmp::Ordering {
    if speaks < SINCE {
        std::cmp::Ordering::Less
    } else if since > SPEAKS {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

/// A revision. The first change to something makes it 1, and every change after
/// that adds 1.
pub type Rev = i64;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn two_sides_fit_as_long_as_their_versions_meet() {
        assert_eq!(fits(SPEAKS, SINCE), Ordering::Equal);
        // Newer than us, and it still understands us.
        assert_eq!(fits(SPEAKS + 5, SINCE), Ordering::Equal);
        // Newer than us, and it does not any more.
        assert_eq!(fits(SPEAKS + 5, SPEAKS + 1), Ordering::Greater);
        // From before we could tell.
        assert_eq!(fits(0, 0), Ordering::Less);
    }
}
