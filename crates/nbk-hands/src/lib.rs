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
//! - A file on a computer has a path in the tree, such as `/workshop/sam/plan.md`, and
//!   the operations that everything else has: `list`, `read`, `write`, `move`. The
//!   tree knows nothing about it. It is asked for on the computer each time.
//! - A picture of a screen is taken, after clicking and typing if somebody wants that.
//! - Copying is made of those, and goes on by itself.

mod copy;
mod core;
mod files;
mod lines;
mod run;
mod screen;
mod terminals;

use nbk_core::{Caller, Core, NodeId, Result, Target, Time};
use nbk_dial::{Dials, Session};
use nbk_driver::Value;
use nbk_link::words::what;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, timeout_at};

/// What this is made of.
pub struct Setup {
    /// What does everything else.
    pub core: Arc<dyn Core>,
    /// Holds the connections to computers.
    pub dials: Dials,
    /// The time.
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
    /// A folder for what is on its way to a computer. Whatever is in it at the start
    /// is removed.
    pub folder: PathBuf,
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
    lines: lines::Lines,
    copies: copy::Copies,
    folder: PathBuf,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hands {
    /// Stands around `setup.core`.
    pub fn new(setup: Setup) -> std::io::Result<Self> {
        let Setup {
            core,
            dials,
            clock,
            folder,
        } = setup;
        match std::fs::remove_dir_all(&folder) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => std::fs::create_dir_all(&folder)?,
        }
        Ok(Self(Arc::new(Inner {
            core,
            dials,
            clock,
            terminals: terminals::Open::default(),
            runs: run::Runs::default(),
            lines: lines::Lines::default(),
            copies: copy::Copies::default(),
            folder,
        })))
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

    /// Waits until the program of a node is there. Says whether it came in time.
    async fn wait_for(&self, node: &NodeId, until: Instant) -> bool {
        let mut news = self.dials.listen();
        loop {
            let here = self.dials.here(node);
            if here.is_some_and(|here| here.link.is_over().is_none()) {
                return true;
            }
            match timeout_at(until, news.recv()).await {
                Ok(Ok(_) | Err(RecvError::Lagged(_))) => {}
                Ok(Err(RecvError::Closed)) | Err(_) => return false,
            }
        }
    }

    /// The connection that the program of a node has right now, if it is there.
    fn link_of(&self, node: &NodeId) -> Option<String> {
        let here = self.dials.here(node)?;
        let is_there = here.link.is_over().is_none();
        is_there.then(|| here.link.id().to_owned())
    }

    /// The same, for somebody whose stream just ended. A stream can hear of it a moment
    /// before the connection as a whole counts as over.
    async fn lost_it(&self, node: &NodeId, link: Option<&str>, why: &str) -> bool {
        let until = Instant::now() + Duration::from_secs(2);
        while !self.has_lost(node, link) {
            if !is_of_the_line(why) || Instant::now() >= until {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        true
    }

    /// Whether something ended only because the line did, and the computer is back in
    /// time to go on with it. `why` is what was said at the end.
    async fn is_back(&self, node: &NodeId, link: Option<&str>, why: &str, until: Instant) -> bool {
        // Something can still have been about the line before this one. Then trying
        // again on this one is right as well.
        (self.lost_it(node, link, why).await || is_of_the_line(why))
            && Instant::now() < until
            && self.wait_for(node, until).await
    }

    /// Whether the program of a node lost its connection since it had this one. It may
    /// be back already, and what went on over the old one is over all the same.
    fn has_lost(&self, node: &NodeId, link: Option<&str>) -> bool {
        link.is_none() || self.link_of(node).as_deref() != link
    }
}

/// Whether this was said because a line ended, and not by somebody who decided it.
fn is_of_the_line(why: &str) -> bool {
    let words = [nbk_link::Error::Gone, nbk_link::Error::Left];
    why.is_empty() || words.iter().any(|one| one.to_string() == why)
}
