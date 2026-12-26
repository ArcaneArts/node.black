//! Who somebody is.

use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::Zeroizing;

/// How long a key is, in bytes.
const LONG: usize = 32;

/// The part of a key that everybody may know. This is who a computer or a server
/// is. Names can be the same, and this cannot.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Public([u8; LONG]);

/// Both parts of a key. Whoever has it is who it says.
#[derive(Clone)]
pub struct Pair {
    secret: Zeroizing<[u8; LONG]>,
    public: Public,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<[u8; LONG]> {
    let digits = text.trim().as_bytes();
    if digits.len() != LONG * 2 {
        return None;
    }
    let digit = |b: u8| char::from(b).to_digit(16);
    let mut out = [0; LONG];
    for (byte, two) in out.iter_mut().zip(digits.chunks(2)) {
        *byte = (digit(two[0])? * 16 + digit(two[1])?) as u8;
    }
    Some(out)
}

impl Public {
    pub(crate) fn read(bytes: &[u8]) -> Result<Self> {
        let key = bytes.try_into().map_err(|_| Error::Stranger)?;
        Ok(Self(key))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// Reads what [`Display`](fmt::Display) wrote.
    pub fn parse(text: &str) -> Option<Self> {
        unhex(text).map(Self)
    }

    /// Something short that two people can compare: on the screen of the
    /// computer, and on its page.
    pub fn short(&self) -> String {
        let all = Sha256::digest(self.0);
        let four = |at: usize| hex(&all[at..at + 2]);
        [0, 2, 4, 6].map(four).join("-")
    }
}

impl fmt::Display for Public {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

impl fmt::Debug for Public {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Public({})", self.short())
    }
}

impl fmt::Debug for Pair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the other half.
        write!(f, "Pair({})", self.public.short())
    }
}

impl Pair {
    /// A new one.
    pub fn new() -> Result<Self> {
        let made = crate::shake::builder(crate::shake::BACK)?.generate_keypair();
        let made = made.map_err(|_| Error::Nonsense("no random numbers"))?;
        let private = Zeroizing::new(made.private);
        let secret = <[u8; LONG]>::try_from(private.as_slice());
        Ok(Self {
            secret: Zeroizing::new(secret.map_err(|_| Error::Stranger)?),
            public: Public::read(&made.public)?,
        })
    }

    /// The part everybody may know.
    pub fn public(&self) -> Public {
        self.public
    }

    pub(crate) fn secret(&self) -> &[u8] {
        self.secret.as_slice()
    }

    /// Both halves as a text, for a file or a safe that only its owner reads.
    pub fn write(&self) -> Zeroizing<String> {
        let secret = Zeroizing::new(hex(self.secret.as_slice()));
        Zeroizing::new(format!("{} {}", &*secret, self.public))
    }

    /// Reads that again.
    pub fn read(text: &str) -> Option<Self> {
        let (secret, public) = text.trim().split_once(' ')?;
        Some(Self {
            secret: Zeroizing::new(unhex(secret)?),
            public: Public::parse(public)?,
        })
    }
}
