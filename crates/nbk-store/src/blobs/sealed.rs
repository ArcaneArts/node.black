//! How a blob is sealed, so that whoever has the disk and not the key learns
//! nothing but how long it is.
//!
//! Nothing here is our own cryptography. The contents are sealed with
//! XChaCha20-Poly1305 in pieces, the way STREAM does it
//! (<https://eprint.iacr.org/2015/189>): each piece has its number in its nonce,
//! and the last one says that it is the last. So a piece that was changed, moved,
//! left out or taken from another blob does not open. The hash of a blob would
//! say whether somebody has a file that is known elsewhere, so the name of the
//! file is the hash wrapped with AES-KW (RFC 3394). That gives the same name every
//! time, and the hash again to whoever has the key.
//!
//! ```text
//! "nbkblob1" | 16 random bytes | piece | piece | … | the hash, sealed
//! ```

use super::Hash;
use crate::disk::{NewFile, OnDisk};
use crate::{Error, Key, Result};
use aes_kw::KwAes256;
use chacha20poly1305::aead::{AeadInOut, Generate};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use std::io::{self, ErrorKind, Read, SeekFrom};

/// In front of every sealed blob.
const MAGIC: &[u8; 8] = b"nbkblob1";
/// Random, and in every nonce of one file.
const RANDOM: usize = 16;
/// So much is sealed at once. Reading from the middle opens one of these too
/// much at most.
pub(super) const PIECE: usize = 64 * 1024;
/// What sealing adds to a piece.
const TAG: usize = 16;
const HEAD: u64 = (MAGIC.len() + RANDOM) as u64;
const TAIL: u64 = (32 + TAG) as u64;
/// Letters in the name of a sealed blob: 40 bytes.
pub(super) const NAME: usize = 80;

/// The keys for blobs.
#[derive(Clone)]
pub(crate) struct Seals {
    contents: XChaCha20Poly1305,
    names: KwAes256,
}

/// What a part of the file is, as it goes in the nonce.
#[derive(Clone, Copy)]
enum What {
    Piece = 0,
    LastPiece = 1,
    Hash = 2,
}

fn nonce(random: &[u8; RANDOM], what: What, number: u64) -> XNonce {
    let mut nonce = [0; 24];
    nonce[..RANDOM].copy_from_slice(random);
    // No file has 2^56 pieces.
    nonce[RANDOM..].copy_from_slice(&number.to_be_bytes());
    nonce[RANDOM] = what as u8;
    nonce.into()
}

impl Seals {
    pub fn new(key: &Key) -> Self {
        let contents = key.derive("node.black blobs: contents", b"");
        let names = key.derive("node.black blobs: names", b"");
        Self {
            contents: XChaCha20Poly1305::new((&*contents).into()),
            names: KwAes256::new((&*names).into()),
        }
    }

    /// What the file of a blob is called.
    pub fn name(&self, hash: Hash) -> String {
        let mut wrapped = [0; NAME / 2];
        let done = self.names.wrap_key(&hash.bytes(), &mut wrapped);
        // It only refuses other lengths than these.
        debug_assert!(done.is_ok());
        wrapped.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Which blob is in a file with this name. Nothing if it is no name that this
    /// key made.
    pub fn hash(&self, name: &str) -> Option<Hash> {
        let digit = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        if name.len() != NAME {
            return None;
        }
        let mut wrapped = [0; NAME / 2];
        for (byte, two) in wrapped.iter_mut().zip(name.as_bytes().chunks(2)) {
            *byte = digit(two[0])? * 16 + digit(two[1])?;
        }
        let mut hash = [0; 32];
        self.names.unwrap_key(&wrapped, &mut hash).ok()?;
        Some(Hash::from_bytes(hash))
    }

    /// Opens the file of a blob, to read it from the start.
    #[cfg(test)]
    pub fn open(&self, file: Box<dyn OnDisk>, hash: Hash) -> Result<impl Read + use<>> {
        self.open_from(file, hash, 0)
    }

    /// Opens the file of a blob, to read it from somewhere in the middle.
    #[cfg(test)]
    pub fn open_from(
        &self,
        file: Box<dyn OnDisk>,
        hash: Hash,
        from: u64,
    ) -> Result<impl Read + use<>> {
        let about = |e: io::Error| Error::io(std::path::Path::new(""), &e);
        Opened::new(self, file, hash, from, about)
    }

    fn seal(&self, nonce: &XNonce, bytes: &mut Vec<u8>) -> io::Result<()> {
        let sealed = self.contents.encrypt_in_place(nonce, b"", bytes);
        sealed.map_err(|e| io::Error::other(format!("it cannot be sealed: {e}")))
    }
}

/// How many bytes are in a blob whose file is this long, if one can be.
pub(super) fn size(file: u64) -> Option<u64> {
    let sealed = file.checked_sub(HEAD + TAIL)?;
    let (whole, rest) = (sealed / (PIECE + TAG) as u64, sealed % (PIECE + TAG) as u64);
    let rest = match rest {
        0 if whole > 0 => 0,
        // Only the one piece of an empty blob has nothing in it.
        rest if rest > TAG as u64 || (rest == TAG as u64 && whole == 0) => rest - TAG as u64,
        _ => return None,
    };
    Some(whole * PIECE as u64 + rest)
}

/// Writes one sealed blob.
pub(super) struct Sealing {
    seals: Seals,
    to: Box<dyn NewFile>,
    random: [u8; RANDOM],
    number: u64,
    /// What was not written yet. Never empty once there was anything, because the
    /// last piece has to be known when it is sealed.
    piece: Vec<u8>,
}

impl Sealing {
    pub fn begin(seals: Seals, mut to: Box<dyn NewFile>) -> io::Result<Self> {
        let random = <[u8; RANDOM]>::try_generate();
        let random =
            random.map_err(|e| io::Error::other(format!("there are no random numbers: {e}")))?;
        to.write_all(&[&MAGIC[..], &random].concat())?;
        Ok(Self {
            seals,
            to,
            random,
            number: 0,
            piece: Vec::with_capacity(PIECE + TAG),
        })
    }

