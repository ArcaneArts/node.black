//! Who came before. Somebody new, of whom nobody says that they may send for their
//! domain, is asked to come again in a minute. Every real mail server does, and
//! most programs that send junk do not.
//!
//! It is only in memory. After a restart somebody waits a minute once more.

use super::{Limits, network};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long somebody may take to come again.
const LATEST: Duration = Duration::from_secs(2 * 24 * 60 * 60);
/// How long somebody who did is known.
const KNOWN: Duration = Duration::from_secs(35 * 24 * 60 * 60);
const HOUR: Duration = Duration::from_secs(60 * 60);
/// How many are remembered. After that, those who never came again are forgotten.
const MOST: usize = 100_000;

type Three = (IpAddr, String, String);

#[derive(Default)]
struct Seen {
    /// Who was asked to come again, and when that was.
    waiting: HashMap<Three, Instant>,
    /// Networks that did.
    known: HashMap<IpAddr, Instant>,
    /// Letters of each network in this hour, and how many bytes were in them.
    hourly: HashMap<IpAddr, (Instant, usize, usize)>,
}

pub(super) struct Gray {
    limits: Limits,
    seen: Mutex<Seen>,
}

impl Gray {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            seen: Mutex::default(),
        }
    }

    /// Whether somebody has to come again before we take a letter from them.
    pub fn waits(&self, ip: IpAddr, from: &str, to: &str, now: Instant) -> bool {
        let Some(pause) = self
            .limits
            .gray
            .filter(|_| !ip.to_canonical().is_loopback())
        else {
            return false;
        };
        let network = network(ip);
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let since = |then: &Instant| now.saturating_duration_since(*then);
        if seen
            .known
            .get(&network)
            .is_some_and(|then| since(then) < KNOWN)
        {
            seen.known.insert(network, now);
            return false;
        }
        if seen.waiting.len() >= MOST {
            seen.waiting.retain(|_, then| since(then) < LATEST);
            if seen.waiting.len() >= MOST {
                seen.waiting.clear();
            }
        }
        if seen.known.len() >= MOST {
            seen.known.clear();
        }
        let three = (network, from.to_owned(), to.to_owned());
        let first = *seen.waiting.entry(three.clone()).or_insert(now);
        match since(&first) {
            waited if waited < pause => true,
            waited if waited < LATEST => {
                seen.waiting.remove(&three);
                seen.known.insert(network, now);
                false
            }
            _ => {
                seen.waiting.insert(three, now);
                true
            }
        }
    }

    /// Counts a letter. Says no if a network sent too many in this hour.
    pub fn counts(&self, ip: IpAddr, now: Instant) -> bool {
        if ip.to_canonical().is_loopback() {
            return true;
        }
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.hourly.len() >= MOST {
            seen.hourly
                .retain(|_, (then, ..)| now.saturating_duration_since(*then) < HOUR);
            if seen.hourly.len() >= MOST {
                seen.hourly.clear();
            }
        }
        let new = (now, 0, 0);
        let hour = seen.hourly.entry(network(ip)).or_insert(new);
        if now.saturating_duration_since(hour.0) >= HOUR {
            *hour = new;
        }
        hour.1 += 1;
        hour.1 <= self.limits.hourly && hour.2 <= self.limits.hourly_bytes
    }

    /// Notes how large a letter was that came in.
    pub fn took(&self, ip: IpAddr, bytes: usize) {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(hour) = seen.hourly.get_mut(&network(ip)) {
            hour.2 = hour.2.saturating_add(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn somebody_new_comes_twice_and_then_never_waits() {
        let gray = Gray::new(Limits::default());
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let (one, next, far): (IpAddr, IpAddr, IpAddr) = (
            "192.0.2.1".parse().unwrap(),
            "192.0.2.77".parse().unwrap(),
            "198.51.100.1".parse().unwrap(),
        );
        assert!(gray.waits(one, "a@x.test", "sam@y.test", start));
        // Not by asking again and again.
        assert!(gray.waits(one, "a@x.test", "sam@y.test", later(30)));
        assert!(gray.waits(far, "a@x.test", "sam@y.test", later(70)));
        // From another server of the same sender, as large ones do.
        assert!(!gray.waits(next, "a@x.test", "sam@y.test", later(70)));
        assert!(!gray.waits(one, "b@z.test", "lee@y.test", later(71)));
        assert!(!gray.waits("127.0.0.1".parse().unwrap(), "", "sam@y.test", start));
        // Too late counts as new.
        assert!(gray.waits(far, "a@x.test", "sam@y.test", later(4 * 24 * 3600)));
    }

    #[test]
    fn one_network_sends_only_so_many() {
        let limits = Limits {
            hourly: 3,
            ..Limits::default()
        };
        let (gray, start) = (Gray::new(limits), Instant::now());
        let ip = "2001:db8::1".parse().unwrap();
        let other = "2001:db8:0:1::1".parse().unwrap();
        let all: Vec<_> = (0..4).map(|_| gray.counts(ip, start)).collect();
        assert_eq!(all, [true, true, true, false]);
        assert!(gray.counts(other, start));
        assert!(gray.counts(ip, start + HOUR));
        gray.took(ip, 2 << 30);
        assert!(!gray.counts(ip, start + HOUR), "too much in few letters");
        assert!(gray.counts(ip, start + HOUR * 2));
    }
}
