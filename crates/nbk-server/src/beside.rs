//! Asking the device beside this one: a computer shows a picture, somebody scans
//! it with a phone they are signed in on, and says yes there.
//!
//! The picture has a short code in it. Whoever sees the code can look at what is
//! asking and say yes or no for their own account, and nothing else: only the one
//! who asked has the secret that turns a yes into a sign-in. The code lasts for a
//! few minutes and works once.
//!
//! The same way a browser shows for an app who is using it, because a passkey
//! works in a browser and not in an app.

use crate::codes;
use crate::door::random_id;
use crate::guard::Network;
use nbk_core::{Caller, Error, Result, UserId, plain_code};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long somebody has to find their phone.
pub(crate) const LASTS: Duration = Duration::from_secs(5 * 60);
/// How many can be open at once, and how many of them from one network. Anybody
/// can open one. When it is full, the oldest from there goes.
const MOST: usize = 2_000;
const FROM_ONE: usize = 20;

/// What a yes is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Wants {
    /// To be signed in, as whoever says yes. An app says its name.
    In { app: Option<String> },
    /// To have shown who they are, for somebody who is signed in already.
    Proof { user: UserId, connection: String },
}

/// One that waits for an answer.
#[derive(Debug, Clone)]
pub(crate) struct Asking {
    pub(crate) wants: Wants,
    /// What to call it: `Safari on a Mac`.
    pub(crate) name: String,
    pub(crate) from: IpAddr,
    secret: String,
    at: Instant,
    yes: Option<Yes>,
}

/// Who said yes, and when they had shown who they are.
#[derive(Debug, Clone)]
pub(crate) struct Yes {
    pub(crate) by: Caller,
    pub(crate) proved: Instant,
}

/// What whoever asked gets to hear.
pub(crate) enum Heard {
    Nothing,
    Yes(Wants, Yes),
}

#[derive(Default)]
pub(crate) struct Beside(Mutex<HashMap<String, Asking>>);

fn over() -> Error {
    Error::refused("this code was used, or is too old. Get a new one")
}

impl Beside {
    fn hold(&self) -> MutexGuard<'_, HashMap<String, Asking>> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, one| one.at.elapsed() < LASTS);
        all
    }

    /// Asks. Gives the code for the picture, and the secret that nobody else may
    /// have.
    pub(crate) fn ask(&self, wants: Wants, name: String, from: IpAddr) -> Result<(String, String)> {
        let (code, secret) = (codes::short()?, random_id()?);
        let mut all = self.hold();
        let oldest = |near: &dyn Fn(&Asking) -> bool, most: usize| {
            let some = all.iter().filter(|(_, one)| near(one));
            let full = some.clone().count() >= most;
            let first = some.min_by_key(|(_, one)| one.at);
            first.filter(|_| full).map(|(code, _)| code.clone())
        };
        let network = Network::from(from);
        let from_there = |one: &Asking| Network::from(one.from) == network;
        let goes = oldest(&from_there, FROM_ONE).or_else(|| oldest(&|_| true, MOST));
        if let Some(goes) = goes {
            all.remove(&goes);
        }
        let one = Asking {
            wants,
            name,
            from,
            secret: codes::hash(&secret),
            at: Instant::now(),
            yes: None,
        };
        all.insert(plain_code(&code), one);
        Ok((code, secret))
    }

    /// What asks with a code, as long as nobody has answered.
    pub(crate) fn look(&self, code: &str) -> Result<Asking> {
        let all = self.hold();
        let found = all.get(&plain_code(code));
        let found = found.filter(|one| one.yes.is_none());
        found.cloned().ok_or_else(over)
    }

    /// Answers. The first answer counts, and a no is the end of it.
    pub(crate) fn answer(&self, code: &str, yes: Option<Yes>) -> Result<()> {
        let (mut all, code) = (self.hold(), plain_code(code));
        let one = all.get_mut(&code).filter(|one| one.yes.is_none());
        let one = one.ok_or_else(over)?;
        match yes {
            Some(yes) => one.yes = Some(yes),
            None => drop(all.remove(&code)),
        }
        Ok(())
    }

    /// Whether there is an answer, for the one who asked. A yes is given once.
    pub(crate) fn hear(&self, code: &str, secret: &str) -> Result<Heard> {
        let (mut all, code) = (self.hold(), plain_code(code));
        let one = all.get(&code);
        let one = one.filter(|one| one.secret == codes::hash(secret));
        if one.ok_or_else(over)?.yes.is_none() {
            return Ok(Heard::Nothing);
        }
        match all.remove(&code) {
            Some(Asking {
                wants,
                yes: Some(yes),
                ..
            }) => Ok(Heard::Yes(wants, yes)),
            _ => Err(over()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(beside: &Beside, from: &str) -> (String, String) {
        let wants = Wants::In { app: None };
        let from = from.parse().unwrap();
        beside.ask(wants, "Safari on a Mac".into(), from).unwrap()
    }

    fn yes(user: &str) -> Option<Yes> {
        Some(Yes {
            by: Caller {
                user: user.parse().unwrap(),
                connection: None,
                really: None,
                zone: None,
                proved: None,
            },
            proved: Instant::now(),
        })
    }

    #[test]
    fn only_the_one_who_asked_gets_the_answer_and_once() {
        let beside = Beside::default();
        let (code, secret) = ask(&beside, "10.0.0.1");
        assert!(matches!(beside.hear(&code, &secret), Ok(Heard::Nothing)));
        // Somebody took a picture of the picture.
        assert!(beside.hear(&code, "a guess").is_err());
        assert!(beside.hear(&code, "").is_err());
        beside.answer(&code.to_lowercase(), yes("sam")).unwrap();
        assert!(beside.answer(&code, yes("eve")).is_err(), "too late");
        assert!(beside.answer(&code, None).is_err());
        assert!(beside.look(&code).is_err());
        assert!(beside.hear(&code, "a guess").is_err());
        let Ok(Heard::Yes(_, yes)) = beside.hear(&code, &secret) else {
            panic!("no answer");
        };
        assert_eq!(yes.by.user.as_str(), "sam");
        assert!(beside.hear(&code, &secret).is_err(), "once");
    }

    #[test]
    fn a_no_is_the_end_of_it() {
        let beside = Beside::default();
        let (code, secret) = ask(&beside, "10.0.0.1");
        beside.answer(&code, None).unwrap();
        assert!(beside.hear(&code, &secret).is_err());
        assert!(beside.answer(&code, yes("sam")).is_err());
    }

    #[test]
    fn nobody_pushes_out_what_others_asked() {
        let beside = Beside::default();
        let (code, secret) = ask(&beside, "10.0.0.1");
        for _ in 0..3 * MOST {
            ask(&beside, "10.0.0.2");
        }
        assert!(beside.hear(&code, &secret).is_ok());
        assert_eq!(beside.hold().len(), FROM_ONE + 1);
    }
}
