//! The one key of an organization. What is kept for other services is sealed with
//! it, and so is every backup. It is in a file of its own, and never in either.

use crate::disk::{Disk, Flush, ThisDisk};
use crate::{Error, Result};
use chacha20poly1305::aead::Generate;
use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::Path;
use zeroize::Zeroizing;

/// Digits and letters, without the ones people mix up.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// In front of a key that is written down, so people know what it is.
const START: &str = "NBK";
/// Letters at the end that tell whether the others were typed right.
const CHECK: usize = 4;
/// 32 bytes, 5 bits in a letter.
const LONG: usize = 52;

/// 32 random bytes. Never shown when printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(Zeroizing<Vec<u8>>);

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key(…)")
    }
}

/// Why something that was typed is not a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotAKey {
    /// Letters are missing, or there are too many.
    #[error("a key has 56 letters and digits after NBK, and this has {0}")]
    Length(usize),
    /// This is in no key.
    #[error("{0:?} is in no key")]
    Letter(char),
    /// Every letter could be one, and together they are not.
    #[error("something was typed wrong, the end does not fit the rest")]
    Typo,
}

impl Key {
    /// Reads the key in a file. If there is none, that is an error: a new one
    /// opens nothing that was sealed with the old one.
    pub fn read(file: &Path) -> Result<Self> {
        Self::read_with(file, Flush::Always)
    }

    pub(crate) fn read_with(file: &Path, flush: Flush) -> Result<Self> {
        let bytes = std::fs::read(file).map(Zeroizing::new);
        let bytes = bytes.map_err(|e| Error::io(file, &e))?;
        if bytes.len() != 32 {
            let (file, why) = (file.display().to_string(), "this is not a key".into());
            return Err(Error::Damaged { file, why });
        }
        // The program may have died last time between giving the key its name and
        // flushing that. Nothing may be sealed with it before.
        flush_name(file, flush)?;
        Ok(Self(bytes))
    }

    /// Reads the key in a file, and makes one if there is none yet.
    pub fn read_or_make(file: &Path) -> Result<Self> {
        Self::read_or_make_with(file, Flush::Always)
    }

    pub(crate) fn read_or_make_with(file: &Path, flush: Flush) -> Result<Self> {
        match Self::read_with(file, flush) {
            Err(Error::Missing { .. }) => {
                let key = chacha20poly1305::Key::try_generate().map_err(|e| Error::Disk {
                    file: file.display().to_string(),
                    why: format!("the system gives no random numbers: {e}"),
                })?;
                let key = Self(Zeroizing::new(key.to_vec()));
                key.write_with(file, flush)?;
                Ok(key)
            }
            read => read,
        }
    }

    /// Puts the key in a file that only this user can read. It is safely on disk
    /// when this returns.
    pub fn write(&self, file: &Path) -> Result<()> {
        self.write_with(file, Flush::Always)
    }

    fn write_with(&self, file: &Path, flush: Flush) -> Result<()> {
        let about = |e| Error::io(file, &e);
        let unfinished = file.with_extension("new");
        step!("make a key");
        let mut new = private_file(&unfinished).map_err(about)?;
        new.write_all(&self.0).map_err(about)?;
        flush.file(&new).map_err(about)?;
        drop(new);
        passed!("a key is written");
        ThisDisk.rename(&unfinished, file).map_err(about)?;
        flush_name(file, flush)?;
        passed!("a key is made");
        Ok(())
    }

