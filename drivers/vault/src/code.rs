//! The codes of authenticator apps, as [RFC 6238](https://www.rfc-editor.org/rfc/rfc6238)
//! has them, for whatever a site asks for: six digits every half a minute, or the
//! rarer ones.

use hmac::{Hmac, KeyInit, Mac};
use nbk_driver::{Error, Result, Time};
use sha1::Sha1;
use sha2::{Sha256, Sha512};

const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Sha1,
    Sha256,
    Sha512,
}

/// What it takes to make codes: the secret alone, or the whole address that is in
/// the picture of a site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Codes {
    key: Vec<u8>,
    way: Way,
    digits: u32,
    /// How long one lasts, in milliseconds.
    every: Time,
}

/// One code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    pub digits: String,
    /// When it is over.
    pub until: Time,
    pub every: Time,
}

fn wrong(why: &str) -> Error {
    Error::bad_input("totp", why)
}

impl Codes {
    pub fn read(text: &str) -> Result<Self> {
        let mut out = Self {
            key: vec![],
            way: Way::Sha1,
            digits: 6,
            every: 30_000,
        };
        let text = text.trim();
        let Some((_, asks)) = text.split_once("://").map(|(_, rest)| {
            let (name, asks) = rest.split_once('?').unwrap_or((rest, ""));
            (name, asks)
        }) else {
            out.key = key(text)?;
            return Ok(out);
        };
        if !text.to_ascii_lowercase().starts_with("otpauth://totp") {
            return Err(wrong("only codes that change with the time work"));
        }
        for one in asks.split('&') {
            let (name, value) = one.split_once('=').unwrap_or((one, ""));
            match name.to_ascii_lowercase().as_str() {
                "secret" => out.key = key(&value.replace("%3D", "").replace("%3d", ""))?,
                "algorithm" => {
                    out.way = match value.to_ascii_uppercase().as_str() {
                        "SHA1" => Way::Sha1,
                        "SHA256" => Way::Sha256,
                        "SHA512" => Way::Sha512,
                        _ => return Err(wrong("nobody here knows this way to make codes")),
                    }
                }
                "digits" => {
                    let digits = value.parse().ok().filter(|n| (6..=8).contains(n));
                    out.digits = digits.ok_or_else(|| wrong("codes have six to eight digits"))?;
                }
                "period" => {
                    let every: Option<Time> = value.parse().ok();
                    let every = every.filter(|n| (10..=300).contains(n));
                    let why = "a code lasts between ten seconds and five minutes";
                    out.every = every.ok_or_else(|| wrong(why))? * 1000;
                }
                _ => {}
            }
        }
        match out.key.is_empty() {
            true => Err(wrong("there is no secret in it")),
            false => Ok(out),
        }
    }

    pub fn at(&self, now: Time) -> Code {
        let step = now.div_euclid(self.every);
        let counter = step.to_be_bytes();
        let mac = match self.way {
            Way::Sha1 => sign::<Hmac<Sha1>>(&self.key, &counter),
            Way::Sha256 => sign::<Hmac<Sha256>>(&self.key, &counter),
            Way::Sha512 => sign::<Hmac<Sha512>>(&self.key, &counter),
        };
        let at = mac.last().map_or(0, |last| usize::from(last & 0xf));
        let four = mac.iter().skip(at).take(4);
        let number = four.fold(0, |all, byte| all << 8 | u32::from(*byte)) & 0x7fff_ffff;
        let wide = self.digits as usize;
        let digits = number % 10_u32.pow(self.digits);
        Code {
            digits: format!("{digits:0wide$}"),
            until: (step + 1) * self.every,
            every: self.every,
        }
    }
}

fn sign<M: Mac + KeyInit>(key: &[u8], bytes: &[u8]) -> Vec<u8> {
    // A key of any length works for this.
    let Ok(mut mac) = <M as KeyInit>::new_from_slice(key) else {
        return vec![0; 20];
    };
    mac.update(bytes);
    mac.finalize().into_bytes().to_vec()
}

/// Base32, in the many ways sites write it.
fn key(text: &str) -> Result<Vec<u8>> {
    let (mut out, mut held, mut bits) = (Vec::new(), 0_u32, 0);
    for letter in text.bytes() {
        if matches!(letter, b' ' | b'-' | b'=') {
            continue;
        }
        let letter = letter.to_ascii_uppercase();
        let value = LETTERS.iter().position(|l| *l == letter);
        let value = value.ok_or_else(|| wrong("has only the letters A to Z and digits 2 to 7"))?;
        held = (held << 5 | value as u32) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    match out.is_empty() {
        true => Err(wrong("is too short")),
        false => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From the end of RFC 6238.
    #[test]
    fn gives_the_codes_of_the_standard() {
        // Base32 of `12345678901234567890`, and of longer ones that go on like that.
        let one = "GEZDGNBVGY3TQOJQ";
        let (sha1, sha256) = (one.repeat(2), format!("{}GEZA", one.repeat(3)));
        let sha512 = format!("{}GEZDGNA", one.repeat(6));
        for (seconds, codes) in [
            (59, ["94287082", "46119246", "90693936"]),
            (1_111_111_109, ["07081804", "68084774", "25091201"]),
            (1_111_111_111, ["14050471", "67062674", "99943326"]),
            (1_234_567_890, ["89005924", "91819424", "93441116"]),
            (2_000_000_000, ["69279037", "90698825", "38618901"]),
            (20_000_000_000, ["65353130", "77737706", "47863826"]),
        ] {
            for (way, secret, expected) in [
                ("SHA1", &sha1, codes[0]),
                ("SHA256", &sha256, codes[1]),
                ("SHA512", &sha512, codes[2]),
            ] {
                let address = format!("otpauth://totp/x?secret={secret}&algorithm={way}&digits=8");
                let code = Codes::read(&address).unwrap().at(seconds * 1000);
                assert_eq!(code.digits, expected, "{way} at {seconds}");
                assert_eq!(code.until, (seconds / 30 + 1) * 30_000);
            }
        }
    }

    #[test]
    fn a_secret_is_read_however_a_site_writes_it() {
        let plain = Codes::read("JBSWY3DPEHPK3PXP").unwrap();
        for same in [
            "jbsw y3dp ehpk 3pxp",
            " JBSWY3DP-EHPK3PXP== ",
            "otpauth://totp/Harbor:sam%40example.org?issuer=Harbor&secret=JBSWY3DPEHPK3PXP",
        ] {
            assert_eq!(Codes::read(same).unwrap(), plain, "{same}");
        }
        let slow = "OTPAUTH://TOTP/x?Secret=JBSWY3DPEHPK3PXP&period=60&digits=7";
        let slow = Codes::read(slow).unwrap().at(61_000);
        assert_eq!(
            (slow.digits.len(), slow.until, slow.every),
            (7, 120_000, 60_000)
        );
        for bad in [
            "",
            "J",
            "not base32!",
            "otpauth://hotp/x?secret=JBSWY3DPEHPK3PXP&counter=1",
            "otpauth://totp/x",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=99",
            "otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&period=0",
            "https://example.org/?secret=JBSWY3DPEHPK3PXP",
        ] {
            let e = Codes::read(bad).unwrap_err().to_string();
            // What was typed is a secret, also if it is not a good one.
            assert!(bad.len() < 2 || !e.contains(bad), "{e}");
        }
    }
}
