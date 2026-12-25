//! How node.black reaches other servers: a mail server, a calendar somebody
//! follows, a picture in a mail.
//!
//! Drivers never open a connection themselves. They ask the core, and the core
//! asks this crate, which takes care of four things:
//!
//! - **Where it goes.** A name is looked up, the addresses are checked, and the
//!   connection goes to one that was checked. So a name cannot lead somewhere
//!   else a moment later. See [`is_public`] and [`Allowed`].
//! - **Who is there.** TLS, with the authorities this computer trusts. Over SSH, the
//!   key that the server showed the first time.
//! - **Secrets.** A driver writes a stand-in, and the real one takes its place
//!   on the way out, if this server is the one it is for. See [`Secrets`].
//! - **An end to it.** Every step has a limit in time, and what a stranger sends
//!   also one in bytes.

mod address;
mod allowed;
mod dial;
mod http;
mod mac;
mod names;
mod pipe;
mod secrets;
mod ssh;
mod wire;

pub use address::is_public;
pub use allowed::Allowed;
pub use dial::Names;
pub use mac::mac_for;
pub use names::{System, Through};
pub use secrets::{How, Nothing, Place, Secrets};

use nbk_driver::{Answer, Ask, Error, Result, Server, SignIn, Wire};
use rustls::pki_types::CertificateDer;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// How long to wait for others.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Until a connection stands, with TLS.
    pub connect: Duration,
    /// Until an answer over HTTP begins.
    pub answer: Duration,
    /// Until the next piece of an answer comes.
    pub silence: Duration,
    /// For all of something from an address that a stranger wrote.
    pub whole: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(15),
            answer: Duration::from_secs(30),
            silence: Duration::from_secs(30),
            whole: Duration::from_secs(60),
        }
    }
}

/// Who may say that a server is who it claims to be.
#[derive(Debug, Clone, Default)]
pub enum Roots {
    /// The authorities this computer trusts.
    #[default]
    System,
    /// Only these. For tests.
    These(Vec<CertificateDer<'static>>),
}

/// How many things from strangers' addresses are fetched at the same time.
const STRANGERS: usize = 32;

/// The way out. One for the whole program.
pub struct Reach {
    names: Arc<dyn Names>,
    limits: Limits,
    tls: Arc<dial::Tls>,
    strangers: Arc<Semaphore>,
}

impl Default for Reach {
    fn default() -> Self {
        Self {
            names: Arc::new(System::default()),
            limits: Limits::default(),
            tls: Arc::default(),
            strangers: Arc::new(Semaphore::new(STRANGERS)),
        }
    }
}

impl Reach {
    /// The usual way: what this computer knows about names and authorities.
    pub fn new() -> Self {
        Self::default()
    }

    /// Looks names up in another way. For tests.
    #[must_use]
    pub fn names(mut self, names: Arc<dyn Names>) -> Self {
        self.names = names;
        self
    }

    /// Trusts others than this computer does. For tests.
    #[must_use]
    pub fn roots(mut self, roots: Roots) -> Self {
        self.tls = Arc::new(dial::Tls::new(roots));
        self
    }

    /// Waits for longer or shorter.
    #[must_use]
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Asks the name servers of the world about a name: `MX` of `example.org`. Each
    /// answer is written as in a zone file. Empty if there is nothing.
    pub async fn lookup(&self, name: &str, kind: &str) -> Result<Vec<String>> {
        let gone = || Error::Unavailable {
            what: "the name servers of the internet".into(),
        };
        let asked = self.names.ask(name, kind);
        let answer = tokio::time::timeout(self.limits.connect, asked).await;
        answer.map_err(|_| gone())?.map_err(|e| match e.kind() {
            std::io::ErrorKind::InvalidInput => Error::bad_input("name", e.to_string()),
            _ => gone(),
        })
    }

    /// Opens a connection to a server that somebody chose. One in a private
    /// network has to be allowed. Secrets go through it once it is protected, or
    /// if it never leaves that network.
    pub async fn connect(
        &self,
        to: &Server,
        allowed: &Allowed,
        secrets: Arc<dyn Secrets>,
    ) -> Result<Box<dyn Wire>> {
        wire::open(self, to, allowed, secrets).await
    }

    /// Signs in over SSH at a server that somebody chose, by the same rules. Secrets
    /// only go to it if it shows the key that it showed before. Also gives that key.
    pub async fn connect_ssh(
        &self,
        to: &Server,
        sign_in: &SignIn,
        allowed: &Allowed,
        secrets: Arc<dyn Secrets>,
    ) -> Result<(Box<dyn Wire>, String)> {
        ssh::open(self, to, sign_in, allowed, &*secrets).await
    }

    /// Asks something over HTTP, at an address that somebody chose. Follows where
    /// it is sent, but never from the internet into a private network, and
    /// without taking secrets to another server.
    pub async fn fetch(
        &self,
        ask: Ask,
        allowed: &Allowed,
        secrets: Arc<dyn Secrets>,
    ) -> Result<Answer> {
        http::fetch(self, ask, allowed, secrets, None).await
    }

    /// The same for an address that a stranger wrote. Only reaches the public
    /// internet, knows no secrets, and ends in an error after this many bytes.
    pub async fn fetch_public(&self, ask: Ask, most: u64) -> Result<Answer> {
        let nothing = Arc::new(Nothing);
        http::fetch(self, ask, &Allowed::default(), nothing, Some(most)).await
    }
}
