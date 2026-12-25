//! Authenticator apps: six digits that are new every half a minute, as
//! [RFC 6238](https://www.rfc-editor.org/rfc/rfc6238) has them.
//!
//! There are only a million codes, and three of them count at any moment. Making
//! everybody wait after a few wrong ones would let a stranger lock somebody out,
//! and counting by address does not stop somebody who has many. So wrong codes
//! are counted for the account, on disk, until a right one comes. After
//! [a few](FREE), one code is not enough any more: it takes two in a row, this
//! one and the next. Nobody guesses those, and whoever has the app only waits for
//! half a minute.

use crate::door::random_id;
use crate::guard::fill;
use hmac::{Hmac, KeyInit, Mac};
use nbk_core::{Authenticator, Error, Hidden, Result, Time, UserId};
use sha1::Sha1;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a code lasts, in milliseconds.
const STEP: Time = 30_000;
/// How many codes too early or too late still count, because clocks differ.
const DRIFT: i64 = 1;
/// How many wrong codes there can be before it takes two. With three of a million
/// that count, this is a chance of one in 33,000.
const FREE: u32 = 10;
/// The same from where somebody signed in before, or is signed in now. Strangers
/// never use these up.
const FREE_KNOWN: u32 = 50;
/// How long somebody may take to put a new account into their app.
const LASTS: Duration = Duration::from_secs(15 * 60);
/// How many can be doing that at once. Only people who were invited can.
const MOST: usize = 1_000;
/// Base32, as every app reads it.
const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// The code of one half minute.
fn code(secret: &[u8], step: i64) -> Option<u32> {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).ok()?;
    mac.update(&step.to_be_bytes());
    let mac = mac.finalize().into_bytes();
    let at = usize::from(mac.last()? & 0xf);
    let four: [u8; 4] = mac.get(at..at + 4)?.try_into().ok()?;
    Some((u32::from_be_bytes(four) & 0x7fff_ffff) % 1_000_000)
}

fn bytes(secret: &str) -> Option<Vec<u8>> {
    let (mut out, mut held, mut bits) = (Vec::new(), 0_u32, 0);
    for letter in secret.bytes() {
        let value = LETTERS.iter().position(|l| *l == letter)?;
        held = (held << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The code that an app with this secret shows at a time, in milliseconds. `None`
/// if it is not a secret. For programs that come in by themselves, such as tests.
pub fn code_at(secret: &str, time: Time) -> Option<String> {
    let code = code(&bytes(secret)?, time.div_euclid(STEP))?;
    Some(format!("{code:06}"))
}

/// What somebody typed. Apps show a space in the middle.
fn read(text: &str) -> Option<u32> {
    let digits: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let all = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit());
    all.then(|| digits.parse().ok())?
}

/// What came of a try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tried {
    Right,
    Wrong,
    /// It may have been right. Two in a row are needed now.
    NeedsTwo,
}

/// What somebody typed: a code, and the one after it if they were asked for it.
pub(crate) struct Typed<'a> {
    pub(crate) code: &'a Hidden,
    pub(crate) next: Option<&'a Hidden>,
}

/// Tries a code, and notes in `kept` what has to be remembered of that. `known`
/// is whether this comes from where they were signed in before.
pub(crate) fn try_code(
    kept: &mut Authenticator,
    typed: &Typed<'_>,
    known: bool,
    now: Time,
) -> Tried {
    let Some(secret) = bytes(kept.secret.reveal()) else {
        return Tried::Wrong;
    };
    let now = now.div_euclid(STEP);
    let first = read(typed.code.reveal());
    // One that was used is over, and so is everything before it.
    let used = kept.used;
    let is = |step: i64, typed: Option<u32>| {
        typed.is_some() && step > used && code(&secret, step) == typed
    };
    if let Some(next) = typed.next {
        let next = read(next.reveal());
        let mut steps = now - DRIFT..=now + DRIFT;
        let found = steps.find(|step| is(step - 1, first) && is(*step, next));
        return match found {
            Some(step) => {
                (kept.used, kept.wrong) = (step, 0);
                Tried::Right
            }
            None => Tried::Wrong,
        };
    }
    if kept.wrong >= if known { FREE_KNOWN } else { FREE } {
        return Tried::NeedsTwo;
    }
    match (now - DRIFT..=now + DRIFT).find(|step| is(*step, first)) {
        Some(step) => {
            (kept.used, kept.wrong) = (step, 0);
            Tried::Right
        }
        None => {
            kept.wrong += 1;
            Tried::Wrong
        }
    }
}

