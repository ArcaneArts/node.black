//! Slowing down whoever guesses, without locking out the owner.
//!
//! Locking an account after a few wrong tries would let anybody lock out
//! anybody. So nobody here ever waits longer than half a minute, however many
//! others are guessing:
//!
//! - A browser that signed in as this user before has a count of its own. What
//!   strangers do never slows it down.
//! - Strangers are counted by the network they come from. Whoever guesses from
//!   the owner's own network can make them wait, and nobody else can.
//! - And by account, for many computers at once. That is only against a flood.
//!
//! What makes guessing hopeless is something else: after a few wrong codes from
//! an app it takes two in a row. See [`authenticator`](crate::authenticator).
//! Passkeys are not counted, because there is nothing to guess.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A count is forgotten after this long without a wrong try.
const FORGET: Duration = Duration::from_secs(3600);
/// How many counts there can be. Then the ones that waited longest go.
const MOST: usize = 50_000;

/// Whose tries are counted together.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Who {
    /// A browser that signed in as somebody before.
    Known(String),
    /// Everybody from one network.
    From(Network),
    /// Strangers from everywhere, on one account.
    Account(String),
}

/// Whoever has one address of the new kind has all that start the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Network(IpAddr);

impl From<IpAddr> for Network {
    fn from(address: IpAddr) -> Self {
        Self(match address.to_canonical() {
            IpAddr::V6(v6) => {
                let start = u128::from(v6) >> 64 << 64;
                IpAddr::V6(start.into())
            }
            v4 => v4,
        })
    }
}

impl Who {
    /// How many wrong tries are free, and the longest wait after that.
    fn rule(&self) -> (u32, Duration) {
        let (free, longest) = match self {
            Self::Known(_) => (10, 30),
            Self::From(_) => (30, 30),
            Self::Account(_) => (300, 1),
        };
        (free, Duration::from_secs(longest))
    }
}

#[derive(Debug, Clone, Copy)]
struct Count {
    wrong: u32,
    /// No further try before this.
    next: Instant,
    last: Instant,
}

/// Counts wrong tries.
#[derive(Default)]
pub(crate) struct Guard(Mutex<HashMap<Who, Count>>);

impl Guard {
    /// Asks for one try. It counts as wrong right away, so a thousand at the
    /// same moment are a thousand. Gives how long to wait if it is too soon, and
    /// then nothing is counted.
    pub(crate) fn may_try(&self, all: &[Who], now: Instant) -> Result<(), Duration> {
        let mut counts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let wait = all.iter().filter_map(|who| {
            let count = counts.get(who)?;
            let fresh = now.saturating_duration_since(count.last) < FORGET;
            let slow = count.wrong >= who.rule().0;
            (fresh && slow).then(|| count.next.saturating_duration_since(now))
        });
        if let Some(wait) = wait.max().filter(|wait| !wait.is_zero()) {
            return Err(wait);
        }
        if counts.len() + all.len() > MOST {
            forget(&mut counts, now);
        }
        for who in all {
            let (free, longest) = who.rule();
            let new = Count {
                wrong: 0,
                next: now,
                last: now,
            };
            let count = counts.entry(who.clone()).or_insert(new);
            if now.saturating_duration_since(count.last) >= FORGET {
                *count = new;
            }
            count.wrong = count.wrong.saturating_add(1);
            count.last = now;
            if let Some(over) = count.wrong.checked_sub(free) {
                let wait = Duration::from_secs(1 << over.min(20));
                count.next = now + wait.min(longest);
            }
        }
        Ok(())
    }

    /// The try was right. What was counted only for this person starts again.
    /// The others only lose this one try, or signing in as yourself would buy
    /// new guesses on somebody else.
    pub(crate) fn was_right(&self, all: &[Who]) {
        let mut counts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for who in all {
            match who {
                Who::Known(_) => {
                    counts.remove(who);
                }
                Who::From(_) | Who::Account(_) => {
                    if let Some(count) = counts.get_mut(who) {
                        count.wrong = count.wrong.saturating_sub(1);
                    }
                }
            }
        }
    }
}

/// Fills in random bytes that nobody can guess.
pub(crate) fn fill(bytes: &mut [u8]) -> nbk_core::Result<()> {
    let wrong = |e| nbk_core::Error::broken(format!("the system gave no random numbers: {e}"));
    getrandom::fill(bytes).map_err(wrong)
}

