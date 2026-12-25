//! The signature of a domain on what it sends (DKIM). The key stays with the core,
//! which only gives the signature.

use mail_auth::common::crypto::{Algorithm, Sha256, SigningKey};
use mail_auth::common::headers::{HeaderWriter, Writable};
use mail_auth::dkim::DkimSigner;
use nbk_driver::{Cx, Error, Result};
use std::sync::{Mutex, PoisonError};

/// The name of the key among the secrets of the domain.
const KEY: &str = "dkim";
/// What nobody may change on the way, or add. A header that is not there is signed
/// as missing.
const HEADERS: [&str; 12] = [
    "From",
    "To",
    "Cc",
    "Subject",
    "Date",
    "Message-ID",
    "In-Reply-To",
    "References",
    "Reply-To",
    "MIME-Version",
    "Content-Type",
    "Content-Transfer-Encoding",
];

/// Writes down what has to be signed, because whoever has the key takes a moment.
#[derive(Default)]
struct Later(Mutex<Vec<u8>>);

impl SigningKey for &Later {
    type Hasher = Sha256;

    fn sign(&self, input: impl Writable) -> mail_auth::Result<Vec<u8>> {
        let mut what = Vec::new();
        input.write(&mut what);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = what;
        Ok(Vec::new())
    }

    fn algorithm(&self) -> Algorithm {
        Algorithm::RsaSha256
    }
}

/// Puts the signature on top of a message. `keys` is the node that has the key.
pub(crate) async fn sign(keys: &Cx, domain: &str, selector: &str, raw: Vec<u8>) -> Result<Vec<u8>> {
    let wrong = |e: mail_auth::Error| Error::broken(format!("a mail cannot be signed: {e}"));
    let later = Later::default();
    let signer = DkimSigner::from_key(&later)
        .domain(domain)
        .selector(selector)
        .headers(HEADERS);
    let mut signature = signer.sign(&raw).map_err(wrong)?;
    let what = later.0.into_inner().unwrap_or_else(PoisonError::into_inner);
    signature.b = keys.sign(KEY, &what).await?;
    Ok([signature.to_header().as_bytes(), &raw].concat())
}