    pub fn write(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            if self.piece.len() == PIECE {
                self.close(What::Piece)?;
            }
            let (now, later) = bytes.split_at(bytes.len().min(PIECE - self.piece.len()));
            self.piece.extend_from_slice(now);
            bytes = later;
        }
        Ok(())
    }

    /// Writes the last piece and the hash of all of them. Gives the file back, which
    /// is not flushed yet.
    pub fn finish(mut self, hash: Hash) -> io::Result<Box<dyn NewFile>> {
        self.close(What::LastPiece)?;
        self.piece.extend_from_slice(&hash.bytes());
        self.close(What::Hash)?;
        Ok(self.to)
    }

    fn close(&mut self, what: What) -> io::Result<()> {
        let nonce = nonce(&self.random, what, self.number);
        self.seals.seal(&nonce, &mut self.piece)?;
        self.to.write_all(&self.piece)?;
        self.piece.clear();
        self.number += 1;
        Ok(())
    }
}

/// Reads one sealed blob. Unlike the hash of the whole, every piece can be
/// checked by itself, so damage is noticed wherever somebody starts to read.
pub(super) struct Opened {
    seals: Seals,
    hash: Hash,
    file: Box<dyn OnDisk>,
    random: [u8; RANDOM],
    /// How many pieces there are, which one comes next, and how long the last one
    /// is on disk.
    pieces: u64,
    next: u64,
    last: usize,
    /// The one that is being read, and how far.
    piece: Vec<u8>,
    at: usize,
}

impl Opened {
    /// Opens a blob to read it from there on. `about` puts the name of the file in
    /// what went wrong.
    pub fn new(
        seals: &Seals,
        mut file: Box<dyn OnDisk>,
        hash: Hash,
        from: u64,
        about: impl Fn(io::Error) -> Error,
    ) -> Result<Self> {
        let long = file.seek(SeekFrom::End(0)).map_err(&about)?;
        let bytes = size(long).ok_or_else(|| about(damaged(hash)))?;
        let mut head = [0; HEAD as usize];
        file.seek(SeekFrom::Start(0)).map_err(&about)?;
        file.read_exact(&mut head).map_err(&about)?;
        let (magic, random) = head.split_at(MAGIC.len());
        if magic != MAGIC {
            return Err(about(damaged(hash)));
        }
        let pieces = bytes.div_ceil(PIECE as u64).max(1);
        let last = (bytes - (pieces - 1) * PIECE as u64) as usize + TAG;
        let mut opened = Self {
            seals: seals.clone(),
            hash,
            file,
            random: random.try_into().unwrap_or_default(),
            pieces,
            next: 0,
            last,
            piece: Vec::with_capacity(PIECE + TAG),
            at: 0,
        };
        // First whether this is the right blob at all.
        opened.seek(long - TAIL).map_err(&about)?;
        opened
            .open(What::Hash, opened.pieces, TAIL as usize)
            .map_err(&about)?;
        if opened.piece != hash.bytes() {
            return Err(about(damaged(hash)));
        }
        opened.piece.clear();

        let from = from.min(bytes);
        let first = (from / PIECE as u64).min(pieces - 1);
        opened.next = first;
        let place = HEAD + first * (PIECE + TAG) as u64;
        opened.seek(place).map_err(&about)?;
        opened.more().map_err(&about)?;
        opened.at = (from - first * PIECE as u64) as usize;
        Ok(opened)
    }

    fn seek(&mut self, to: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(to)).map(drop)
    }

    /// Opens the next piece.
    fn more(&mut self) -> io::Result<()> {
        let (what, long) = match self.next + 1 == self.pieces {
            true => (What::LastPiece, self.last),
            false => (What::Piece, PIECE + TAG),
        };
        self.open(what, self.next, long)?;
        self.next += 1;
        self.at = 0;
        Ok(())
    }

    fn open(&mut self, what: What, number: u64, long: usize) -> io::Result<()> {
        self.piece.resize(long, 0);
        let read = self.file.read_exact(&mut self.piece);
        read.map_err(|e| match e.kind() {
            ErrorKind::UnexpectedEof => damaged(self.hash),
            _ => e,
        })?;
        let nonce = nonce(&self.random, what, number);
        let opened = self
            .seals
            .contents
            .decrypt_in_place(&nonce, b"", &mut self.piece);
        opened.map_err(|_| {
            self.piece.clear();
            damaged(self.hash)
        })
    }
}

fn damaged(hash: Hash) -> io::Error {
    let why = format!("blob {hash} is damaged, or was sealed with another key");
    io::Error::new(ErrorKind::InvalidData, why)
}

impl Read for Opened {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at == self.piece.len() && self.next < self.pieces && !into.is_empty() {
            self.more()?;
        }
        let read = into.len().min(self.piece.len() - self.at);
        into[..read].copy_from_slice(&self.piece[self.at..][..read]);
        self.at += read;
        Ok(read)
    }
}
