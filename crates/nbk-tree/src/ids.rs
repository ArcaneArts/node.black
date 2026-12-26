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
/// made together close together on disk. Two of the same millisecond come in any
/// order. Where that matters, there is [`record_after`].
pub(crate) fn record(now: Time) -> Result<String> {
    let mut time = now.unsigned_abs();
    let mut digits = [0; 9];
    for digit in digits.iter_mut().rev() {
        *digit = (time % 32) as u8;
        time /= 32;
    }
    Ok(letters(&digits) + &letters(&random::<11>()?))
}

/// An ID for a record that sorts after another one, also if no time went by since
/// or a clock was put back.
pub(crate) fn record_after(now: Time, before: Option<&str>) -> Result<String> {
    let digit = |b: u8| LETTERS.iter().position(|letter| *letter == b);
    let time = before.and_then(|id| {
        let digits = id.as_bytes().get(..9)?;
        let add = |time: i64, b: &u8| Some(time * 32 + i64::try_from(digit(*b)?).ok()?);
        digits.iter().try_fold(0, add)
    });
    record(time.map_or(now, |time| now.max(time + 1)))
}

/// A key or code that lets somebody in.
pub(crate) fn key(kind: &str) -> Result<String> {
    Ok(format!("{kind}_{}", letters(&random::<32>()?)))
}

/// An ID for what a person signs in with, like the ones that doors make. A passkey
/// remembers it as a number, so it is one: 16 bytes in hexadecimal.
pub(crate) fn way_in() -> Result<String> {
    let bytes = random::<16>()?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A code for an invitation, short enough to type: `k7qf-93md-xwpt-2hva`. It has
/// 80 bits, which nobody guesses while it lasts.
pub(crate) fn code() -> Result<String> {
    let all = letters(&random::<16>()?);
    let four = |at: usize| &all[at..at + 4];
    Ok([four(0), four(4), four(8), four(12)].join("-"))
}

/// How such a code is kept, however somebody typed it.
pub(crate) fn hash_code(typed: &str) -> String {
    hash(&nbk_core::plain_code(typed))
}

/// How a key is kept, so that whoever reads the storage cannot use it. Nobody
/// can try out every key, so it needs no slow hash.
pub(crate) fn hash(key: &str) -> String {
    let hash = Sha256::digest(key.as_bytes());
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
