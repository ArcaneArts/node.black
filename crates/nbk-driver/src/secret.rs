//! Stand-ins for passwords and keys, and how the core swaps them.

use std::fmt::Write;

/// The text a driver gets in place of a secret. `salt` makes it impossible to
/// guess, so nobody can have a secret filled in by writing its stand-in in a
/// message.
///
/// It is made of letters, digits and dashes, so it fits in an address, a header
/// or a quoted text as it is.
pub fn stand_in(name: &str, salt: &str) -> String {
    let mut out = String::from("nbk-secret-");
    for part in [name.as_bytes(), salt.as_bytes()] {
        for byte in part {
            let _ = match byte {
                b'a'..=b'z' | b'0'..=b'9' => write!(out, "{}", *byte as char),
                other => write!(out, "-{other:02x}-"),
            };
        }
        out.push('-');
    }
    out + "nbk"
}

/// Puts a secret in the place of its stand-in, wherever it is: in plain text, or
/// anywhere inside a piece of Base64, as in `AUTH PLAIN` and `Authorization:
/// Basic`. Returns `None` if the stand-in is not there.
///
/// Only the core does this, with bytes on their way to another server.
pub fn reveal(bytes: &[u8], stand_in: &str, secret: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut found = false;
    let mut at = 0;
    while at < bytes.len() {
        let run = bytes[at..].iter().take_while(|b| value(**b).is_some());
        let run = run.count();
        if run >= 8 {
            let end = at + run;
            let pads = bytes[end..].iter().take(2).take_while(|b| **b == b'=');
            let end = end + pads.count();
            let piece = decode(&bytes[at..at + run]);
            let swapped = piece.and_then(|piece| swap(&piece, stand_in, secret));
            if let Some(swapped) = swapped {
                found = true;
                out.extend(encode(&swapped, end > at + run || run % 4 == 0));
                at = end;
                continue;
            }
        }
        // Past this run, or one byte if there is none.
        let step = run.max(1);
        out.extend(&bytes[at..at + step]);
        at += step;
    }
    if let Some(swapped) = swap(&out, stand_in, secret) {
        return Some(swapped);
    }
    found.then_some(out)
}

fn swap(bytes: &[u8], from: &str, to: &str) -> Option<Vec<u8>> {
    let from = from.as_bytes();
    let mut out = Vec::new();
    let mut found = false;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(from) {
            out.extend(to.as_bytes());
            at += from.len();
            found = true;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    found.then_some(out)
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn value(byte: u8) -> Option<u32> {
    DIGITS.iter().position(|d| *d == byte).map(|n| n as u32)
}

fn decode(digits: &[u8]) -> Option<Vec<u8>> {
    if digits.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::new();
    for four in digits.chunks(4) {
        let mut n = 0;
        for i in 0..4 {
            n = n << 6 | four.get(i).map_or(Some(0), |d| value(*d))?;
        }
        out.extend(&n.to_be_bytes()[1..four.len()]);
    }
    Some(out)
}

fn encode(bytes: &[u8], pad: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            if i <= three.len() {
                out.push(DIGITS[(n >> (18 - 6 * i)) as usize & 63]);
            } else if pad {
                out.push(b'=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(bytes: &[u8], fake: &str) -> Option<String> {
        let out = reveal(bytes, fake, "p\"w=1")?;
        Some(String::from_utf8(out).unwrap())
    }

    #[test]
    fn finds_a_stand_in_wherever_it_is() {
        let fake = stand_in("pass word", "s4lt");
        assert_eq!(fake, "nbk-secret-pass-20-word-s4lt-nbk");
        let plain = format!("LOGIN sam {fake}\r\n");
        let said = shown(plain.as_bytes(), &fake);
        assert_eq!(said.unwrap(), "LOGIN sam p\"w=1\r\n");
        for before in ["", "\0sam\0", "sam:", "user=sam\x01auth=Bearer "] {
            for after in ["", "\x01\x01", "!"] {
                for pad in [true, false] {
                    let inner = format!("{before}{fake}{after}");
                    let there = encode(inner.as_bytes(), pad);
                    let line = [b"AUTH PLAIN ", &there[..], b"\r\n"].concat();
                    let real = format!("{before}p\"w=1{after}");
                    let real = encode(real.as_bytes(), pad);
                    let expected = [b"AUTH PLAIN ", &real[..], b"\r\n"].concat();
                    let got = reveal(&line, &fake, "p\"w=1").unwrap();
                    // An unpadded text that happens to need no padding cannot be
                    // told apart, so compare what it means.
                    let digits = |line: &[u8]| {
                        let text = String::from_utf8_lossy(line).into_owned();
                        let word = text.split_whitespace().nth(2).unwrap().to_owned();
                        decode(word.trim_end_matches('=').as_bytes())
                    };
                    assert_eq!(digits(&got), digits(&expected), "{before:?} {after:?}");
                }
            }
        }
    }

    #[test]
    fn leaves_everything_else_alone() {
        let fake = stand_in("password", "s4lt");
        for text in ["", "hello", "SGVsbG8gdGhlcmU=", "nbk-secret-other-s4lt-nbk"] {
            assert_eq!(shown(text.as_bytes(), &fake), None);
        }
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(reveal(&bytes, &fake, "x"), None);
        for n in 0..40 {
            let some = &bytes[n..n * 3];
            assert_eq!(decode(&encode(some, false)).unwrap(), some);
        }
    }
}
