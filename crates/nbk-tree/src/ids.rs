//! New IDs, keys, and how keys are kept.

use nbk_core::{Error, Result, Time};
use sha2::{Digest, Sha256};

/// Digits and letters, without the ones people mix up.
const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    let wrong = |_| Error::broken("the system gives no random numbers");
    getrandom::fill(&mut bytes).map_err(wrong)?;
    Ok(bytes)
}

fn letters(bytes: &[u8]) -> String {
    let letter = |b: &u8| char::from(LETTERS[usize::from(b % 32)]);
    bytes.iter().map(letter).collect()
}

/// An ID for a node. Nobody can guess one.
pub(crate) fn node() -> Result<String> {
    // Starts with a letter, so that no program takes it for a number.
    Ok(format!("n{}", letters(&random::<15>()?)))
}

/// An ID for a record. Later ones sort after earlier ones, which keeps what was
/// made together close together on disk.
pub(crate) fn record(now: Time) -> Result<String> {
    let mut time = now.unsigned_abs();
    let mut digits = [0; 9];
    for digit in digits.iter_mut().rev() {
        *digit = (time % 32) as u8;
        time /= 32;
    }
    Ok(letters(&digits) + &letters(&random::<11>()?))
}

/// A key or code that lets somebody in.
pub(crate) fn key(kind: &str) -> Result<String> {
    Ok(format!("{kind}_{}", letters(&random::<32>()?)))
}

/// How a key is kept, so that whoever reads the storage cannot use it. Nobody
/// can try out every key, so it needs no slow hash.
pub(crate) fn hash(key: &str) -> String {
    let hash = Sha256::digest(key.as_bytes());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
