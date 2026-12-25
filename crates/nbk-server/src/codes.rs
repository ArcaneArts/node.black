//! Codes that people write down or type: the ones to keep for a bad day, and the
//! short ones beside a picture to scan.
//!
//! Without the letters people mix up, and it does not matter how somebody writes
//! them. Nobody can guess one, so they need no slow hash and no long waits.

use crate::door::hex;
use crate::guard::fill;
use nbk_core::Result;
use sha2::{Digest, Sha256};

const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// How many somebody gets to keep.
const MANY: usize = 10;
/// How many letters one of those has. 80 bits, because they are kept for years.
const LONG: usize = 16;
/// The ones that are over in minutes.
const SHORT: usize = 8;

fn letters(count: usize) -> Result<String> {
    let mut random = vec![0; count];
    fill(&mut random)?;
    let mut out = String::new();
    for (at, byte) in random.iter().enumerate() {
        if at > 0 && at % 4 == 0 {
            out.push('-');
        }
        out.push(char::from(LETTERS[usize::from(byte % 32)]));
    }
    Ok(out)
}

/// The codes somebody keeps, and what we keep of them.
pub(crate) fn to_keep() -> Result<(Vec<String>, Vec<String>)> {
    let codes = (0..MANY).map(|_| letters(LONG));
    let codes: Vec<String> = codes.collect::<Result<_>>()?;
    let hashes = codes.iter().map(|code| hash(code)).collect();
    Ok((codes, hashes))
}

/// One for a few minutes: `K7QF-93MD`.
pub(crate) fn short() -> Result<String> {
    letters(SHORT)
}

/// A code as we compare it, however somebody typed it.
pub(crate) fn plain(typed: &str) -> String {
    let letters = typed.chars().filter(|c| c.is_ascii_alphanumeric());
    let same = letters.map(|c| match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    });
    same.collect()
}

/// What is kept of a code. For whoever gives the people of a demo theirs.
pub fn hash(code: &str) -> String {
    hex(&Sha256::digest(plain(code)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_does_not_matter_how_a_code_is_typed() {
        let (codes, hashes) = to_keep().unwrap();
        assert_eq!((codes.len(), hashes.len()), (MANY, MANY));
        for (code, kept) in codes.iter().zip(&hashes) {
            assert_eq!(code.len(), 19, "{code}");
            assert_eq!(hash(&code.to_lowercase().replace('-', " ")), *kept);
        }
        assert_eq!(hash("l0ok-iT"), hash("1OOK1T"));
        assert_ne!(hash("AAAA"), hash("AAAB"));
        assert_eq!(short().unwrap().len(), 9);
        assert_ne!(short().unwrap(), short().unwrap());
    }
}
