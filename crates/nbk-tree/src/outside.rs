//! Other servers: which ones a node may reach, and which of its secrets go
//! where.
//!
//! A secret belongs to the servers it was given for. When somebody types a
//! password and the driver tries it right away, those servers are remembered with
//! it. After that it goes nowhere else, even if somebody with Write changes the
//! name of the server in a record. Whoever moves to another server types the
//! password again.

use crate::bag::Bag;
use crate::host::Eyes;
use crate::own::New;
use crate::people::Me;
use crate::{Inner, Tree, hold, stored};
use nbk_core::{Error, Hidden, Result, Settings};
use nbk_driver::secret::reveal;
use nbk_reach::{Allowed, How, Place, Reach, Secrets};
use nbk_store::By;
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::{Arc, Mutex};

/// How every stand-in starts: as it is, and in Base64 after any number of other
/// letters.
const START: [&str; 4] = [
    "nbk-secret-",
    "bmJrLXNlY3JldC",
    "5iay1zZWNyZXQt",
    "uYmstc2VjcmV0L",
];

fn has(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|some| some == what)
}

/// In front of a secret that is kept together with its servers. A secret that
/// somebody typed never starts with this.
const WITH_SERVERS: char = '\u{2}';
/// What a driver reads where a server repeats a secret. Never the stand-in: that
/// text can end up in an error that people read, and whoever knows a stand-in
/// can write it in something that goes to that server.
const HIDDEN: &str = "(hidden)";
/// A shorter secret is not looked for in what a server says, because it would be
/// found in ordinary words.
const SHORT: usize = 6;
/// A secret can be for a server to read from and one to send with, and little
/// more.
const SERVERS: usize = 8;
/// How many servers in private networks can be allowed.
const ALLOWED: usize = 200;

/// A secret, and the servers it was given for. None yet, if it was not used.
#[derive(Clone, Default)]
pub(crate) struct Owned {
    pub secret: Option<Hidden>,
    pub servers: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Written {
    secret: Hidden,
    servers: Vec<String>,
}

impl Owned {
    pub fn read(text: &str) -> Self {
        let with = text.strip_prefix(WITH_SERVERS);
        match with.and_then(|text| serde_json::from_str::<Written>(text).ok()) {
            Some(Written { secret, servers }) => Self {
                secret: Some(secret),
                servers,
            },
            None => Self {
                secret: Some(Hidden::new(text)),
                servers: vec![],
            },
        }
    }

    pub fn write(secret: &Hidden, servers: &[String]) -> Result<Hidden> {
        if servers.is_empty() {
            return Ok(secret.clone());
        }
        let written = Written {
            secret: secret.clone(),
            servers: servers.to_vec(),
        };
        let wrong = |_| Error::broken("a secret cannot be written");
        let text = serde_json::to_string(&written).map_err(wrong)?;
        Ok(Hidden::new(format!("{WITH_SERVERS}{text}")))
    }
}

/// A server the way it is compared.
fn tidy(host: &str) -> String {
    host.trim_end_matches('.').to_lowercase()
}

/// The secrets of one node, for one connection.
pub(crate) struct Mine {
    eyes: Arc<Eyes>,
    /// What they are called, with their stand-ins.
    known: Vec<(String, String)>,
    /// The ones that went out.
    used: Mutex<Vec<Hidden>>,
}

impl Mine {
    pub fn of(eyes: Arc<Eyes>) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            known: eyes.stand_ins()?,
            eyes,
            used: Mutex::default(),
        }))
    }

    /// The secrets that have a stand-in in these bytes.
    fn within(&self, bytes: &[u8]) -> Vec<&(String, String)> {
        // Most bytes have none, and there can be many of them.
        if !START.iter().any(|start| has(bytes, start.as_bytes())) {
            return vec![];
        }
        let known = self.known.iter();
        let there = known.filter(|(_, fake)| reveal(bytes, fake, "").is_some());
        there.collect()
    }

    /// The secret, if it may go to this server.
    fn for_server(&self, name: &str, host: &str) -> Result<Hidden> {
        let host = tidy(host);
        let Owned { secret, servers } = self.eyes.owned(name)?;
        let secret = secret.ok_or_else(|| Error::not_found("this password"))?;
        if crate::keys::is_key(&secret) {
            return Err(Error::refused("this key never leaves the server"));
        }
        if servers.contains(&host) {
            return Ok(secret);
        }
        // It is just being typed, or was never used so far. This is written down
        // before it goes out, so that two connections at once cannot both be the
        // first.
        let is_new = self.eyes.is_typed(name) || servers.is_empty();
        if is_new && servers.len() < SERVERS {
            self.eyes.goes(name, &secret, &host)?;
            let now = self.eyes.owned(name)?;
            if now.secret.as_ref() == Some(&secret) && now.servers.contains(&host) {
                return Ok(secret);
            }
        }
        let servers = self.eyes.owned(name)?.servers;
        Err(Error::refused(format!(
            "the {} was given for {}, and not for {host}. Enter it again",
            name.replace('_', " "),
            servers.join(" and "),
        )))
    }
}

fn no(why: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, why.to_string())
}

