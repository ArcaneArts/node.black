//! Secrets of jobs, encrypted with a key that is kept with the other secrets of the
//! organization and not in the same file.

use crate::{Inner, Result, wrong};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::collections::BTreeMap;

const NONCE: usize = 24;

/// The key.
pub(crate) struct Key(XChaCha20Poly1305);

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(wrong)?;
    Ok(bytes)
}

impl Inner {
    async fn seal_key(&self) -> Result<&Key> {
        let make = || async {
            let new = random::<32>()?;
            let new: String = new.iter().map(|b| format!("{b:02x}")).collect();
            let kept = self.tree().own_key("jobs", move || new).await?;
            let text = kept.reveal();
            let byte = |at: usize| u8::from_str_radix(text.get(at..at + 2).unwrap_or(""), 16);
            let bytes = (0..64).step_by(2).map(byte).collect::<Result<Vec<u8>, _>>();
            let bytes = bytes.map_err(wrong)?;
            let key = XChaCha20Poly1305::new_from_slice(&bytes).map_err(wrong)?;
            Ok::<_, nbk_core::Error>(Key(key))
        };
        self.key.get_or_try_init(make).await
    }

    /// Encrypts the secrets of a job. They only open for that same job.
    pub async fn seal(&self, job: &str, all: &BTreeMap<String, String>) -> Result<Option<Vec<u8>>> {
        if all.is_empty() {
            return Ok(None);
        }
        let nonce = random::<NONCE>()?;
        let msg = serde_json::to_vec(all).map_err(wrong)?;
        let aad = job.as_bytes();
        let sealed = self
            .seal_key()
            .await?
            .0
            .encrypt(&XNonce::from(nonce), Payload { msg: &msg, aad });
        Ok(Some([&nonce[..], &sealed.map_err(wrong)?].concat()))
    }

    /// Reads them again.
    pub async fn unseal(&self, job: &str) -> Result<BTreeMap<String, String>> {
        let Some(sealed) = self.store.secrets(job)? else {
            return Ok(BTreeMap::new());
        };
        let (nonce, msg) = sealed
            .split_at_checked(NONCE)
            .ok_or_else(|| wrong("a secret that is too short"))?;
        let nonce = <[u8; NONCE]>::try_from(nonce).map_err(wrong)?;
        let aad = job.as_bytes();
        let open = self
            .seal_key()
            .await?
            .0
            .decrypt(&XNonce::from(nonce), Payload { msg, aad });
        serde_json::from_slice(&open.map_err(wrong)?).map_err(wrong)
    }
}
