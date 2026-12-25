//! Passwords, kept as Argon2id hashes.

use argon2::password_hash::phc::PasswordHash;
use argon2::{Algorithm, Argon2, Params, PasswordHasher, PasswordVerifier, Version};
use nbk_core::{Error, Result};
use std::sync::{Arc, LazyLock};
use tokio::sync::Semaphore;
use unicode_normalization::UnicodeNormalization;

/// The memory one check takes, in KiB. It is what makes guessing expensive for
/// someone who stole the hashes. More than twice what OWASP asks for.
const MEMORY: u32 = 48 << 10;
const ROUNDS: u32 = 2;
/// How many are checked at once. More would let strangers use up our memory.
const AT_ONCE: usize = 4;
const SHORTEST: usize = 10;
const LONGEST: usize = 1000;

static ARGON: LazyLock<Argon2<'static>> = LazyLock::new(|| {
    let params = Params::new(MEMORY, ROUNDS, 1, None).expect("these numbers are allowed");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
});

/// Checks passwords, a few at a time.
pub(crate) struct Passwords(Arc<Semaphore>);

impl Default for Passwords {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(AT_ONCE)))
    }
}

/// The same letters typed on two keyboards can be different bytes.
fn bytes(password: &str) -> Vec<u8> {
    password.nfc().collect::<String>().into_bytes()
}

/// Says what is wrong with a new password. Long is what counts, so there are no
/// rules about digits and signs.
pub(crate) fn check_new(password: &str) -> Result<()> {
    let wrong = |why: String| Err(Error::bad_input("password", why));
    if password.chars().count() < SHORTEST {
        return wrong(format!("needs at least {SHORTEST} characters"));
    }
    if password.len() > LONGEST {
        return wrong(format!("can have at most {LONGEST} bytes"));
    }
    let mut chars = password.chars();
    let first = chars.next();
    if chars.all(|c| Some(c) == first) {
        return wrong("is one character over and over".into());
    }
    Ok(())
}

impl Passwords {
    async fn alone<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T> {
        let turn = self.0.clone().acquire_owned().await;
        let turn = turn.map_err(|_| Error::broken("nobody checks passwords any more"))?;
        crate::wait(move || {
            let _turn = turn;
            work()
        })
        .await
    }

    /// The hash to keep.
    pub(crate) async fn hash(&self, password: &str) -> Result<String> {
        let bytes = bytes(password);
        let hash = self.alone(move || {
            let hash: PasswordHash = ARGON.hash_password(&bytes)?;
            Ok::<_, argon2::password_hash::Error>(hash.to_string())
        });
        hash.await?
            .map_err(|e| Error::broken(format!("a password could not be hashed: {e}")))
    }

    /// Whether a password is the right one. Without a hash it takes as long and
    /// says no, so nobody learns who has an account by the time it takes.
    pub(crate) async fn check(&self, password: &str, hash: Option<String>) -> Result<bool> {
        if password.len() > LONGEST {
            return Ok(false);
        }
        let bytes = bytes(password);
        self.alone(move || match hash {
            Some(hash) => ARGON.verify_password(&bytes, hash.as_str()).is_ok(),
            None => {
                let hash = ARGON
                    .hash_password(&bytes)
                    .map(|hash: PasswordHash| hash.to_string());
                drop(std::hint::black_box(hash));
                false
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_right_password_works() {
        let passwords = Passwords::default();
        // Written with one character for ü, and with two.
        let hash = passwords.hash("gr\u{fc}n wie gras").await.unwrap();
        assert!(
            hash.starts_with("$argon2id$v=19$m=49152,t=2,p=1$"),
            "{hash}"
        );
        let check = async |text: &str| passwords.check(text, Some(hash.clone())).await.unwrap();
        assert!(check("gru\u{308}n wie gras").await);
        assert!(!check("grun wie gras").await);
        assert!(!check("").await);
        assert!(!passwords.check("gr\u{fc}n wie gras", None).await.unwrap());
        assert!(!passwords.check("x", Some("damaged".into())).await.unwrap());
        assert_ne!(hash, passwords.hash("gr\u{fc}n wie gras").await.unwrap());
    }

    #[test]
    fn new_passwords_are_long() {
        assert!(check_new("correct horse").is_ok());
        assert!(check_new("ääääääääää").is_err());
        assert!(check_new("short").is_err());
        assert!(check_new(&"long ".repeat(500)).is_err());
    }
}
