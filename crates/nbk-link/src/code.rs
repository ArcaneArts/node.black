//! What lets a computer in, once.
//!
//! A code is `7K3Q-M2ZD-81VX-R9TA-CW5E`. The first four signs only say which code
//! it is, and everybody on the way may read them. The other sixteen are 80 random
//! bits and never leave either end: both show that they know them, by mixing them
//! into the keys of the connection. So whoever listens learns nothing, whoever
//! stands in between cannot pretend to be either of them, and nobody can try
//! codes without asking the server once for each.

use crate::{Error, Result};
use hkdf::Hkdf;
use sha2::Sha256;
use std::fmt;
use zeroize::Zeroizing;

/// The digits and letters that are hard to mix up. No I, L, O and U.
const SIGNS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const NAME: usize = 4;
const SECRET: usize = 16;

/// A code that lets one computer in.
#[derive(Clone, PartialEq, Eq)]
pub struct Code(Zeroizing<String>);

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Code({}-…)", self.name())
    }
}

impl Code {
    /// A new one that nobody can guess.
    pub fn new() -> Result<Self> {
        let mut random = Zeroizing::new([0_u8; NAME + SECRET]);
        getrandom::fill(random.as_mut()).map_err(|_| Error::Nonsense("no random numbers"))?;
        // 256 is a whole number of times 32, so each sign is as likely as the next.
        let sign = |b: &u8| char::from(SIGNS[usize::from(b % 32)]);
        Ok(Self(Zeroizing::new(random.iter().map(sign).collect())))
    }

    /// Reads what somebody typed: small letters, with or without lines between,
    /// and with an O for a zero.
    pub fn parse(text: &str) -> Option<Self> {
        let sign = |c: char| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let typed = text.chars();
        let typed = typed.filter(|c| !c.is_whitespace() && *c != '-').map(sign);
        let typed = Zeroizing::new(typed.collect::<String>());
        let known = |c: char| u8::try_from(c).is_ok_and(|c| SIGNS.contains(&c));
        let fits = typed.len() == NAME + SECRET && typed.chars().all(known);
        fits.then_some(Self(typed))
    }

    /// Which code it is. This is no secret.
    pub fn name(&self) -> &str {
        &self.0[..NAME]
    }

    /// What both ends mix into their keys.
    pub fn shared(&self) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0; 32]);
        let (name, secret) = self.0.split_at(NAME);
        let long = Hkdf::<Sha256>::new(Some(name.as_bytes()), secret.as_bytes());
        long.expand(b"node.black join 1", out.as_mut())
            .expect("32 bytes are not too many");
        out
    }

    /// The way it is shown and typed.
    pub fn shown(&self) -> Zeroizing<String> {
        let all: Vec<char> = self.0.chars().collect();
        let parts: Vec<String> = all.chunks(4).map(|four| four.iter().collect()).collect();
        Zeroizing::new(parts.join("-"))
    }
}
