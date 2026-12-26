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
mod older;
mod point;
mod read;
mod save;
mod sealing;
mod take;
mod tell;
mod total;

pub(crate) use common::{above, changed_by_request, first_answer, read_json, usage_of, write_json};
pub(crate) use edit::{edit, edit_all};
pub(crate) use keep::{has_sealed, has_sealed_records, keep, kept, kept_by, note_sealed};
pub(crate) use node::{Begun, begin, create, create_all, delete};
pub(crate) use older::{accept_older, found_older, go_on, is_older, last_number};
pub(crate) use point::{Found, point, pointing_at, points_there};
pub(crate) use read::*;
pub(crate) use save::{held, named, ran, save, settle};
pub(crate) use sealing::{sealed_with, sealing};
pub(crate) use take::{
    Heard, Mark, attach, change_of, clear_marks, heard, logged, mark, mark_of, marks, mentions,
    not_attached, take, waiting, with_file,
};
pub(crate) use tell::{
    blobs_are_known, count_unseen, due, next_wake, nobody_is_forgotten, notices, see, tell,
};
pub(crate) use total::total;

use crate::Result;
use crate::db::{Db, IfMissing};
use crate::disk::Flush;
use std::path::Path;

/// Everybody lists folders at the same time, so this file gets a few readers.
const READERS: usize = 4;

pub(crate) fn open(path: &Path, missing: IfMissing, flush: Flush) -> Result<Db> {
    Db::open(path, layout::LAYOUT, missing, READERS, flush)
}
