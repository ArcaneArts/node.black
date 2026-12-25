//! Signing in with a name and a key, the way Git and calendar apps do it: they
//! ask for a name and a password, and send both with every request.
//!
//! The password is a key somebody made for that one app, on the page of their
//! account. Their real password never works here, so an app that keeps it badly
//! gives away no more than what the key may do, and cutting off the key ends it.

use crate::door::Door;
use crate::guard::{Guard, Network, Who};
use crate::reply::{Fail, Reply};
use crate::serve;
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use nbk_core::{Caller, Error};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// How many names with a key we remember having heard. Then the older half goes.
const MOST: usize = 20_000;

/// Slows down whoever guesses keys.
///
/// The same key twice is no second guess. An app sends its key with everything
/// it asks, several at once, and goes on with that after somebody cut it off. So
/// only what we have not heard before counts, and an app that was cut off slows
/// down nobody else in the building. It still has to be right each time.
///
/// Counted apart from passwords, or such an app could keep its owner from
/// signing in.
#[derive(Default)]
pub(crate) struct Keys {
    guard: Guard,
    heard: Mutex<HashMap<[u8; 32], Instant>>,
}

impl Keys {
    /// Whether they may try this one, and then whether it counts as a try.
    fn may_try(&self, said: [u8; 32], counted: &[Who], now: Instant) -> Reply<bool> {
        let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(last) = heard.get_mut(&said) {
            *last = now;
            return Ok(false);
        }
        self.guard.may_try(counted, now).map_err(Fail::wait)?;
        if heard.len() >= MOST {
            let mut times: Vec<Instant> = heard.values().copied().collect();
            times.sort_unstable();
            let middle = times[times.len() / 2];
            heard.retain(|_, last| *last > middle);
        }
        heard.insert(said, now);
        Ok(true)
    }
}

/// The name and the key in a request.
fn said(headers: &HeaderMap) -> Option<(String, String)> {
    let sent = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (how, both) = sent.split_once(' ')?;
    if !how.eq_ignore_ascii_case("basic") {
        return None;
    }
    let both = String::from_utf8(STANDARD.decode(both.trim()).ok()?).ok()?;
    let (name, key) = both.split_once(':')?;
    Some((name.trim().to_owned(), key.trim().to_owned()))
}

impl Door {
    /// Finds out who is calling from a name and a key. Cookies do not count, and
    /// a wrong name gets the same answer as a wrong key.
    pub(super) async fn enter_by_name(&self, parts: &Parts) -> Reply<Caller> {
        let (name, key) = said(&parts.headers).ok_or(Error::SignedOut)?;
        let user = match self.accounts.account(&name).await {
            Ok(user) => Some(user.id),
            Err(Error::NotFound { .. } | Error::BadInput { .. }) => None,
            Err(e) => return Err(e.into()),
        };
        let from = Network::from(serve::from(&parts.extensions, &parts.headers));
        // By ID if there is one, or both names of a user would count apart.
        let account = match &user {
            Some(user) => user.to_string(),
            None => format!("nobody {}", name.to_lowercase()),
        };
        let counted = [
            Who::Here(account.clone(), from),
            Who::From(from),
            Who::Account(account),
        ];
        let mut hash = Sha256::new();
        hash.update(name.len().to_le_bytes());
        hash.update(&name);
        hash.update(&key);
        let counts = self
            .keys
            .may_try(hash.finalize().into(), &counted, Instant::now())?;
        let caller = self.accounts.enter(&key, None).await?;
        if Some(&caller.user) != user.as_ref() {
            return Err(Error::SignedOut.into());
        }
        if counts {
            self.keys.guard.was_right(&counted);
        }
        Ok(caller)
    }
}
