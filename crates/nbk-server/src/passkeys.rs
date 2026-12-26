//! Passkeys. The checking is done by `webauthn-rs`. This remembers what was
//! asked until the answer comes, and finds the avatar a passkey belongs to.

use crate::door::random_id;
use crate::guard::Network;
use nbk_core::{Error, Passkey as Kept, Result, UserId};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use url::Url;
use uuid::Uuid;
use webauthn_rs::prelude::{
    DiscoverableAuthentication, DiscoverableKey, Passkey, PasskeyRegistration, PublicKeyCredential,
    RegisterPublicKeyCredential, Webauthn, WebauthnBuilder, WebauthnError,
};

/// How long someone may take to touch the sensor.
const LASTS: Duration = Duration::from_secs(5 * 60);
/// How many can be open at once. Strangers can start one, so there is an end.
const MOST: usize = 10_000;
/// How many of them from one network, so that nobody pushes out what others were
/// asked. An office behind one address has plenty.
const FROM_ONE: usize = 200;

/// A question that was asked.
enum Open {
    /// To make a passkey for this avatar, for the way in with this ID.
    New(UserId, String, PasskeyRegistration),
    /// To use one, whoever it belongs to.
    Use(DiscoverableAuthentication),
}

/// Questions that wait for their answer.
#[derive(Default)]
pub(crate) struct Passkeys(Mutex<HashMap<String, Asked>>);

struct Asked {
    at: Instant,
    from: Network,
    page: Url,
    open: Open,
}

fn failed(e: WebauthnError) -> Error {
    Error::refused(format!("this passkey did not work: {e}"))
}

/// The public half of one that we kept.
fn key(kept: &Kept) -> Result<Passkey> {
    let key = serde_json::from_value(kept.key.clone());
    key.map_err(|e| Error::broken(format!("a passkey: {e}")))
}

/// How a public half is kept.
pub(crate) fn value(key: &Passkey) -> Result<Value> {
    serde_json::to_value(key).map_err(|e| Error::broken(format!("a passkey: {e}")))
}

/// The ID of one, as text.
pub(crate) fn id(key: &Passkey) -> String {
    crate::door::hex(key.cred_id().as_ref())
}

/// A passkey belongs to the name of a site, so an address made of numbers
/// cannot have any.
fn site(page: &Url) -> Result<Webauthn> {
    let name = page.domain();
    let name = name.ok_or_else(|| Error::unsupported("passkeys without a name for this server"))?;
    let site = WebauthnBuilder::new(name, page).and_then(|site| site.rp_name("node.black").build());
    site.map_err(|e| Error::unsupported(format!("passkeys at {page}: {e}")))
}

/// Which one makes room for another from this network: the oldest from there if there
/// are many, or the oldest of all.
pub(crate) fn too_many<T>(
    all: &HashMap<String, T>,
    of: impl Fn(&T) -> (Instant, Network),
    from: Network,
    from_one: usize,
    most: usize,
) -> Option<String> {
    let there = || all.iter().filter(|(_, one)| of(one).1 == from);
    let first = match there().count() >= from_one {
        true => there().min_by_key(|(_, one)| of(one).0),
        false if all.len() >= most => all.iter().min_by_key(|(_, one)| of(one).0),
        false => None,
    };
    first.map(|(id, _)| id.clone())
}