/// Makes room: everything old, and if that is not enough the older half.
fn forget(counts: &mut HashMap<Who, Count>, now: Instant) {
    counts.retain(|_, count| now.saturating_duration_since(count.last) < FORGET);
    if counts.len() > MOST / 2 {
        let mut times: Vec<Instant> = counts.values().map(|count| count.last).collect();
        times.sort_unstable();
        let middle = times[times.len() / 2];
        counts.retain(|_, count| count.last > middle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(text: &str) -> Network {
        text.parse::<IpAddr>().unwrap().into()
    }

    fn stranger(user: &str, from: &str) -> [Who; 2] {
        [Who::From(network(from)), Who::Account(user.into())]
    }

    /// How many guesses get through in a day from someone who never rests.
    fn in_a_day(guard: &Guard, start: Instant, who: impl Fn(u32) -> Vec<Who>) -> u32 {
        let (mut now, mut done) = (start, 0);
        while now < start + Duration::from_secs(24 * 3600) {
            match guard.may_try(&who(done), now) {
                Ok(()) => done += 1,
                Err(wait) => now += wait,
            }
        }
        done
    }

    #[test]
    fn one_computer_is_slow() {
        let guard = Guard::default();
        let sam = |_| stranger("sam", "10.0.0.1").to_vec();
        let done = in_a_day(&guard, Instant::now(), sam);
        assert!((30..3000).contains(&done), "{done}");
    }

    #[test]
    fn many_computers_get_no_flood_through() {
        let guard = Guard::default();
        let from = |n: u32| IpAddr::from(n.to_be_bytes()).to_string();
        let sam = |n| stranger("sam", &from(n + (10 << 24))).to_vec();
        let done = in_a_day(&guard, Instant::now(), sam);
        assert!(done < 90_000, "{done}");
    }

    #[test]
    fn nobody_waits_longer_than_half_a_minute() {
        let (guard, now) = (Guard::default(), Instant::now());
        for n in 0..5000_u32 {
            let from = IpAddr::from((n + (10 << 24)).to_be_bytes()).to_string();
            let _ = guard.may_try(&stranger("sam", &from), now);
            let _ = guard.may_try(&stranger("sam", "192.168.0.9"), now);
        }
        // At once from a browser that was there before.
        assert_eq!(guard.may_try(&[Who::Known("laptop".into())], now), Ok(()));
        // Within a second from a new one, and later from where the guesses come.
        for (from, longest) in [("192.168.0.7", 1), ("192.168.0.9", 30)] {
            let new = stranger("sam", from);
            let wait = guard.may_try(&new, now).expect_err("somebody is guessing");
            assert!(wait <= Duration::from_secs(longest), "{from}: {wait:?}");
            assert_eq!(guard.may_try(&new, now + wait), Ok(()));
        }
        // Nobody else notices.
        assert_eq!(guard.may_try(&stranger("dana", "192.168.0.8"), now), Ok(()));
    }

    #[test]
    fn signing_in_as_yourself_buys_no_guesses() {
        let (guard, now) = (Guard::default(), Instant::now());
        let mut got = 0;
        for n in 0..500 {
            let own = stranger("mallory", "10.0.0.1");
            if guard.may_try(&own, now).is_ok() {
                guard.was_right(&own);
            }
            let other = stranger(&format!("user{n}"), "10.0.0.1");
            got += u32::from(guard.may_try(&other, now).is_ok());
        }
        assert!(got <= 31, "{got}");
    }

    #[test]
    fn a_few_mistakes_cost_nothing_and_are_forgotten() {
        let (guard, now) = (Guard::default(), Instant::now());
        let sam = [Who::Known("sam's laptop".into())];
        for _ in 0..9 {
            assert_eq!(guard.may_try(&sam, now), Ok(()));
        }
        guard.was_right(&sam);
        for _ in 0..10 {
            assert_eq!(guard.may_try(&sam, now), Ok(()));
        }
        assert!(guard.may_try(&sam, now).is_err());
        assert_eq!(guard.may_try(&sam, now + FORGET), Ok(()));
    }

    #[test]
    fn counting_never_fills_the_memory() {
        let (guard, now) = (Guard::default(), Instant::now());
        for n in 0..60_000_u32 {
            let who = [Who::Account(n.to_string())];
            let _ = guard.may_try(&who, now + Duration::from_micros(n.into()));
        }
        assert!(guard.0.lock().unwrap().len() <= MOST);
    }

    #[test]
    fn addresses_that_belong_together() {
        assert_eq!(network("2001:db8::1"), network("2001:db8::ffff:1"));
        assert_ne!(network("2001:db8::1"), network("2001:db8:0:1::1"));
        assert_eq!(network("::ffff:10.0.0.1"), network("10.0.0.1"));
    }
}
