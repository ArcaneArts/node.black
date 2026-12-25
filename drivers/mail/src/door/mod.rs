//! Where the world leaves mail for addresses of our own (SMTP, RFC 5321).
//!
//! Anybody can come to this door and say anything. So:
//!
//! - **It only takes what is for us.** Who does not have an address here hears so
//!   before the letter is sent. It never passes anything on, and there is no way to
//!   sign in, so there is nothing to guess.
//! - **It never answers with a letter.** What it does not want it refuses while the
//!   sender is still there. Somebody whose address was made up never hears of it.
//! - **One letter is one letter.** It ends where RFC 5321 says and nowhere else, and
//!   one with other ends of lines in it is refused. Two servers that see different
//!   ends can be made to believe that a stranger wrote as somebody else.
//! - **Nobody can fill it.** Size, time, connections, mistakes and memory all have
//!   an end.
//! - **It says yes when the letter is safe**, on the disk of every inbox it is for.
//!   Before that, the sender keeps it and tries again.

mod check;
mod gray;
mod letter;
mod talk;

pub use check::{Checks, Verdict};

use gray::Gray;
use nbk_driver::{Result, async_trait};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_rustls::TlsAcceptor;

/// Who an address belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whose {
    /// Not an address of ours at all.
    Nobodys,
    /// The domain is ours, and there is no such address.
    Unknown,
    /// An inbox, by its ID.
    Inbox(String),
    /// It cannot be found out right now.
    NotNow,
}

/// A letter that was accepted, on its way to an inbox.
#[derive(Debug, Clone)]
pub struct Letter {
    /// Who sent it, as the other server said. Empty for a notice that something
    /// did not arrive.
    pub from: String,
    /// The address it came to.
    pub to: String,
    /// All of it, with what we found out at the top.
    pub bytes: Arc<Vec<u8>>,
    /// Whether it goes among the junk, and why.
    pub junk: Option<String>,
}

/// Who has the addresses and the inboxes.
#[async_trait]
pub trait Office: Send + Sync + 'static {
    /// Whose an address is. In small letters.
    async fn whose(&self, address: &str) -> Whose;
    /// Puts a letter in an inbox. When this returns, it is safe. The same letter
    /// may come again, because the sender did not hear that it is.
    async fn take(&self, inbox: &str, letter: Letter) -> Result<()>;
}

/// How much anybody gets.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The largest letter, in bytes.
    pub letter: usize,
    /// For all letters that are arriving at once, in bytes.
    pub memory: usize,
    /// Addresses in one letter.
    pub people: usize,
    /// Connections in all.
    pub connections: usize,
    /// Connections from one network.
    pub each: usize,
    /// Letters from one network in an hour.
    pub hourly: usize,
    /// Bytes in letters from one network in an hour. Without it one sender could
    /// fill the disk.
    pub hourly_bytes: usize,
    /// How long somebody may say nothing.
    pub silence: Duration,
    /// How long one letter may take to arrive.
    pub arriving: Duration,
    /// How long one connection may last.
    pub whole: Duration,
    /// Mistakes until we hang up. An address that is not here is one.
    pub mistakes: usize,
    /// Commands until a letter came in. Otherwise somebody could sit here for an hour
    /// and only say that they are still there.
    pub idle: usize,
    /// How long to wait before the greeting. Programs that send junk do not wait
    /// for it.
    pub greeting: Duration,
    /// How long somebody new has to wait before they come again. None for no
    /// waiting.
    pub gray: Option<Duration>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            letter: 50 << 20,
            memory: 512 << 20,
            people: 100,
            connections: 200,
            each: 10,
            hourly: 300,
            hourly_bytes: 1 << 30,
            silence: Duration::from_secs(60),
            arriving: Duration::from_secs(15 * 60),
            whole: Duration::from_secs(60 * 60),
            mistakes: 10,
            idle: 300,
            greeting: Duration::from_millis(500),
            gray: Some(Duration::from_secs(60)),
        }
    }
}

/// How the door looks from outside.
#[derive(Clone)]
pub struct Door {
    /// The name of this server, as others can look it up.
    pub name: String,
    /// What it takes to encrypt.
    pub tls: Option<TlsAcceptor>,
    /// Checks who really sent something.
    pub checks: Checks,
    /// See there.
    pub limits: Limits,
}

struct Shared {
    door: Door,
    office: Arc<dyn Office>,
    gray: Gray,
    seats: Arc<Semaphore>,
    each: Mutex<HashMap<IpAddr, usize>>,
    /// Bytes of letters that are arriving.
    held: AtomicUsize,
}

/// The part of an address that belongs to one customer.
fn network(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V4(ip) => IpAddr::V4((ip.to_bits() & 0xffff_ff00).into()),
        IpAddr::V6(ip) => IpAddr::V6(Ipv6Addr::from_bits(ip.to_bits() & (!0 << 64))),
    }
}

/// Takes mail for as long as this is awaited.
pub async fn serve(listener: TcpListener, door: Door, office: Arc<dyn Office>) {
    let limits = door.limits;
    let shared = Arc::new(Shared {
        gray: Gray::new(limits),
        seats: Arc::new(Semaphore::new(limits.connections)),
        each: Mutex::default(),
        held: AtomicUsize::new(0),
        door,
        office,
    });
    loop {
        let Ok((stream, from)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let shared = shared.clone();
        tokio::spawn(async move {
            let Some(seat) = shared.enter(from) else {
                talk::turn_away(stream, &shared.door.name).await;
                return;
            };
            let whole = shared.door.limits.whole;
            let _ = tokio::time::timeout(whole, talk::talk(&shared, stream, from.ip())).await;
            drop(seat);
        });
    }
}

impl Shared {
    fn enter(self: &Arc<Self>, from: SocketAddr) -> Option<Seat> {
        let all = self.seats.clone().try_acquire_owned().ok()?;
        let network = network(from.ip());
        let mut each = self.each.lock().unwrap_or_else(PoisonError::into_inner);
        let here = each.entry(network).or_default();
        if *here >= self.door.limits.each {
            return None;
        }
        *here += 1;
        Some(Seat {
            shared: self.clone(),
            network,
            _all: all,
        })
    }

    /// Room for some bytes of a letter, if there is any.
    fn hold(self: &Arc<Self>, bytes: usize) -> Option<Held> {
        let before = self.held.fetch_add(bytes, Ordering::AcqRel);
        let held = Held(self.clone(), bytes);
        // Dropping it gives the room back.
        (before + bytes <= self.door.limits.memory).then_some(held)
    }
}

/// Memory that a letter takes while it is here.
struct Held(Arc<Shared>, usize);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.fetch_sub(self.1, Ordering::AcqRel);
    }
}

/// A connection that counts.
struct Seat {
    shared: Arc<Shared>,
    network: IpAddr,
    _all: OwnedSemaphorePermit,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let each = self.shared.each.lock();
        let mut each = each.unwrap_or_else(PoisonError::into_inner);
        if let Some(here) = each.get_mut(&self.network) {
            *here -= 1;
            if *here == 0 {
                each.remove(&self.network);
            }
        }
    }
}

#[cfg(test)]
mod tests;
