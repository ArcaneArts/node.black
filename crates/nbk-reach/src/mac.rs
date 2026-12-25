//! Signing with a secret that never leaves, for servers that want proof and not the
//! secret itself.

use crate::{How, Place, Secrets};
use hmac::{Hmac, KeyInit, Mac};
use nbk_driver::{Error, Result};
use sha2::Sha256;
use zeroize::Zeroizing;

/// The HMAC-SHA256 of a message. The key is `before` and then the secret that
/// `stand_in` is for. Only for a server that the secret may go to, because it can do
/// with this what it could do with the secret.
pub fn mac_for(
    secrets: &dyn Secrets,
    stand_in: &str,
    host: &str,
    before: &str,
    message: &[u8],
) -> Result<[u8; 32]> {
    // Nothing goes out here, so nobody on the way can read it.
    let place = Place { host, safe: true };
    let secret = secrets.fill(stand_in.as_bytes(), place, How::Plain);
    let secret = secret.map_err(|e| Error::bad_input("password", e.to_string()))?;
    let secret = secret.ok_or_else(|| Error::bad_input("password", "is missing"))?;
    let mut key = Zeroizing::new(before.as_bytes().to_vec());
    key.extend_from_slice(&Zeroizing::new(secret));
    let mac = Hmac::<Sha256>::new_from_slice(&key);
    let mut mac = mac.map_err(|e| Error::broken(e.to_string()))?;
    mac.update(message);
    Ok(mac.finalize().into_bytes().into())
}
