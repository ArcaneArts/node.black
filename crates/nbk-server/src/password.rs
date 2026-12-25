//! Passwords, kept as Argon2id hashes.

use crate::guard::Network;
use argon2::password_hash::phc::PasswordHash;
use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use nbk_core::Error;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::Semaphore;
use unicode_normalization::UnicodeNormalization;

/// The memory one check takes, in KiB. It is what makes guessing expensive for
/// someone who stole the hashes. More than twice what OWASP asks for.
const MEMORY: u32 = 48 << 10;
const ROUNDS: u32 = 2;
/// How many strangers are checked at once. More would let them use up our memory.
const AT_ONCE: usize = 3;
/// How many can wait for that from one network, and from everywhere. A check
/// takes about a tenth of a second, so nobody waits long behind them.
const FROM_ONE: usize = 5;
const FROM_ALL: usize = 100;
/// When to come back if that is full.
const LATER: Duration = Duration::from_secs(5);
const SHORTEST: usize = 10;
const LONGEST: usize = 1000;

static ARGON: LazyLock<Argon2<'static>> = LazyLock::new(|| {
    let params = Params::new(MEMORY, ROUNDS, 1, None).expect("these numbers are allowed");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
});

/// Checks passwords, a few at a time.
///
/// There is a turn that strangers never get. So however many of them guess,
/// whoever was here before, is signed in, or has an invitation does not stand
/// behind them.
pub(crate) struct Passwords {
    strangers: Arc<Semaphore>,
    known: Arc<Semaphore>,
    /// Strangers who are checked or wait for it, by where they come from.
    waiting: Waiting,
}

/// How many strangers from each network are checked or waiting.
type Waiting = Arc<Mutex<HashMap<Network, usize>>>;

impl Default for Passwords {
    fn default() -> Self {
        Self {
            strangers: Arc::new(Semaphore::new(AT_ONCE)),
            known: Arc::new(Semaphore::new(1)),
            waiting: Arc::default(),
        }
    }
}

/// Where somebody stands.
pub(crate) enum Line {
    /// They showed already that they belong here.
    Known,
    /// Anybody, from this network.
    Strangers(Network),
}

/// A place in a line. It is free again when this is dropped.
pub(crate) struct Turn {
    line: Arc<Semaphore>,
    counted: Option<(Network, Waiting)>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some((from, waiting)) = &self.counted {
            let mut waiting = waiting.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(count) = waiting.get_mut(from) {
                *count -= 1;
                if *count == 0 {
                    waiting.remove(from);
                }
            }
        }
    }
}

/// The same letters typed on two keyboards can be different bytes.
fn bytes(password: &str) -> Vec<u8> {
    password.nfc().collect::<String>().into_bytes()
}

/// Says what is wrong with a new password. Long is what counts, so there are no
/// rules about digits and signs.
pub(crate) fn check_new(password: &str) -> nbk_core::Result<()> {
    let wrong = |why: String| Err(Error::bad_input("password", why));
    if password.chars().count() < SHORTEST {
        return wrong(format!("needs at least {SHORTEST} characters"));
    }
    if password.len() > LONGEST {
        return wrong(format!("can have at most {LONGEST} bytes"));
    }
    let mut chars = password.chars();
    let first = chars.next();
    if chars.all(|c| Some(c) == first) {
        return wrong("is one character over and over".into());
    }
    Ok(())
}

impl Passwords {
    /// Takes a place in a line, or says when to come back if it is full.
    pub(crate) fn line_up(&self, line: Line) -> Result<Turn, Duration> {
        let Line::Strangers(from) = line else {
            let line = self.known.clone();
            return Ok(Turn {
                line,
                counted: None,
            });
        };
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let all: usize = waiting.values().sum();
        let here = waiting.entry(from).or_default();
        if *here >= FROM_ONE || all >= FROM_ALL {
            // Nobody has a count of nothing.
            waiting.retain(|_, count| *count > 0);
            return Err(LATER);
        }
        *here += 1;
        Ok(Turn {
            line: self.strangers.clone(),
            counted: Some((from, self.waiting.clone())),
        })
    }

    /// The hash to keep, of a new password. Only for somebody who may set one.
    pub(crate) async fn hash(&self, password: &str) -> nbk_core::Result<String> {
        let bytes = bytes(password);
        let turn = Turn {
            line: self.known.clone(),
            counted: None,
        };
        let hash = turn.alone(move || {
            let hash: PasswordHash = ARGON.hash_password(&bytes)?;
            Ok::<_, argon2::password_hash::Error>(hash.to_string())
        });
        hash.await?
            .map_err(|e| Error::broken(format!("a password could not be hashed: {e}")))
    }
}

impl Turn {
    /// Does the work when it is their turn. The place is free once it is done,
    /// also if whoever asked is gone by then.
    async fn alone<T: Send + 'static>(
        self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> nbk_core::Result<T> {
        let turn = self.line.clone().acquire_owned().await;
        let turn = turn.map_err(|_| Error::broken("nobody checks passwords any more"))?;
        crate::wait(move || {
            let _turn = (turn, self);
            work()
        })
        .await
    }

    /// Whether a password is the right one. Without a hash it takes as long and
    /// says no, so nobody learns who has an account by the time it takes.
    pub(crate) async fn check(
        self,
        password: &str,
        hash: Option<String>,
    ) -> nbk_core::Result<bool> {
        if password.len() > LONGEST {
            return Ok(false);
        }
        let bytes = bytes(password);
        self.alone(move || match hash {
            Some(hash) => ARGON.verify_password(&bytes, hash.as_str()).is_ok(),
            None => {
                let hash = ARGON
                    .hash_password(&bytes)
                    .map(|hash: PasswordHash| hash.to_string());
                drop(std::hint::black_box(hash));
                false
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_right_password_works() {
        let passwords = Passwords::default();
        // Written with one character for ü, and with two.
        let hash = passwords.hash("gr\u{fc}n wie gras").await.unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=49152,t=2,p=1$"),
            "{hash}"
        );
        let known = || passwords.line_up(Line::Known).unwrap();
        let check = async |text: &str| known().check(text, Some(hash.clone())).await.unwrap();
        assert!(check("gru\u{308}n wie gras").await);
        assert!(!check("grun wie gras").await);
        assert!(!check("").await);
        assert!(!known().check("gr\u{fc}n wie gras", None).await.unwrap());
        assert!(!known().check("x", Some("damaged".into())).await.unwrap());
        assert_ne!(hash, passwords.hash("gr\u{fc}n wie gras").await.unwrap());
    }

    #[test]
    fn a_line_has_an_end_and_places_come_back() {
        let passwords = Passwords::default();
        let network = |n: u8| Network::from(std::net::IpAddr::from([10, 0, n, 1]));
        let stranger = |n| passwords.line_up(Line::Strangers(network(n)));
        let mut turns: Vec<_> = (0..FROM_ONE).map(|_| stranger(0).unwrap()).collect();
        assert!(stranger(0).is_err(), "one network cannot fill it");
        for n in FROM_ONE..FROM_ALL {
            turns.push(stranger(n as u8).unwrap());
        }
        assert!(stranger(200).is_err(), "nobody waits behind more than that");
        assert!(passwords.line_up(Line::Known).is_ok());
        turns.clear();
        assert!(stranger(0).is_ok());
        assert!(passwords.waiting.lock().unwrap().is_empty());
    }

    #[test]
    fn new_passwords_are_long() {
        assert!(check_new("correct horse").is_ok());
        assert!(check_new("ääääääääää").is_err());
        assert!(check_new("short").is_err());
        assert!(check_new(&"long ".repeat(500)).is_err());
    }
}
