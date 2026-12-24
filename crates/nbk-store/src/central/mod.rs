//! The central database: users, every node in the tree, access, the list of
//! changes, and totals.
//!
//! Every function here works inside a read or a write that its caller started,
//! so what one of them finds is still true when the next one acts on it.

mod common;
mod edit;
mod keep;
mod layout;
mod node;
mod read;
mod save;
mod take;
mod tell;

pub(crate) use common::{changed_by_request, first_answer, read_json, usage_of, write_json};
pub(crate) use edit::{edit, edit_all};
pub(crate) use keep::{keep, kept, kept_by};
pub(crate) use node::{Begun, begin, create, delete};
pub(crate) use read::*;
pub(crate) use save::{held, named, ran, save};
pub(crate) use take::{
    Floor, change_of, clear_marks, logged, mark, marks, mentions, take, waiting, with_file,
};
pub(crate) use tell::{count_unseen, due, next_wake, nobody_is_forgotten, notices, see, tell};

use crate::Result;
use crate::db::{Db, IfMissing};
use std::path::Path;

/// Everybody lists folders at the same time, so this file gets a few readers.
const READERS: usize = 4;

pub(crate) fn open(path: &Path) -> Result<Db> {
    Db::open(path, layout::LAYOUT, IfMissing::Make, READERS)
}