impl Passkeys {
    fn keep(&self, page: &Url, from: Network, open: Open) -> Result<String> {
        let id = random_id()?;
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, one| one.at.elapsed() < LASTS);
        let goes = too_many(&all, |one| (one.at, one.from), from, FROM_ONE, MOST);
        if let Some(goes) = goes {
            all.remove(&goes);
        }
        let one = Asked {
            at: Instant::now(),
            from,
            page: page.clone(),
            open,
        };
        all.insert(id.clone(), one);
        Ok(id)
    }

    /// A question can be answered once, on the page that asked it.
    fn take(&self, id: &str, page: &Url) -> Result<Open> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match all.remove(id) {
            Some(one) if one.at.elapsed() < LASTS && one.page == *page => Ok(one.open),
            _ => Err(Error::refused("this took too long. Try again")),
        }
    }

    /// Asks a browser to make a passkey. Gives the ID of the question, and what
    /// goes into `navigator.credentials.create`.
    ///
    /// The passkey remembers `way`, the ID of the way in, and not the avatar. So
    /// it still works when that is moved to another one.
    pub(crate) fn begin_new(
        &self,
        page: &Url,
        from: Network,
        user: &nbk_core::User,
        way: &str,
        have: &[Kept],
    ) -> Result<(String, Value)> {
        let have = have.iter().map(|one| Ok(key(one)?.cred_id().clone()));
        let have = have.collect::<Result<_>>()?;
        let number = Uuid::parse_str(way);
        let number = number.map_err(|e| Error::broken(format!("the ID of a way in: {e}")))?;
        let (ask, state) = site(page)?
            .start_passkey_registration(number, &user.handle, &user.name, Some(have))
            .map_err(failed)?;
        let mut ask = serde_json::to_value(ask)
            .map_err(|e| Error::broken(format!("a passkey question: {e}")))?;
        // So that nobody has to type a name to sign in.
        if let Some(Value::Object(which)) = ask.pointer_mut("/publicKey/authenticatorSelection") {
            which.insert("residentKey".into(), "required".into());
            which.insert("requireResidentKey".into(), true.into());
        }
        let id = self.keep(
            page,
            from,
            Open::New(user.id.clone(), way.to_owned(), state),
        )?;
        Ok((id, ask))
    }

    /// Checks the new passkey. It has to be for the avatar who was asked. Gives the
    /// ID of the way in as well that it remembers.
    pub(crate) fn finish_new(
        &self,
        page: &Url,
        id: &str,
        user: &UserId,
        answer: &RegisterPublicKeyCredential,
    ) -> Result<(String, Passkey)> {
        match self.take(id, page)? {
            Open::New(asked, way, state) if asked == *user => site(page)?
                .finish_passkey_registration(answer, &state)
                .map(|key| (way, key))
                .map_err(failed),
            _ => Err(Error::refused("this answers another question")),
        }
    }

    /// Asks a browser for any passkey it has for this site.
    pub(crate) fn begin_use(&self, page: &Url, from: Network) -> Result<(String, Value)> {
        let (ask, state) = site(page)?
            .start_discoverable_authentication()
            .map_err(failed)?;
        let ask = serde_json::to_value(ask)
            .map_err(|e| Error::broken(format!("a passkey question: {e}")))?;
        Ok((self.keep(page, from, Open::Use(state))?, ask))
    }

    /// The ID of the way in it says it belongs to. Nothing is checked yet.
    pub(crate) fn whose(&self, page: &Url, answer: &PublicKeyCredential) -> Result<String> {
        let site = site(page)?;
        let (number, _) = site
            .identify_discoverable_authentication(answer)
            .map_err(failed)?;
        Ok(number.simple().to_string())
    }

    /// Checks it against the ones this avatar has. Gives which one it was, brought
    /// up to date.
    pub(crate) fn finish_use(
        &self,
        page: &Url,
        id: &str,
        answer: &PublicKeyCredential,
        have: &[Kept],
    ) -> Result<(usize, Passkey)> {
        let Open::Use(state) = self.take(id, page)? else {
            return Err(Error::refused("this answers another question"));
        };
        let used = crate::door::hex(answer.raw_id.as_ref());
        let at = have.iter().position(|one| one.id == used);
        let at = at.ok_or_else(|| Error::refused("this passkey was removed"))?;
        let mut key = key(&have[at])?;
        let done = site(page)?
            .finish_discoverable_authentication_v2(answer, state, DiscoverableKey::from(&key))
            .map_err(failed)?;
        key.update_credential(&done);
        Ok((at, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    #[test]
    fn a_stranger_pushes_out_no_question_of_others() {
        let passkeys = Passkeys::default();
        let page = Url::parse("http://localhost:4747").unwrap();
        let from = |text: &str| Network::from(text.parse::<IpAddr>().unwrap());
        let ask = |at: &str| passkeys.begin_use(&page, from(at)).unwrap().0;
        let sam = ask("203.0.113.7");
        for _ in 0..=MOST {
            ask("198.51.100.9");
        }
        assert_eq!(passkeys.0.lock().unwrap().len(), FROM_ONE + 1);
        assert!(passkeys.take(&sam, &page).is_ok());
    }
}