    /// Another key that only whoever has this one can make. `what` says what it is
    /// for, and `salt` where, so no two uses ever share one.
    pub fn derive(&self, what: &str, salt: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0; 32]);
        let made = Hkdf::<Sha256>::new(Some(salt), &self.0).expand(what.as_bytes(), &mut *out);
        // It only refuses to make more than 8160 bytes.
        debug_assert!(made.is_ok());
        out
    }

    /// The bytes. Only for sealing with it.
    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }

    /// The key as something to write down: `NBK-` and 14 groups of four letters and
    /// digits. Whoever has this can open every backup.
    pub fn text(&self) -> Zeroizing<String> {
        let letters = Zeroizing::new([letters(&self.0), check(&self.0)].concat());
        let mut out = Zeroizing::new(String::with_capacity(80));
        out.push_str(START);
        for four in letters.chunks(4) {
            out.push('-');
            out.extend(four.iter().map(|letter| char::from(*letter)));
        }
        out
    }

    /// Reads what [`Self::text`] gave, however it was typed: letter case, spaces and
    /// dashes do not matter, and neither does a letter O for a zero.
    pub fn from_text(text: &str) -> std::result::Result<Self, NotAKey> {
        let typed = text.chars().filter(|c| !c.is_whitespace() && *c != '-');
        let typed = Zeroizing::new(typed.collect::<String>().to_ascii_uppercase());
        let typed = typed.strip_prefix(START).unwrap_or(&typed);
        let mut values = Zeroizing::new(Vec::with_capacity(LONG + CHECK));
        for letter in typed.chars() {
            let meant = match letter {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let value = LETTERS.iter().position(|l| char::from(*l) == meant);
            values.push(value.ok_or(NotAKey::Letter(letter))? as u8);
        }
        if values.len() != LONG + CHECK {
            return Err(NotAKey::Length(values.len()));
        }
        let mut bytes = Zeroizing::new(vec![0; 32]);
        for (i, value) in values[..LONG].iter().enumerate() {
            for bit in 0..5 {
                let (at, on) = (i * 5 + bit, value >> (4 - bit) & 1);
                if at < 256 {
                    bytes[at / 8] |= on << (7 - at % 8);
                } else if on == 1 {
                    return Err(NotAKey::Typo);
                }
            }
        }
        let expected = check(&bytes);
        let typed = values[LONG..].iter().map(|v| LETTERS[usize::from(*v)]);
        match typed.eq(expected) {
            true => Ok(Self(bytes)),
            false => Err(NotAKey::Typo),
        }
    }
}

fn letters(bytes: &[u8]) -> Vec<u8> {
    let bit = |at: usize| bytes.get(at / 8).map_or(0, |b| b >> (7 - at % 8) & 1);
    let five = |i: usize| (0..5).fold(0, |all, n| all << 1 | bit(i * 5 + n));
    let count = (bytes.len() * 8).div_ceil(5);
    (0..count).map(|i| LETTERS[usize::from(five(i))]).collect()
}

fn check(bytes: &[u8]) -> Vec<u8> {
    let mut hash = Sha256::new();
    hash.update(b"node.black key");
    hash.update(bytes);
    let mut letters = letters(&hash.finalize());
    letters.truncate(CHECK);
    letters
}

fn flush_name(file: &Path, flush: Flush) -> Result<()> {
    step!("flush the folder of the key");
    flush.folder(file.parent().unwrap_or(Path::new(".")))
}

/// A file that only this user can read.
fn private_file(path: &Path) -> std::io::Result<File> {
    // One that is left from last time could be open to others.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_was_written_down_is_the_same_again() {
        for n in 0..=255_u8 {
            let key = Key(Zeroizing::new(
                (0..32).map(|i| n.wrapping_mul(i + 1) ^ i).collect(),
            ));
            let text = key.text();
            assert_eq!(text.len(), 3 + 14 * 5);
            assert_eq!(Key::from_text(&text).unwrap(), key);
            let sloppy = text.replace('-', " ").to_lowercase();
            assert_eq!(Key::from_text(&sloppy).unwrap(), key);
            assert_eq!(Key::from_text(&text[3..]).unwrap(), key);
        }
    }

    #[test]
    fn a_letter_typed_wrong_is_noticed() {
        let key = Key(Zeroizing::new((0..32).collect()));
        let text = key.text();
        let mut missed = 0;
        for at in (4..text.len()).filter(|at| text.as_bytes()[*at] != b'-') {
            for letter in LETTERS {
                let mut typed = text.as_bytes().to_vec();
                if typed[at] == *letter {
                    continue;
                }
                typed[at] = *letter;
                let typed = String::from_utf8(typed).unwrap();
                missed += usize::from(Key::from_text(&typed).is_ok());
            }
        }
        // One in a million would be missed.
        assert_eq!(missed, 0);
        assert_eq!(Key::from_text("NBK-12").unwrap_err(), NotAKey::Length(2));
        assert_eq!(Key::from_text("NBK-1U").unwrap_err(), NotAKey::Letter('U'));
    }

    #[test]
    fn no_two_uses_share_a_key() {
        let key = Key(Zeroizing::new(vec![7; 32]));
        let all = [
            key.derive("one", b"a"),
            key.derive("two", b"a"),
            key.derive("one", b"b"),
        ];
        assert!(all[0] != all[1] && all[0] != all[2] && all[1] != all[2]);
        assert_eq!(all[0], key.derive("one", b"a"));
    }
}