/// Apps that somebody is about to add, until they show that it works. By an ID
/// that only they know.
#[derive(Default)]
pub(crate) struct Adding(Mutex<HashMap<String, (Instant, UserId, String)>>);

impl Adding {
    /// A new secret for somebody. Gives the ID to come back with, and the secret.
    pub(crate) fn begin(&self, user: &UserId) -> Result<(String, String)> {
        let mut random = [0; 20];
        fill(&mut random)?;
        // 20 bytes are 32 letters, with nothing left over.
        let mut secret = String::new();
        for five in random.chunks(5) {
            let all = five.iter().fold(0_u64, |all, b| (all << 8) | u64::from(*b));
            for at in (0..8).rev() {
                let letter = LETTERS[(all >> (at * 5) & 31) as usize];
                secret.push(char::from(letter));
            }
        }
        let id = random_id()?;
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, (since, ..)| since.elapsed() < LASTS);
        if all.len() >= MOST {
            let oldest = all.iter().min_by_key(|(_, (since, ..))| *since);
            if let Some(oldest) = oldest.map(|(id, _)| id.clone()) {
                all.remove(&oldest);
            }
        }
        let one = (Instant::now(), user.clone(), secret.clone());
        all.insert(id.clone(), one);
        Ok((id, secret))
    }

    /// Checks the first code. A wrong one can be typed again: whoever has the ID
    /// has the secret as well, so there is nothing to guess.
    pub(crate) fn finish(
        &self,
        id: &str,
        user: &UserId,
        code: &Hidden,
        now: Time,
    ) -> Result<Authenticator> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let found = all.get(id);
        let found = found.filter(|(since, whose, _)| since.elapsed() < LASTS && whose == user);
        let (_, _, secret) =
            found.ok_or_else(|| Error::refused("this took too long. Try again"))?;
        let mut kept = Authenticator {
            secret: Hidden::new(secret.as_str()),
            made: now,
            used: 0,
            wrong: 0,
        };
        let typed = Typed { code, next: None };
        if try_code(&mut kept, &typed, true, now) != Tried::Right {
            let why = "is not the one the app should show now. Is the clock of your phone right?";
            return Err(Error::bad_input("digits", why));
        }
        all.remove(id);
        Ok(kept)
    }
}

/// What goes into the picture that an app reads, and opens an app on the same
/// phone as a link.
pub(crate) fn link(secret: &str, handle: &str, place: &str) -> String {
    let safe = |text: &str| {
        percent_encoding::utf8_percent_encode(text, percent_encoding::NON_ALPHANUMERIC).to_string()
    };
    let (handle, place) = (safe(handle), safe(place));
    format!("otpauth://totp/node.black:{handle}%20%40%20{place}?secret={secret}&issuer=node.black")
}

