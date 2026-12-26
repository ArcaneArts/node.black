//! Holds the connections to programs that dial in and stand for a node, such as
//! the one on a computer. `docs/COMPUTERS.md` says how all of it works.
//!
//! [`Dials`] stands around the tree. It is a [`Core`] like the tree itself, does
//! the operations about programs, and hands on everything else.
//!
//! - A program gets in once with a code, and with its key after that. Whose key it
//!   is, the tree knows.
//! - Whoever wants something of a program needs Write on its node. That is asked
//!   when they begin, and again every second for as long as it goes on. So
//!   somebody who loses access, is signed out or removed is cut off in the middle.
//! - The program hears who asks and can say no. Nothing here tries to change that.
//! - Who used it for what is written down before it begins.

mod codes;
mod core;
mod here;
mod log;
mod using;

pub use here::{Here, News, who};
pub use log::Use;
pub use using::{Session, Using};

use codes::Codes;
use here::Everybody;
use log::Log;
use nbk_core::{Core, Error, NodeId, Result, Time};
use nbk_link::Pair;
use nbk_tree::Tree;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{OnceCell, broadcast};

/// How often whoever uses a program is looked at again.
const LOOK: Duration = Duration::from_secs(1);

/// How often to look for nodes that are gone.
const TIDY: Duration = Duration::from_secs(3600);

/// What this is made of.
pub struct Setup {
    /// What does everything else.
    pub core: Arc<dyn Core>,
    /// The tree in the middle of it.
    pub tree: Tree,
    /// The time.
    pub clock: Arc<dyn Fn() -> Time + Send + Sync>,
    /// Hears about problems that whoever runs the server should know.
    pub trouble: Arc<dyn Fn(&str) + Send + Sync>,
}

/// The tree, with programs that dial in. Cheap to clone.
#[derive(Clone)]
pub struct Dials(pub(crate) Arc<Inner>);

pub(crate) struct Inner {
    core: Arc<dyn Core>,
    tree: Tree,
    clock: Arc<dyn Fn() -> Time + Send + Sync>,
    trouble: Arc<dyn Fn(&str) + Send + Sync>,
    key: OnceCell<Pair>,
    codes: Codes,
    everybody: Everybody,
    news: broadcast::Sender<News>,
    log: Log,
}

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something that does not answer.
fn not_here(why: impl Into<String>) -> Error {
    Error::Unavailable { what: why.into() }
}

impl Dials {
    /// Stands around `setup.core`. `file` is where it writes down who used what.
    pub fn open(setup: Setup, file: &Path) -> Result<Self> {
        let Setup {
            core,
            tree,
            clock,
            trouble,
        } = setup;
        let log = Log::open(file, clock())?;
        Ok(Self(Arc::new(Inner {
            core,
            tree,
            clock,
            trouble,
            key: OnceCell::new(),
            codes: Codes::default(),
            everybody: Everybody::default(),
            news: broadcast::Sender::new(256),
            log,
        })))
    }

    /// Hears of every program that comes or goes.
    pub fn listen(&self) -> broadcast::Receiver<News> {
        self.0.news.subscribe()
    }

    /// Small upkeep, for as long as the program runs. Start it once.
    pub async fn tend(&self) {
        loop {
            if let Err(e) = self.0.forget_the_gone().await {
                (self.0.trouble)(&e.to_string());
            }
            tokio::time::sleep(TIDY).await;
        }
    }

    /// The tree in the middle.
    pub fn tree(&self) -> &Tree {
        &self.0.tree
    }

    /// The time.
    pub fn now(&self) -> Time {
        self.0.now()
    }
}

impl Inner {
    /// Forgets what happened at nodes that were removed for good.
    async fn forget_the_gone(&self) -> Result<()> {
        for node in self.log.nodes()? {
            if let Err(Error::NotFound { .. }) = self.tree.dialer(&node).await {
                self.log.forget(&node)?;
                hold(&self.everybody.last).remove(&node);
            }
        }
        Ok(())
    }

    fn now(&self) -> Time {
        (self.clock)()
    }

    /// Who we are, for the programs that dial in.
    async fn key(&self) -> Result<&Pair> {
        let make = || async {
            let new = Pair::new().map_err(|e| Error::broken(e.to_string()))?;
            let written = new.write();
            let kept = self
                .tree
                .own_key("programs", move || written.to_string())
                .await?;
            let wrong = || Error::broken("the key of the server cannot be read");
            Pair::read(kept.reveal()).ok_or_else(wrong)
        };
        self.key.get_or_try_init(make).await
    }

    /// Everybody who watches hears that something about a program is different.
    fn ring(&self, node: &NodeId) {
        self.tree.ring_program(node);
    }
}
