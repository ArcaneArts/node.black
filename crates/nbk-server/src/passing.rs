//! Contents on their way in, on our own disk for a while. They are sealed there, or a
//! disk that is thrown away would still have traces of every large file that ever
//! came, however well the store seals it afterwards.
//!
//! They are written as frames, one after the other, and a frame is never changed
//! once it is there. So whatever was confirmed to the sender stays readable, however
//! the program ends.
//!
//! ```text
//! how long | 24 random bytes | sealed bytes | how long | …
//! ```
//!
//! Each is sealed with XChaCha20-Poly1305, together with whose it is and where it
//! begins. So none can be moved, or taken for one of another upload.

use chacha20poly1305::aead::AeadInOut;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};

/// So much is sealed at once.
const PIECE: usize = 64 * 1024;
const NONCE: usize = 24;
const TAG: usize = 16;

/// What seals them.
#[derive(Clone)]
pub(crate) struct Seal {
    cipher: XChaCha20Poly1305,
    mark: String,
}

impl Seal {
    /// With this key, or with one that nobody knows after the program has ended.
    pub fn new(key: Option<[u8; 32]>) -> io::Result<Self> {
        let key = match key {
            Some(key) => key,
            None => random()?,
        };
        // Tells this key from others, and says nothing else about it.
        let mark =
            Sha256::new_with_prefix(b"node.black uploads: which key this is").chain_update(key);
        let mark = mark.finalize();
        Ok(Self {
            cipher: XChaCha20Poly1305::new((&key).into()),
            mark: mark[..8].iter().map(|byte| format!("{byte:02x}")).collect(),
        })
    }

    /// Tells what was sealed with this from what was not.
    pub fn mark(&self) -> &str {
        &self.mark
    }
}

fn random<const LONG: usize>() -> io::Result<[u8; LONG]> {
    let mut bytes = [0; LONG];
    let filled = getrandom::fill(&mut bytes);
    filled.map_err(|e| io::Error::other(format!("there are no random numbers: {e}")))?;
    Ok(bytes)
}

fn damaged() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "what was kept of an upload is damaged",
    )
}

/// What a frame is sealed together with.
fn about(whose: &str, at: u64) -> Vec<u8> {
    [&at.to_le_bytes(), whose.as_bytes()].concat()
}

/// Makes frames out of bytes. Whoever has this writes them.
pub(crate) struct Frames {
    seal: Seal,
    whose: String,
    /// Where the next frame begins, in the bytes themselves.
    at: u64,
    waiting: Vec<u8>,
}

impl Frames {
    /// Goes on after so many bytes of an upload.
    pub fn after(seal: &Seal, whose: &str, at: u64) -> Self {
        Self {
            seal: seal.clone(),
            whose: whose.to_owned(),
            at,
            waiting: Vec::with_capacity(PIECE + TAG),
        }
    }

    /// Takes in more, and gives what has to be written now. The rest waits.
    pub fn add(&mut self, mut bytes: &[u8]) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        while !bytes.is_empty() {
            let (now, later) = bytes.split_at(bytes.len().min(PIECE - self.waiting.len()));
            self.waiting.extend_from_slice(now);
            bytes = later;
            if self.waiting.len() == PIECE {
                self.close(&mut out)?;
            }
        }
        Ok(out)
    }

    /// Gives what is still waiting. After that is written, all of it is.
    pub fn rest(&mut self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        if !self.waiting.is_empty() {
            self.close(&mut out)?;
        }
        Ok(out)
    }

    fn close(&mut self, out: &mut Vec<u8>) -> io::Result<()> {
        let long = self.waiting.len();
        let nonce = random::<NONCE>()?;
        let about = about(&self.whose, self.at);
        let nonce_of = XNonce::from(nonce);
        let sealed = (self.seal.cipher).encrypt_in_place(&nonce_of, &about, &mut self.waiting);
        sealed.map_err(|e| io::Error::other(format!("it cannot be sealed: {e}")))?;
        // Never more than a piece.
        out.extend_from_slice(&(long as u32).to_le_bytes());
        out.extend_from_slice(&nonce);
        out.append(&mut self.waiting);
        self.at += long as u64;
        Ok(())
    }
}

/// How long the next frame is, without what sealing adds. Nothing at the end.
fn head(file: &mut File) -> io::Result<Option<(usize, XNonce)>> {
    let mut long = [0; 4];
    match file.read_exact(&mut long) {
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        read => read?,
    }
    let long = u32::from_le_bytes(long) as usize;
    if long == 0 || long > PIECE {
        return Err(damaged());
    }
    let mut nonce = [0; NONCE];
    file.read_exact(&mut nonce)?;
    Ok(Some((long, nonce.into())))
}

/// Goes to the place in the file where the frames of so many bytes end. Whatever is
/// after that was never confirmed.
pub(crate) fn go_after(file: &mut File, bytes: u64) -> io::Result<u64> {
    let mut place = file.seek(SeekFrom::Start(0))?;
    let mut at = 0;
    while at < bytes {
        let (long, _) = head(file)?.ok_or_else(damaged)?;
        at += long as u64;
        place = file.seek(SeekFrom::Current((long + TAG) as i64))?;
    }
    match at == bytes {
        true => Ok(place),
        false => Err(damaged()),
    }
}

