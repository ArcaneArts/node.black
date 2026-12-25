//! Encrypts secrets before they go in the database.
//!
//! Nothing here is our own cryptography. It is XChaCha20-Poly1305 from the
//! RustCrypto project, with a new random nonce each time. The node and the name
//! are part of what is checked, so a sealed secret only opens where it belongs.

use crate::disk::{Disk, Flush, ThisDisk};
use crate::{Error, Result, hold};
use chacha20poly1305::aead::{Aead, Generate, Payload};
use chacha20poly1305::{Key, KeyInit, XChaCha20Poly1305, XNonce};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use zeroize::Zeroizing;

/// In front of every sealed secret, in case it is ever done differently.
const WAY: u8 = 1;
const NONCE: usize = 24;

/// A password or key for another service. Never shown when printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    /// Wraps the bytes of a secret.
    pub fn new(bytes: impl Into<Vec<u8>>) -> Self {
        Self(Zeroizing::new(bytes.into()))
    }
    /// The bytes. Only for the code that sends them to the service.
    pub fn reveal(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

/// The key, in a file of its own. Read when it is first needed.
pub(crate) struct Seal {
    file: PathBuf,
    flush: Flush,
    cipher: Mutex<Option<XChaCha20Poly1305>>,
}

impl Seal {
    pub fn new(file: PathBuf, flush: Flush) -> Self {
        Self {
            file,
            flush,
            cipher: Mutex::default(),
        }
    }

    /// Seals a secret. Makes the key if there is none, unless `others` says that
    /// there are secrets already. Those were sealed with a key that is missing,
    /// and a new one must not hide that.
    pub fn close(&self, node: &str, name: &str, secret: &Secret, others: bool) -> Result<Vec<u8>> {
        let cipher = self.cipher(!others)?;
        let nonce = XNonce::try_generate().map_err(|e| self.wrong(&e.to_string()))?;
        let about = about(node, name);
        let payload = Payload {
            msg: secret.reveal(),
            aad: &about,
        };
        let sealed = cipher.encrypt(&nonce, payload);
        let sealed = sealed.map_err(|e| self.wrong(&e.to_string()))?;
        Ok([&[WAY][..], &nonce[..], &sealed[..]].concat())
    }

    pub fn open(&self, node: &str, name: &str, sealed: &[u8]) -> Result<Secret> {
        let cipher = self.cipher(false)?;
        let wrong = || self.wrong("this key does not open the secrets in the store");
        let (way, rest) = sealed.split_first().ok_or_else(wrong)?;
        let (nonce, sealed) = rest.split_at_checked(NONCE).ok_or_else(wrong)?;
        let nonce = XNonce::try_from(nonce).map_err(|_| wrong())?;
        let about = about(node, name);
        let payload = Payload {
            msg: sealed,
            aad: &about,
        };
        match cipher.decrypt(&nonce, payload) {
            Ok(secret) if *way == WAY => Ok(Secret::new(secret)),
            _ => Err(wrong()),
        }
    }

    fn cipher(&self, make: bool) -> Result<XChaCha20Poly1305> {
        let mut known = hold(&self.cipher);
        if let Some(cipher) = &*known {
            return Ok(cipher.clone());
        }
        let key = match std::fs::read(&self.file).map(Zeroizing::new) {
            Err(e) if e.kind() == ErrorKind::NotFound && make => self.make_key()?,
            read => {
                let key = read.map_err(|e| Error::io(&self.file, &e))?;
                // The program may have died last time between giving the key its
                // name and flushing that. Nothing may be sealed with it before.
                self.flush_name()?;
                key
            }
        };
        let cipher = XChaCha20Poly1305::new_from_slice(&key);
        let cipher = cipher.map_err(|_| self.wrong("this is not a key"))?;
        *known = Some(cipher.clone());
        Ok(cipher)
    }

    /// The key is safely on disk before anything is sealed with it.
    fn make_key(&self) -> Result<Zeroizing<Vec<u8>>> {
        let about = |e| Error::io(&self.file, &e);
        let key = Key::try_generate().map_err(|e| self.wrong(&e.to_string()))?;
        let key = Zeroizing::new(key.to_vec());
        let unfinished = self.file.with_extension("new");
        step!("make a key");
        let mut file = private_file(&unfinished).map_err(about)?;
        file.write_all(&key).map_err(about)?;
        self.flush.file(&file).map_err(about)?;
        drop(file);
        passed!("a key is written");
        ThisDisk.rename(&unfinished, &self.file).map_err(about)?;
        self.flush_name()?;
        passed!("a key is made");
        Ok(key)
    }

    fn flush_name(&self) -> Result<()> {
        step!("flush the folder of the key");
        let folder = self.file.parent();
        self.flush.folder(folder.unwrap_or(Path::new(".")))
    }

    fn wrong(&self, why: &str) -> Error {
        Error::Damaged {
            file: self.file.display().to_string(),
            why: why.to_owned(),
        }
    }
}

/// What a secret belongs to. The lengths keep `a`, `bc` apart from `ab`, `c`.
fn about(node: &str, name: &str) -> Vec<u8> {
    format!("{}:{node}{}:{name}", node.len(), name.len()).into_bytes()
}

/// A file that only this user can read.
fn private_file(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}
