//! Passkeys. The checking is done by `webauthn-rs`. This remembers what was
//! asked until the answer comes, and finds the account a passkey belongs to.

use crate::door::random_id;
use nbk_core::{Error, NodeId, Result, UserId};
use serde::{Deserialize, Serialize};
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

/// A passkey as we keep it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Kept {
    /// What its owner calls it.
    pub(crate) name: String,
    /// When it was added.
    pub(crate) made: nbk_core::Time,
    /// The public half.
    pub(crate) key: Passkey,
}

impl Kept {
    /// Its ID, as text.
    pub(crate) fn id(&self) -> String {
        crate::door::hex(self.key.cred_id().as_ref())
    }
}

/// A question that was asked.
enum Open {
    /// To make a passkey for this user.
    New(UserId, PasskeyRegistration),
    /// To use one, whoever it belongs to.
    Use(DiscoverableAuthentication),
}

/// Questions that wait for their answer.
#[derive(Default)]
pub(crate) struct Passkeys(Mutex<HashMap<String, (Instant, Url, Open)>>);

fn failed(e: WebauthnError) -> Error {
    Error::refused(format!("this passkey did not work: {e}"))
}

/// A passkey belongs to the name of a site, so an address made of numbers
/// cannot have any.
fn site(page: &Url) -> Result<Webauthn> {
    let name = page.domain();
    let name = name.ok_or_else(|| Error::unsupported("passkeys without a name for this server"))?;
    let site = WebauthnBuilder::new(name, page).and_then(|site| site.rp_name("node.black").build());
    site.map_err(|e| Error::unsupported(format!("passkeys at {page}: {e}")))
}

impl Passkeys {
    fn keep(&self, page: &Url, open: Open) -> Result<String> {
        let id = random_id()?;
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, (since, ..)| since.elapsed() < LASTS);
        if all.len() >= MOST {
            let oldest = all.iter().min_by_key(|(_, (since, ..))| *since);
            if let Some(oldest) = oldest.map(|(id, _)| id.clone()) {
                all.remove(&oldest);
            }
        }
        all.insert(id.clone(), (Instant::now(), page.clone(), open));
        Ok(id)
    }

    /// A question can be answered once, on the page that asked it.
    fn take(&self, id: &str, page: &Url) -> Result<Open> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match all.remove(id) {
            Some((since, asked, open)) if since.elapsed() < LASTS && asked == *page => Ok(open),
            _ => Err(Error::refused("this took too long. Try again")),
        }
    }

    /// Asks a browser to make a passkey. Gives the ID of the question, and what
    /// goes into `navigator.credentials.create`.
    pub(crate) fn begin_new(
        &self,
        page: &Url,
        user: &nbk_core::User,
        have: &[Kept],
    ) -> Result<(String, Value)> {
        let have = have.iter().map(|one| one.key.cred_id().clone()).collect();
        let (ask, state) = site(page)?
            .start_passkey_registration(number(&user.id)?, &user.handle, &user.name, Some(have))
            .map_err(failed)?;
        let mut ask = serde_json::to_value(ask)
            .map_err(|e| Error::broken(format!("a passkey question: {e}")))?;
        // So that nobody has to type a name to sign in.
        if let Some(Value::Object(which)) = ask.pointer_mut("/publicKey/authenticatorSelection") {
            which.insert("residentKey".into(), "required".into());
            which.insert("requireResidentKey".into(), true.into());
        }
        let id = self.keep(page, Open::New(user.id.clone(), state))?;
        Ok((id, ask))
    }

    /// Checks the new passkey. It has to be for the user who was asked.
    pub(crate) fn finish_new(
        &self,
        page: &Url,
        id: &str,
        user: &UserId,
        answer: &RegisterPublicKeyCredential,
    ) -> Result<Passkey> {
        match self.take(id, page)? {
            Open::New(asked, state) if asked == *user => site(page)?
                .finish_passkey_registration(answer, &state)
                .map_err(failed),
            _ => Err(Error::refused("this answers another question")),
        }
    }

    /// Asks a browser for any passkey it has for this site.
    pub(crate) fn begin_use(&self, page: &Url) -> Result<(String, Value)> {
        let (ask, state) = site(page)?
            .start_discoverable_authentication()
            .map_err(failed)?;
        let ask = serde_json::to_value(ask)
            .map_err(|e| Error::broken(format!("a passkey question: {e}")))?;
        Ok((self.keep(page, Open::Use(state))?, ask))
    }

    /// Whose passkey it says it is. Nothing is checked yet.
    pub(crate) fn whose(&self, page: &Url, answer: &PublicKeyCredential) -> Result<UserId> {
        let site = site(page)?;
        let (number, _) = site
            .identify_discoverable_authentication(answer)
            .map_err(failed)?;
        user(number)
    }

    /// Checks it against the ones this user has. Gives which one it was, brought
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
        let used: &[u8] = answer.raw_id.as_ref();
        let mut all = have.iter().enumerate();
        let found = all.find(|(_, one)| {
            let id: &[u8] = one.key.cred_id().as_ref();
            id == used
        });
        let (at, kept) = found.ok_or_else(|| Error::refused("this passkey was removed"))?;
        let done = site(page)?
            .finish_discoverable_authentication_v2(answer, state, DiscoverableKey::from(&kept.key))
            .map_err(failed)?;
        let mut key = kept.key.clone();
        key.update_credential(&done);
        Ok((at, key))
    }
}

/// The letters an ID is made of. A number holds 24 of them.
const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789-_";

/// A passkey remembers whose it is as a number of 128 bits. An ID fits in one,
/// and so nobody has to keep a list of which number is whose.
fn number(user: &UserId) -> Result<Uuid> {
    let base = LETTERS.len() as u128 + 1;
    let mut out = 0_u128;
    for letter in user.as_str().bytes().rev() {
        let digit = LETTERS.iter().position(|l| *l == letter);
        let next = digit.and_then(|digit| {
            let more = out.checked_mul(base)?;
            more.checked_add(digit as u128 + 1)
        });
        out = next.ok_or_else(|| Error::unsupported("passkeys for a user with such a long ID"))?;
    }
    Ok(Uuid::from_u128(out))
}

fn user(number: Uuid) -> Result<UserId> {
    let base = LETTERS.len() as u128 + 1;
    let (mut rest, mut out) = (number.as_u128(), String::new());
    while rest > 0 {
        let digit = (rest % base) as usize;
        let letter = digit.checked_sub(1).and_then(|at| LETTERS.get(at));
        let letter = letter.ok_or_else(|| Error::refused("this passkey is not from here"))?;
        out.push(char::from(*letter));
        rest /= base;
    }
    let id: Result<NodeId> = out.parse();
    id.map_err(|_| Error::refused("this passkey is not from here"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_fits_in_a_number_and_comes_back() {
        for id in ["a", "k29x", "-_-", "aaaa", "zzzzzzzzzzzzzzzzzzzzzzzz", "0"] {
            let id: UserId = id.parse().unwrap();
            assert_eq!(user(number(&id).unwrap()).unwrap(), id);
        }
        assert_ne!(
            number(&"a".parse().unwrap()).unwrap(),
            number(&"aa".parse().unwrap()).unwrap()
        );
        let long: UserId = "z".repeat(40).parse().unwrap();
        assert!(number(&long).is_err());
        assert!(user(Uuid::nil()).is_err());
        assert!(user(Uuid::from_u128(39)).is_err());
    }
}
