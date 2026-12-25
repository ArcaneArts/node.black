//! Pairs of keys that belong to a node. The half that signs stays in here, among
//! the secrets of the node, and nobody ever gets it: not the driver, not an Admin,
//! and no other server, whatever a driver writes to it.

use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der, PublicKeyX509Der};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nbk_core::{Error, Hidden, Result};

/// In front of one, among the secrets. What somebody types never starts with it.
const KEY: char = '\u{3}';

fn wrong(_: impl std::fmt::Debug) -> Error {
    Error::broken("a key that cannot be used")
}

/// Whether a secret is one of these, so that it goes nowhere.
pub(crate) fn is_key(secret: &Hidden) -> bool {
    secret.reveal().starts_with(KEY)
}

fn read(secret: &Hidden) -> Result<KeyPair> {
    let text = secret.reveal().strip_prefix(KEY).ok_or_else(|| wrong(()))?;
    let bytes = zeroize::Zeroizing::new(STANDARD.decode(text).map_err(wrong)?);
    KeyPair::from_pkcs8(&bytes).map_err(wrong)
}

/// A new one.
pub(crate) fn make() -> Result<Hidden> {
    let pair = KeyPair::generate(KeySize::Rsa2048).map_err(wrong)?;
    let der: Pkcs8V1Der<'_> = pair.as_der().map_err(wrong)?;
    Ok(Hidden::new(format!(
        "{KEY}{}",
        STANDARD.encode(der.as_ref())
    )))
}

/// The half that everybody may have.
pub(crate) fn public(secret: &Hidden) -> Result<Vec<u8>> {
    let pair = read(secret)?;
    let der: PublicKeyX509Der<'_> = pair.public_key().as_der().map_err(wrong)?;
    Ok(der.as_ref().to_vec())
}

/// A signature over these bytes.
pub(crate) fn sign(secret: &Hidden, bytes: &[u8]) -> Result<Vec<u8>> {
    let pair = read(secret)?;
    let mut out = vec![0; pair.public_modulus_len()];
    pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), bytes, &mut out)
        .map_err(wrong)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    #[test]
    fn what_it_signs_can_be_checked_with_the_other_half() {
        let secret = make().unwrap();
        assert!(is_key(&secret) && !is_key(&Hidden::new("a password")));
        let public = public(&secret).unwrap();
        let signed = sign(&secret, b"a letter").unwrap();
        let key = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, &public);
        assert!(key.verify(b"a letter", &signed).is_ok());
        assert!(key.verify(b"another", &signed).is_err());
        assert!(sign(&Hidden::new("a password"), b"x").is_err());
    }
}