/// The same for a test that knows the secret as bytes.
#[cfg(test)]
fn base32(bytes: &[u8]) -> String {
    let mut out = String::new();
    let (mut held, mut bits) = (0_u32, 0);
    for byte in bytes {
        held = (held << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(LETTERS[(held >> bits & 31) as usize]));
        }
        held &= (1 << bits) - 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(secret: &str) -> Authenticator {
        Authenticator {
            secret: Hidden::new(secret),
            made: 0,
            used: 0,
            wrong: 0,
        }
    }

    /// The secret in the examples of the standard.
    fn example() -> String {
        base32(b"12345678901234567890")
    }

    const NOW: Time = 1_798_128_000_000;

    fn at(steps: i64) -> Hidden {
        Hidden::new(code_at(&example(), NOW + steps * STEP).unwrap())
    }

    fn one(kept: &mut Authenticator, code: &Hidden) -> Tried {
        try_code(kept, &Typed { code, next: None }, false, NOW)
    }

    fn two(kept: &mut Authenticator, code: &Hidden, next: &Hidden) -> Tried {
        let next = Some(next);
        try_code(kept, &Typed { code, next }, false, NOW)
    }

    #[test]
    fn the_codes_are_the_ones_of_the_standard() {
        for (seconds, code) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(code_at(&example(), seconds * 1000).unwrap(), code);
        }
        assert_eq!(code_at("not base32!", 0), None);
    }

    #[test]
    fn a_code_works_once_and_a_clock_may_be_a_little_off() {
        for steps in [-1, 0, 1] {
            let mut kept = kept(&example());
            assert_eq!(one(&mut kept, &at(steps)), Tried::Right, "{steps}");
            assert_eq!(one(&mut kept, &at(steps)), Tried::Wrong, "again, {steps}");
            // Neither does one from before it.
            assert_eq!(one(&mut kept, &at(steps - 1)), Tried::Wrong);
        }
        for steps in [-3, -2, 2, 3] {
            assert_eq!(one(&mut kept(&example()), &at(steps)), Tried::Wrong);
        }
        let spaced = at(0).reveal().to_owned();
        let spaced = Hidden::new(format!("{} {}", &spaced[..3], &spaced[3..]));
        assert_eq!(one(&mut kept(&example()), &spaced), Tried::Right);
        for wrong in ["", "12345", "1234567", "abcdef", "-12345", "+12345"] {
            let wrong = Hidden::new(wrong);
            assert_eq!(one(&mut kept(&example()), &wrong), Tried::Wrong);
        }
    }

    #[test]
    fn whoever_guesses_gets_ten_tries_and_the_owner_still_gets_in() {
        let mut kept = kept(&example());
        let guess = (0..).map(|n| format!("{n:06}")).map(Hidden::new);
        let real: Vec<_> = (-2..=2).map(at).collect();
        let guesses: Vec<_> = guess.filter(|g| !real.contains(g)).take(500).collect();
        let looked = guesses.iter().filter(|g| one(&mut kept, g) == Tried::Wrong);
        assert_eq!(looked.count(), FREE as usize);
        // The right one alone does not tell anybody that it is right.
        assert_eq!(one(&mut kept, &at(0)), Tried::NeedsTwo);
        // From where they were before it is still enough.
        let typed = Typed {
            code: &at(-1),
            next: None,
        };
        assert_eq!(try_code(&mut kept.clone(), &typed, true, NOW), Tried::Right);
        // Two that do not belong together are no use, and neither is one twice.
        assert_eq!(two(&mut kept, &at(-1), &at(1)), Tried::Wrong);
        assert_eq!(two(&mut kept, &at(0), &at(0)), Tried::Wrong);
        assert_eq!(two(&mut kept, &at(0), &at(-1)), Tried::Wrong);
        assert_eq!(two(&mut kept, &at(-1), &at(0)), Tried::Right);
        assert_eq!(kept.wrong, 0);
        assert_eq!(two(&mut kept, &at(-1), &at(0)), Tried::Wrong, "again");
        assert_eq!(one(&mut kept, &at(1)), Tried::Right);
    }

    #[test]
    fn two_codes_never_use_one_that_was_used() {
        // Somebody looked over a shoulder and has the one that was just used.
        let mut kept = kept(&example());
        assert_eq!(one(&mut kept, &at(0)), Tried::Right);
        assert_eq!(two(&mut kept, &at(0), &at(1)), Tried::Wrong);
    }

    #[test]
    fn an_app_is_added_by_whoever_began() {
        let adding = Adding::default();
        let (sam, lee): (UserId, UserId) = ("sam".parse().unwrap(), "lee".parse().unwrap());
        let (id, secret) = adding.begin(&sam).unwrap();
        assert_eq!(secret.len(), 32);
        assert_ne!(secret, adding.begin(&sam).unwrap().1);
        let right = Hidden::new(code_at(&secret, NOW).unwrap());
        let wrong = Hidden::new("no");
        assert!(adding.finish(&id, &lee, &right, NOW).is_err());
        assert!(adding.finish(&id, &sam, &wrong, NOW).is_err());
        let mut kept = adding.finish(&id, &sam, &right, NOW).unwrap();
        assert!(adding.finish(&id, &sam, &right, NOW).is_err(), "once");
        // The code that showed it cannot sign anybody in.
        assert_eq!(one(&mut kept, &right), Tried::Wrong);
    }

    #[test]
    fn a_link_says_whose_it_is() {
        let link = link("ABC", "dana", "10.0.0.5:4747");
        assert_eq!(
            link,
            "otpauth://totp/node.black:dana%20%40%2010%2E0%2E0%2E5%3A4747?secret=ABC&issuer=node.black"
        );
    }
}
