//! How much somebody without an account can send with a link, such as answers to a
//! form and the files in them.
//!
//! Anybody can have a link, and send whatever they like as often as they like. So it
//! is counted by the network it comes from, for an hour. That is enough for an
//! office full of people behind one address, and too little to fill a disk.

use crate::guard::Network;
use crate::reply::Fail;
use axum::http::StatusCode;
use nbk_core::Error;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The largest file, in bytes. The core holds on to the same.
pub(crate) const LARGEST: usize = 25 * 1024 * 1024;
/// How long things are counted together.
const HOUR: Duration = Duration::from_secs(3600);
/// From one network in that time.
const ANSWERS: u32 = 120;
const FILES: u32 = 200;
const BYTES: u64 = 1024 * 1024 * 1024;
/// How many networks are remembered. Then the ones that began first go.
const MOST: usize = 50_000;

#[derive(Debug, Clone, Copy)]
struct Count {
    since: Instant,
    answers: u32,
    files: u32,
    bytes: u64,
}

/// Why a file is not taken.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum No {
    /// It has to say how long it is.
    Length,
    TooLarge,
    /// Too much already. How long to wait.
    Wait(Duration),
}

impl No {
    pub(crate) fn fail(self) -> Fail {
        match self {
            Self::Wait(wait) => Fail::wait(wait),
            Self::Length => {
                let error = Error::bad_input("content-length", "has to be there");
                Fail::with(error, StatusCode::LENGTH_REQUIRED)
            }
            Self::TooLarge => {
                let error = Error::bad_input("bytes", "can be 25 MB at most");
                Fail::with(error, StatusCode::PAYLOAD_TOO_LARGE)
            }
        }
    }
}

/// Counts what comes from strangers.
#[derive(Default)]
pub(crate) struct Strangers(Mutex<HashMap<Network, Count>>);

impl Strangers {
    fn count<T>(&self, from: Network, now: Instant, then: impl FnOnce(&mut Count) -> T) -> T {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() >= MOST && !all.contains_key(&from) {
            all.retain(|_, count| now.saturating_duration_since(count.since) < HOUR);
            if all.len() >= MOST {
                let mut times: Vec<Instant> = all.values().map(|count| count.since).collect();
                times.sort_unstable();
                let middle = times[times.len() / 2];
                all.retain(|_, count| count.since > middle);
            }
        }
        let new = Count {
            since: now,
            answers: 0,
            files: 0,
            bytes: 0,
        };
        let count = all.entry(from).or_insert(new);
        if now.saturating_duration_since(count.since) >= HOUR {
            *count = new;
        }
        then(count)
    }

    /// Asks for one answer. It counts right away, so a thousand at the same moment
    /// are a thousand. Gives how long to wait if that is too many.
    pub(crate) fn may_answer(&self, from: Network, now: Instant) -> Result<(), Duration> {
        self.count(from, now, |count| {
            if count.answers >= ANSWERS {
                return Err((count.since + HOUR).saturating_duration_since(now));
            }
            count.answers += 1;
            Ok(())
        })
    }

    /// It was only a look, or it was refused.
    pub(crate) fn was_nothing(&self, from: Network) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = all.get_mut(&from) {
            count.answers = count.answers.saturating_sub(1);
        }
    }

    /// Asks for one file of so many bytes, before any of it is read.
    pub(crate) fn may_send(
        &self,
        from: Network,
        bytes: Option<u64>,
        now: Instant,
    ) -> Result<(), No> {
        let bytes = bytes.ok_or(No::Length)?;
        if bytes > LARGEST as u64 {
            return Err(No::TooLarge);
        }
        self.count(from, now, |count| {
            if count.files >= FILES || count.bytes + bytes > BYTES {
                return Err(No::Wait(
                    (count.since + HOUR).saturating_duration_since(now),
                ));
            }
            count.files += 1;
            count.bytes += bytes;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    fn from(text: &str) -> Network {
        text.parse::<IpAddr>().unwrap().into()
    }

    #[test]
    fn one_address_can_only_send_so_much_in_an_hour() {
        let (all, now) = (Strangers::default(), Instant::now());
        let (one, other) = (from("10.0.0.1"), from("10.0.0.2"));
        for _ in 0..ANSWERS {
            assert_eq!(all.may_answer(one, now), Ok(()));
        }
        let later = now + Duration::from_secs(600);
        let wait = all.may_answer(one, later).unwrap_err();
        assert_eq!(wait, Duration::from_secs(3000));
        assert_eq!(all.may_answer(other, later), Ok(()));
        // What was only a look does not count.
        all.was_nothing(one);
        assert_eq!(all.may_answer(one, later), Ok(()));
        assert!(all.may_answer(one, later).is_err());
        assert_eq!(all.may_answer(one, now + HOUR), Ok(()));
    }

    #[test]
    fn files_are_counted_before_they_are_read() {
        let (all, now) = (Strangers::default(), Instant::now());
        let one = from("2001:db8::1");
        assert_eq!(all.may_send(one, None, now), Err(No::Length));
        assert_eq!(
            all.may_send(one, Some(LARGEST as u64 + 1), now),
            Err(No::TooLarge)
        );
        let mut sent = 0;
        while all
            .may_send(from("2001:db8::2"), Some(LARGEST as u64), now)
            .is_ok()
        {
            sent += LARGEST as u64;
        }
        // Both addresses are one network.
        assert!(sent <= BYTES && sent > BYTES / 2, "{sent}");
        assert!(matches!(
            all.may_send(one, Some(LARGEST as u64), now),
            Err(No::Wait(_))
        ));
    }

    #[test]
    fn counting_never_fills_the_memory() {
        let (all, now) = (Strangers::default(), Instant::now());
        for n in 0..60_000_u32 {
            let from = IpAddr::from(n.to_be_bytes()).into();
            let _ = all.may_answer(from, now + Duration::from_micros(n.into()));
        }
        assert!(all.0.lock().unwrap().len() <= MOST);
    }
}
