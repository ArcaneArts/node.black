//! The public half of an SSH key: the one line in `id_ed25519.pub`.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use nbk_core::{Error, Result};
use sha2::{Digest, Sha256};

/// What a key can be. The ones for security keys and the old ones are left out.
const KINDS: [&str; 5] = [
    "ssh-ed25519",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    RSA,
];
const RSA: &str = "ssh-rsa";
/// How long an RSA key has to be at least.
const BITS: usize = 2048;
/// How every fingerprint starts.
const PRINT: &str = "SHA256:";

/// A public key that somebody typed or pasted.
#[derive(Debug, PartialEq)]
pub(crate) struct PublicKey {
    /// Its fingerprint, as `ssh-keygen -l` shows it.
    pub print: String,
    /// What is written at the end, often a name and a computer.
    pub comment: String,
}

pub(crate) fn is_print(key: &str) -> bool {
    key.starts_with(PRINT)
}

pub(crate) fn read(text: &str) -> Result<PublicKey> {
    let wrong = |why: &str| Error::bad_input("public_key", why);
    let text = text.trim();
    if text.contains("PRIVATE KEY") {
        return Err(wrong(
            "is the private half, and nobody but you should have that. Use the file that ends in .pub",
        ));
    }
    if text.lines().count() > 1 {
        return Err(wrong("has more than one line. Add one key at a time"));
    }
    let mut parts = text.splitn(3, ' ');
    let (kind, body) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    if !KINDS.contains(&kind) {
        return Err(wrong(
            "is not a kind of key that works here. `ssh-keygen -t ed25519` makes a good one",
        ));
    }
    let broken = || wrong("is not whole. Copy all of the line");
    let bytes = STANDARD.decode(body).map_err(|_| broken())?;
    // It says once more inside what it is, and then come its numbers.
    let mut rest = bytes.as_slice();
    if part(&mut rest).ok_or_else(broken)? != kind.as_bytes() {
        return Err(broken());
    }
    if kind == RSA {
        let _exponent = part(&mut rest).ok_or_else(broken)?;
        let number = part(&mut rest).ok_or_else(broken)?;
        let number = number.strip_prefix(&[0]).unwrap_or(number);
        let unused = number
            .first()
            .map_or(0, |first| first.leading_zeros() as usize);
        if number.len() * 8 - unused < BITS {
            return Err(wrong("is too short to be safe. Make a new one"));
        }
    } else {
        while !rest.is_empty() {
            part(&mut rest).ok_or_else(broken)?;
        }
    }
    let comment: String = parts
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(100)
        .collect();
    Ok(PublicKey {
        print: format!("{PRINT}{}", STANDARD_NO_PAD.encode(Sha256::digest(&bytes))),
        comment,
    })
}

/// The next part: how long it is, in four bytes, and then that much.
fn part<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (length, after) = rest.split_first_chunk::<4>()?;
    let (part, after) = after.split_at_checked(u32::from_be_bytes(*length) as usize)?;
    *rest = after;
    Some(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made with `ssh-keygen` for this test, and thrown away.
    const GOOD: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIArpYcwiQykRbGP6U4W4mYTlxO7Ns1Glr6jhit85WZmJ";
    const SHORT: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAgQCnC1aenZNs/K0ExCrAF+KsjqkM0WYfX9VAwgjO52GxAa+bfgv9ELWusz9exCe4/K3rramLi7NFMKgNHcCQolyzCEr5cSWBEl6A1jJORqd1r10/LW+JnhPuZS+RGAsWkLF+wsZHP094LpujejFkYtWVSySWeqV9Qj4yHpohgegeMw==";

    #[test]
    fn a_key_has_the_fingerprint_that_ssh_shows() {
        let print = "SHA256:5HBK/Vnm8tVVMBYyI7L5mn/VfTbdmm8oBkXKkdy3nbI";
        for (text, comment) in [
            (GOOD.to_owned(), ""),
            (format!("  {GOOD} Sam at home\r\n"), "Sam at home"),
        ] {
            let key = read(&text).unwrap();
            assert_eq!((&*key.print, &*key.comment), (print, comment));
            assert!(is_print(&key.print));
        }
    }

    #[test]
    fn what_does_not_work_says_why() {
        let private = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc";
        let two = format!("{GOOD}\n{GOOD}");
        let cut = GOOD[..GOOD.len() - 8].to_owned();
        let other = GOOD.replacen("ssh-ed25519", "ecdsa-sha2-nistp256", 1);
        for (text, why) in [
            (private, "is the private half"),
            (&two, "more than one line"),
            (&cut, "is not whole"),
            (&other, "is not whole"),
            ("ssh-ed25519", "is not whole"),
            ("ssh-ed25519 ???", "is not whole"),
            ("ssh-dss AAAA", "is not a kind of key"),
            ("", "is not a kind of key"),
            (SHORT, "is too short"),
        ] {
            let said = read(text).unwrap_err().to_string();
            assert!(said.contains(why), "{text}: {said}");
        }
    }
}
