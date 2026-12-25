//! Using a computer of the organization: its terminal, its files and its screen.
//! `docs/COMPUTERS.md` says how all of it works.
//!
//! [`Hands`] stands around the tree and around `nbk-dial`, which holds the
//! connections and looks who may use them. It is a [`Core`] like they are, does the
//! operations about using a computer, and hands on everything else. Nothing in here
//! decides about access. Whatever it does goes through [`Dials::open_to`], for
//! whoever asked, and is cut off there.
//!
//! - A terminal goes on while nobody looks at it. This holds its stream meanwhile,
//!   so that whoever has it is still cut off when they lose their access.
//! - A command gives back what it printed.

mod core;
mod run;
mod terminals;

use nbk_core::{Caller, Core, Result, Target, Time};
use nbk_dial::{Dials, Session};
use nbk_driver::Value;
use nbk_link::words::what;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What this is made of.
pub struct Setup {
    /// What does everything else.
    pub core: Arc<dyn Core>,
    /// Holds the connections to computers.
    pub dials: Dials,
    /// The time.
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
}

/// The tree, with computers that people use. Cheap to clone.
#[derive(Clone)]
pub struct Hands(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    core: Arc<dyn Core>,
    dials: Dials,
    clock: Arc<dyn Fn() -> Time + Send + Sync>,
    terminals: terminals::Open,
    runs: run::Runs,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hands {
    /// Stands around `setup.core`.
    pub fn new(setup: Setup) -> Self {
        let Setup { core, dials, clock } = setup;
        Self(Arc::new(Inner {
            core,
            dials,
            clock,
            terminals: terminals::Open::default(),
            runs: run::Runs::default(),
        }))
    }

    /// Opens a stream to the program of a node, for somebody who has Write there.
    pub async fn open(
        &self,
        caller: &Caller,
        node: &Target,
        what: &str,
        ask: Value,
    ) -> Result<Session> {
        match what {
            what::TERMINAL => self.terminal(caller, node, ask).await,
            _ => self.0.dials.open_to(caller, node, what, ask).await,
        }
    }
}

impl Inner {
    fn now(&self) -> Time {
        (self.clock)()
    }
}
