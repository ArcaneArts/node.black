//! Does what `nbk-core` describes: finds nodes, checks access, runs drivers,
//! checks what they return, saves it, and tells whoever watches.
//!
//! [`Tree`] is the one thing in here. Doors use it as a
//! [`Core`](nbk_core::Core) and as [`Accounts`](nbk_core::Accounts).
//!
//! Every operation runs on a thread that may wait, from start to end. So nothing
//! in here is async, apart from asking drivers.
//!
//! Nothing in here knows a kind of node by name. A test looks for them.

mod access;
mod acting;
mod ahead;
mod away;
mod bag;
mod calls;
mod choices;
mod contents;
mod dials;
mod disk;
mod drivers;
mod errands;
mod faces;
mod find;
mod formats;
mod host;
mod ids;
mod jobs;
mod keys;
mod later;
mod links;
mod live;
mod look;
mod near;
mod nodes;
mod notices;
mod older;
mod outside;
mod own;
mod passage;
mod past;
mod people;
mod place;
mod post;
mod records;
mod removal;
mod repeated;
mod runs;
mod safe;
mod search;
mod several;
mod ssh_key;
mod stored;
mod strangers;
mod talks;
mod trash;
mod tree;
mod undo;
mod zones;

pub use dials::{Asker, Dialer, Inside, Passed};
pub use jobs::Asked;
pub use post::Whose;
pub use safe::Safekeeping;
pub use strangers::{News, Served};
pub use tree::Tree;

use drivers::Drivers;
use nbk_core::{Error, Page, Result, Time};
use nbk_driver::Driver;
use nbk_store::Storage;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock, Weak};
use std::time::Duration;

/// The IDs of the two nodes that are always there.
const TOP: &str = "top";
const USERS: &str = "users";

/// Everything a [`Tree`] is made of.
pub struct Setup {
    /// Where everything is kept.
    pub storage: Arc<dyn Storage>,
    /// Everybody who brings kinds of node.
    pub drivers: Vec<Arc<dyn Driver>>,
    /// Which of those kinds the core makes by itself.
    pub kinds: Kinds,
    /// The time.
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
    /// How long a driver may take to answer.
    pub patience: Duration,
    /// Hears about problems that whoever runs the server should know, in words.
    /// Callers are only told that something is wrong.
    pub trouble: Arc<dyn Fn(&str) + Send + Sync>,
}

/// The kinds that the core makes by itself, because it cannot ask anybody which
/// they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kinds {
    /// The top of the tree, and every plain folder.
    pub top: String,
    /// The folder that every avatar is in.
    pub users: String,
    /// An avatar.
    pub user: String,
    /// A file whose ending no driver knows.
    pub file: String,
}

/// What is behind a [`Tree`].
pub(crate) struct Inner {
    storage: Arc<dyn Storage>,
    drivers: Drivers,
    kinds: Kinds,
    clock: Arc<dyn Fn() -> Time + Send + Sync>,
    patience: Duration,
    trouble: Arc<dyn Fn(&str) + Send + Sync>,
    places: place::Places,
    people: people::People,
    uploads: contents::Uploads,
    live: live::Live,
    calls: calls::Calls,
    /// When this was opened.
    started: Time,
    defined: acting::Defined,
    runs: runs::Runs,
    /// Which nodes wait for something to happen somewhere else.
    listening: Mutex<errands::Listening>,
    /// The way to other servers, once somebody needs it.
    reach: OnceLock<nbk_reach::Reach>,
    /// What makes stand-ins for secrets impossible to guess, once it is needed.
    salt: Mutex<Option<String>>,
    turns: acting::Turns,
    passages: talks::Passages,
    statuses: faces::Statuses,
    /// One at a time looks which of two choices is the later one.
    choosing: Mutex<()>,
    /// What searching uses, once somebody turned that on.
    index: OnceLock<Arc<nbk_search::Index>>,
    /// Folders that are on another server.
    away: away::Aways,
    /// Who makes backups, if somebody does.
    safe: OnceLock<Arc<dyn Safekeeping>>,
    /// Whether the disk with all of it is still there.
    disk: disk::Watched,
    /// Another one each time a tree is opened.
    this_start: String,
    /// See `mark_key`.
    mark_key: Mutex<Option<String>>,
    /// This very tree, for calls to drivers, which outlive a borrow.
    this: OnceLock<Weak<Inner>>,
    /// Who has access. Whoever saves something shares this while they look whether
    /// they may, and save. Whoever changes who has access holds it alone. So when
    /// somebody is told that access was taken away, nothing comes after that.
    sharing: RwLock<()>,
}

/// Takes a lock, even if a thread panicked while it had it. Nothing behind these
/// locks is ever left half changed.
fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// How many things are on a page when nobody says, and at most.
const PAGE: usize = 100;
const LONGEST_PAGE: usize = 1000;

fn limit(asked: Option<usize>) -> usize {
    asked.unwrap_or(PAGE).clamp(1, LONGEST_PAGE)
}

/// One page of things that are in memory already, sorted by a key.
fn page<T>(all: Vec<(String, T)>, after: Option<&str>, asked: Option<usize>) -> Page<T> {
    let limit = limit(asked);
    let rest = all.into_iter();
    let mut rest = rest.skip_while(|(key, _)| after.is_some_and(|after| key.as_str() <= after));
    let page: Vec<_> = rest.by_ref().take(limit).collect();
    let next = match (page.last(), rest.next()) {
        (Some((key, _)), Some(_)) => Some(key.clone()),
        _ => None,
    };
    let items = page.into_iter().map(|(_, it)| it).collect();
    Page { items, next }
}

/// For what `nbk-core` describes and this does not do yet.
fn not_yet<T>(what: &str) -> Result<T> {
    Err(Error::unsupported(format!("{what} is not built yet")))
}