/// Reads frames from the start of a file.
pub(crate) struct Passing {
    seal: Seal,
    whose: String,
    file: File,
    /// How many bytes come in all, and where the next frame begins in them.
    long: u64,
    at: u64,
    piece: Vec<u8>,
    read: usize,
}

impl Passing {
    /// Opens so many bytes of somebody's.
    pub fn open(seal: &Seal, whose: &str, mut file: File, long: u64) -> io::Result<Self> {
        file.seek(SeekFrom::Start(0))?;
        Ok(Self {
            seal: seal.clone(),
            whose: whose.to_owned(),
            file,
            long,
            at: 0,
            piece: Vec::new(),
            read: 0,
        })
    }

    fn next(&mut self) -> io::Result<()> {
        // One that is missing at the end must not look like the end.
        let (long, nonce) = head(&mut self.file)?.ok_or_else(damaged)?;
        self.piece.resize(long + TAG, 0);
        self.read = 0;
        let read = self.file.read_exact(&mut self.piece);
        let about = about(&self.whose, self.at);
        let opened = read.and_then(|()| {
            let opened = (self.seal.cipher).decrypt_in_place(&nonce, &about, &mut self.piece);
            opened.map_err(|_| damaged())
        });
        if let Err(e) = opened {
            self.piece.clear();
            return Err(e);
        }
        self.at += long as u64;
        Ok(())
    }
}

impl Read for Passing {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.read == self.piece.len() && self.at < self.long && !into.is_empty() {
            self.next()?;
        }
        let long = into.len().min(self.piece.len() - self.read);
        into[..long].copy_from_slice(&self.piece[self.read..][..long]);
        self.read += long;
        Ok(long)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn bytes(long: usize) -> Vec<u8> {
        (0..long).map(|i| (i * 31 + i / 251) as u8).collect()
    }

    fn seal(byte: u8) -> Seal {
        Seal::new(Some([byte; 32])).unwrap()
    }

    fn all(seal: &Seal, whose: &str, file: &File, long: usize) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        let file = file.try_clone()?;
        Passing::open(seal, whose, file, long as u64)?.read_to_end(&mut out)?;
        Ok(out)
    }

    /// Written in parts of any size, with breaks after which it goes on.
    #[test]
    fn what_goes_in_comes_out_after_any_break() {
        let whole = bytes(3 * PIECE + 77);
        for breaks in [
            vec![],
            vec![0],
            vec![1, 2],
            vec![PIECE],
            vec![9, 9 + PIECE, 2 * PIECE + 1],
        ] {
            let mut file = tempfile::tempfile().unwrap();
            let mut from = 0;
            for to in breaks.iter().copied().chain([whole.len()]) {
                let place = go_after(&mut file, from as u64).unwrap();
                file.set_len(place).unwrap();
                file.seek(SeekFrom::Start(place)).unwrap();
                let mut frames = Frames::after(&seal(1), "sam", from as u64);
                for part in whole[from..to].chunks(10_007) {
                    file.write_all(&frames.add(part).unwrap()).unwrap();
                }
                file.write_all(&frames.rest().unwrap()).unwrap();
                // Something that nobody confirmed, and that a crash cut off.
                file.write_all(&[7; 50]).unwrap();
                from = to;
            }
            assert_eq!(
                all(&seal(1), "sam", &file, whole.len()).unwrap(),
                whole,
                "{breaks:?}"
            );
        }
    }

    #[test]
    fn it_is_sealed_and_every_change_is_noticed() {
        let whole = b"a sentence that somebody may look for. ".repeat(5000);
        let mut frames = Frames::after(&seal(1), "sam", 0);
        let mut good = frames.add(&whole).unwrap();
        good.extend(frames.rest().unwrap());
        assert!(!good.windows(8).any(|w| w == b"sentence"));
        let on_disk = |bytes: &[u8]| {
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(bytes).unwrap();
            file
        };
        assert_eq!(
            all(&seal(1), "sam", &on_disk(&good), whole.len()).unwrap(),
            whole
        );
        assert!(all(&seal(2), "sam", &on_disk(&good), whole.len()).is_err());
        assert!(all(&seal(1), "dana", &on_disk(&good), whole.len()).is_err());
        let frame = 4 + NONCE + PIECE + TAG;
        for at in [0, 5, 40, frame - 1, frame + 1, good.len() - 1] {
            let mut bad = good.clone();
            bad[at] ^= 1;
            assert!(
                all(&seal(1), "sam", &on_disk(&bad), whole.len()).is_err(),
                "at {at}"
            );
        }
        for cut in [
            1,
            20,
            good.len() - 2 * frame,
            good.len() - frame,
            good.len(),
        ] {
            let bad = &good[..good.len() - cut];
            assert!(
                all(&seal(1), "sam", &on_disk(bad), whole.len()).is_err(),
                "{cut} cut"
            );
        }
        let swapped = [&good[frame..2 * frame], &good[..frame], &good[2 * frame..]].concat();
        assert!(all(&seal(1), "sam", &on_disk(&swapped), whole.len()).is_err());
    }
}
