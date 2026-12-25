//! How pieces are named and sealed.
//!
//! Nothing here is our own cryptography. Pieces are sealed with
//! XChaCha20-Poly1305 and a new random nonce each time, and named with
//! HMAC-SHA256. The name is part of what is checked, so nobody can put one piece
//! in the place of another.

use crate::{Error, Result};
use chacha20poly1305::aead::{Aead, Generate, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use hmac::{Hmac, Mac};
use nbk_store::Key;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::Sha256;
use std::fmt;
use std::io::Read;
use zeroize::Zeroizing;

const NONCE: usize = 24;
/// A piece is never longer than this when it is opened, whatever it says.
const LONGEST: usize = 4 << 20;

/// What a piece is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// A part of a file.
    Part = 1,
    /// Names of other pieces, one after the other.
    Names = 2,
    /// A whole blob.
    Blob = 3,
    /// Which pieces a long blob is made of.
    LongBlob = 4,
}

impl Kind {
    pub fn from_number(number: u8) -> Option<Self> {
        let all = [Self::Part, Self::Names, Self::Blob, Self::LongBlob];
        all.into_iter().find(|kind| *kind as u8 == number)
    }
}

/// What a piece is called: made from what is in it, and only with the key. So the
/// same piece has one name, and a name says nothing to others.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Name(pub [u8; 32]);

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

impl fmt::Debug for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl Serialize for Name {
    fn serialize<S: Serializer>(&self, to: S) -> std::result::Result<S::Ok, S::Error> {
        to.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: Deserializer<'de>>(from: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let bytes = unhex(&text).and_then(|bytes| bytes.try_into().ok());
        let wrong = || serde::de::Error::custom("not the name of a piece");
        bytes.map(Self).ok_or_else(wrong)
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    let two = |i: usize| u8::from_str_radix(text.get(i..i + 2)?, 16).ok();
    (0..text.len()).step_by(2).map(two).collect()
}

/// The two keys of one backup.
pub(crate) struct Seals {
    names: Zeroizing<[u8; 32]>,
    cipher: XChaCha20Poly1305,
}

impl Seals {
    /// `backup` is the ID of the backup, so no two ever share a key.
    pub fn new(key: &Key, backup: &[u8]) -> Self {
        let contents = key.derive("node.black backup: contents", backup);
        Self {
            names: key.derive("node.black backup: names", backup),
            cipher: XChaCha20Poly1305::new((&*contents).into()),
        }
    }

    /// The name of a piece with this in it. For a blob that is its SHA-256, so it
    /// can be looked for without reading it.
    pub fn name(&self, kind: Kind, of: &[u8]) -> Name {
        // A long one and a short one are looked for the same way.
        let kind = if kind == Kind::LongBlob {
            Kind::Blob
        } else {
            kind
        };
        let mac = Hmac::<Sha256>::new_from_slice(&self.names[..]);
        let mut mac = mac.unwrap_or_else(|_| unreachable!("a key of any length will do"));
        mac.update(&[kind as u8]);
        mac.update(of);
        Name(mac.finalize().into_bytes().into())
    }

    /// Seals something. `about` is what it belongs to, and has to be the same when
    /// it is opened.
    pub fn seal(&self, about: &[u8], bytes: &[u8]) -> Result<Vec<u8>> {
        let wrong = |e: &dyn fmt::Display| Error::Refused(format!("it cannot be sealed: {e}"));
        let nonce = XNonce::try_generate().map_err(|e| wrong(&e))?;
        let packed = pack(bytes);
        let payload = Payload {
            msg: &packed,
            aad: about,
        };
        let sealed = self
            .cipher
            .encrypt(&nonce, payload)
            .map_err(|e| wrong(&e))?;
        Ok([&nonce[..], &sealed[..]].concat())
    }

    /// Opens what was sealed, or nothing if a single bit of it is different.
    pub fn open(&self, about: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        let (nonce, sealed) = sealed.split_at_checked(NONCE)?;
        let payload = Payload {
            msg: sealed,
            aad: about,
        };
        let nonce = XNonce::try_from(nonce).ok()?;
        unpack(&self.cipher.decrypt(&nonce, payload).ok()?)
    }
}

/// What a sealed piece belongs to.
pub(crate) fn about(name: Name, kind: Kind) -> Vec<u8> {
    [&name.0[..], &[kind as u8]].concat()
}

/// Makes it smaller if that is worth it, which it is for databases and text.
fn pack(bytes: &[u8]) -> Vec<u8> {
    let squeeze = |bytes: &[u8]| {
        let mut out = vec![1];
        let read = DeflateEncoder::new(bytes, Compression::fast()).read_to_end(&mut out);
        read.map(|_| out).unwrap_or_default()
    };
    let worth_it = |small: &[u8], of: &[u8]| small.len() < of.len() - of.len() / 10;
    // A picture does not get smaller, and trying takes longer than sealing it.
    let start = &bytes[..bytes.len().min(16 << 10)];
    if worth_it(&squeeze(start), start) {
        let small = squeeze(bytes);
        if worth_it(&small, bytes) {
            return small;
        }
    }
    [&[0], bytes].concat()
}

fn unpack(packed: &[u8]) -> Option<Vec<u8>> {
    let (how, bytes) = packed.split_first()?;
    match how {
        0 => Some(bytes.to_vec()),
        1 => {
            let mut out = Vec::new();
            let mut from = DeflateDecoder::new(bytes).take(LONGEST as u64 + 1);
            from.read_to_end(&mut out).ok()?;
            (out.len() <= LONGEST).then_some(out)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seals() -> Seals {
        let folder = tempfile::tempdir().unwrap();
        let key = Key::read_or_make(&folder.path().join("key")).unwrap();
        Seals::new(&key, b"one")
    }

    #[test]
    fn what_was_sealed_opens_only_whole_and_where_it_belongs() {
        let seals = seals();
        let mut noise = vec![0; 5000];
        getrandom::fill(&mut noise).unwrap();
        for bytes in [&b""[..], b"x", &b"the same again ".repeat(900), &noise] {
            let sealed = seals.seal(b"here", bytes).unwrap();
            assert_eq!(seals.open(b"here", &sealed).as_deref(), Some(bytes));
            assert_eq!(seals.open(b"there", &sealed), None);
            for at in [0, NONCE, sealed.len() / 2, sealed.len() - 1] {
                let mut other = sealed.clone();
                other[at] ^= 1;
                assert_eq!(seals.open(b"here", &other), None);
                assert_eq!(seals.open(b"here", &sealed[..at]), None);
            }
        }
        let text = b"the same again ".repeat(900);
        assert!(seals.seal(b"", &text).unwrap().len() < 1000);
        assert_ne!(
            seals.seal(b"", b"x"),
            seals.seal(b"", b"x"),
            "new each time"
        );
    }

    #[test]
    fn a_name_depends_on_the_key_and_on_what_it_is() {
        let (one, other) = (seals(), seals());
        let name = one.name(Kind::Part, b"x");
        assert_eq!(name, one.name(Kind::Part, b"x"));
        assert_ne!(name, one.name(Kind::Names, b"x"));
        assert_ne!(name, one.name(Kind::Part, b"y"));
        assert_ne!(name, other.name(Kind::Part, b"x"));
        let text = serde_json::to_string(&name).unwrap();
        assert_eq!(serde_json::from_str::<Name>(&text).unwrap(), name);
    }
}