/// Writes a text so that nothing in it means anything in a web address.
fn in_an_address(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
    let one = |b: u8| match plain(b) {
        true => char::from(b).to_string(),
        false => format!("%{b:02X}"),
    };
    text.bytes().map(one).collect()
}

impl Secrets for Mine {
    fn fill(&self, bytes: &[u8], to: Place<'_>, how: How) -> io::Result<Option<Vec<u8>>> {
        let mut out: Option<Vec<u8>> = None;
        for (name, fake) in self.within(bytes) {
            if !to.safe {
                let name = name.replace('_', " ");
                return Err(no(format!(
                    "the {name} would go out before the connection is encrypted"
                )));
            }
            let secret = self.for_server(name, to.host).map_err(no)?;
            let real = match how {
                How::Plain => secret.reveal().to_owned(),
                How::Address => in_an_address(secret.reveal()),
            };
            let filled = reveal(out.as_deref().unwrap_or(bytes), fake, &real);
            hold(&self.used).push(secret);
            out = filled.or(out);
        }
        Ok(out)
    }

    fn address(&self, text: &str) -> Option<String> {
        for (name, fake) in &self.known {
            let Some(rest) = text.strip_prefix(fake.as_str()) else {
                continue;
            };
            let secret = self.eyes.owned(name).ok()?.secret?;
            let real = secret.reveal().trim();
            let (way, place) = real.split_once("://")?;
            // How some programs write an address to follow.
            let way = match way.to_ascii_lowercase().as_str() {
                "http" => "http",
                "https" | "webcal" | "webcals" => "https",
                _ => return None,
            };
            let real = format!("{way}://{place}");
            hold(&self.used).push(secret);
            return Some(real + rest);
        }
        None
    }

    fn hide(&self, bytes: &[u8]) -> Option<Vec<u8>> {
        let mut out: Option<Vec<u8>> = None;
        for secret in &*hold(&self.used) {
            if secret.reveal().len() >= SHORT {
                let hidden = reveal(out.as_deref().unwrap_or(bytes), secret.reveal(), HIDDEN);
                out = hidden.or(out);
            }
        }
        out
    }
}

impl Tree {
    /// Uses another way out than the usual one. Call it before anything else.
    /// For tests.
    pub fn reach_through(&self, reach: Reach) -> Result<()> {
        let again = |_| Error::refused("something was reached already");
        self.0.reach.set(reach).map_err(again)
    }
}

impl Inner {
    /// A secret that is kept, and which servers it is for.
    pub fn owned(&self, node: &str, name: &str) -> Result<Owned> {
        let kept = self.storage.secret(node, name);
        let Some(kept) = kept.map_err(|e| self.wrong(e))? else {
            return Ok(Owned::default());
        };
        let text = std::str::from_utf8(kept.reveal());
        Ok(Owned::read(
            text.map_err(|_| Error::broken("a secret is not a text"))?,
        ))
    }

    /// Writes down where a secret goes first, if nobody said where it belongs.
    /// Nothing happens if somebody else was faster.
    pub fn first_server(&self, node: &str, name: &str, secret: Hidden, host: &str) -> Result<()> {
        let by = By {
            at: (self.clock)(),
            ..By::default()
        };
        let new = New::First(secret, host.to_owned());
        self.set_secret(&by, &stored::id(node)?, name, &new)
    }

    pub fn reach(&self) -> &Reach {
        self.reach.get_or_init(Reach::new)
    }

    /// The servers in private networks that somebody allowed.
    pub fn allowed(&self) -> Result<Allowed> {
        let servers = &self.top()?.bag.servers;
        Allowed::new(servers).map_err(Error::broken)
    }

    /// Changes that list. This decides what everybody's drivers can reach in the
    /// network the server is in, so it takes a person who runs all of it.
    pub fn allow_servers(&self, me: &Me, by: &By, servers: Vec<String>) -> Result<Settings> {
        if servers.len() > ALLOWED {
            return Err(Error::bad_input("servers", "has too many in it"));
        }
        let servers = servers.iter().map(|one| one.trim().to_owned());
        let servers: Vec<_> = servers.filter(|one| !one.is_empty()).collect();
        Allowed::new(&servers).map_err(|why| Error::bad_input("servers", why))?;
        let _alone = self.alone();
        self.needs_top(&self.me(&me.caller)?)?;
        let (place, entry) = self.place(&stored::id(crate::TOP)?)?;
        // A text can talk an AI into much, and a key can be stolen. Neither opens the
        // network at somebody's home.
        if servers.iter().any(|one| !place.bag.servers.contains(one)) {
            me.is_really_them()?;
        }
        let bag = Bag {
            servers,
            ..place.bag.clone()
        };
        let rev = self.set_bag(&place, by, entry.rev, &bag)?;
        Ok(bag.settings(rev))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_read_as_it_was_written() {
        let secret = Hidden::new("{\"secret\":\"x\"}");
        for servers in [vec![], vec!["a.test".to_owned(), "b.test".to_owned()]] {
            let written = Owned::write(&secret, &servers).unwrap();
            let read = Owned::read(written.reveal());
            assert_eq!(read.secret.unwrap(), secret);
            assert_eq!(read.servers, servers);
        }
        assert_eq!(in_an_address("a/b c%?ü"), "a%2Fb%20c%25%3F%C3%BC");
    }
}
