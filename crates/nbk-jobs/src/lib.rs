//! Jobs: something to run on whichever computer is free. `docs/COMPUTERS.md` says
//! how all of it works.
//!
//! [`Jobs`] stands around the tree and around `nbk-dial`, which holds the
//! connections. It is a [`Core`] like they are, does the operations about jobs, and
//! hands on everything else.
//!
//! - A job belongs to a node, such as a folder, a computer or a repository. Read
//!   there sees it, with all it printed. Write starts and stops it.
//! - It goes to a computer that has its tags and room for it, where whoever started
//!   it has Write. The computer looks again itself, and can say no.
//! - It is written down that a computer has a job before that computer hears of
//!   it. If the computer vanishes, nobody else gets the job until it is certain
//!   that it does not run there any more. See `attend.rs`.
//! - A job can have a way back to its node, see `door.rs`. It leads through the line of
//!   its computer, so nobody else can take it.
//! - Secrets are encrypted here, go to the computer that runs the job, and are gone
//!   once it is over.

mod attend;
mod clean;
mod core;
mod door;
mod engine;
mod kept;
mod seal;
mod store;

use nbk_core::{Core, Error, Time};
use nbk_dial::Dials;
use nbk_tree::Tree;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use store::Store;
use tokio::sync::{Notify, OnceCell, Semaphore, watch};

/// What this is made of.
pub struct Setup {
    /// What does everything else.
    pub core: Arc<dyn Core>,
    /// Holds the connections to computers.
    pub dials: Dials,
    /// The time.
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
    /// Hears about problems that whoever runs the server should know.
    pub trouble: Arc<dyn Fn(&str) + Send + Sync>,
    /// How long to wait for a computer that vanished, in milliseconds. Left out,
    /// [`GRACE`]. Only a test may want less.
    pub grace: Option<Time>,
}

/// How long to wait for a computer that vanished before another one may try. It has
/// ended the job itself by then: it does that when it has not heard of us for a
/// minute.
pub const GRACE: Time = 90 * 1000;

/// The tree, with jobs. Cheap to clone.
#[derive(Clone)]
pub struct Jobs(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    /// The same again, for what outlives a borrow.
    this: std::sync::Weak<Inner>,
    core: Arc<dyn Core>,
    dials: Dials,
    clock: Arc<dyn Fn() -> Time + Send + Sync>,
    trouble: Arc<dyn Fn(&str) + Send + Sync>,
    grace: Time,
    store: Store,
    /// Jobs that a computer has right now.
    live: Mutex<HashMap<String, Arc<engine::Live>>>,
    /// Computers that did not want a job, and until when not to ask them again.
    refused: Mutex<HashMap<(String, String), Time>>,
    /// Something is different, and it is worth looking.
    bell: Notify,
    key: OnceCell<seal::Key>,
    /// What the keys of doors are made with.
    doors: OnceCell<nbk_core::Hidden>,
    /// How many files are taken in at once.
    taking: Semaphore,
    /// Set once nobody looks after jobs any more, because the program is ending.
    ending: watch::Sender<bool>,
}

type Result<T, E = Error> = std::result::Result<T, E>;

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wrong(e: impl std::fmt::Display) -> Error {
    Error::broken(format!("jobs: {e}"))
}

impl Jobs {
    /// Stands around `setup.core`. `folder` belongs to jobs alone.
    pub fn open(setup: Setup, folder: &Path) -> nbk_core::Result<Self> {
        let store = Store::open(folder)?;
        Ok(Self(Arc::new_cyclic(|this| Inner {
            this: this.clone(),
            core: setup.core,
            dials: setup.dials,
            clock: setup.clock,
            trouble: setup.trouble,
            grace: setup.grace.unwrap_or(GRACE),
            store,
            live: Mutex::default(),
            refused: Mutex::default(),
            bell: Notify::new(),
            key: OnceCell::new(),
            doors: OnceCell::new(),
            taking: Semaphore::new(4),
            ending: watch::Sender::new(false),
        })))
    }
}

impl Inner {
    fn me(&self) -> Option<Arc<Self>> {
        self.this.upgrade()
    }

    /// Goes on with something until the program ends. The computers that have a job
    /// then go on with it, and are asked for the rest after the next start.
    fn until_the_end(&self, work: impl Future<Output = ()> + Send + 'static) {
        let mut ending = self.ending.subscribe();
        tokio::spawn(async move {
            tokio::select! {
                () = work => {}
                _ = ending.wait_for(|ending| *ending) => {}
            }
        });
    }

    fn now(&self) -> Time {
        (self.clock)()
    }

    fn tree(&self) -> &Tree {
        self.dials.tree()
    }
}
