//! Who may have what at this moment.
//!
//! A permit is no right. As long as anything goes to somebody, the server is asked
//! again and again whether they may still have it, and each yes counts for less than
//! a second. If it says no, or nothing, nothing more goes out. So access that was
//! taken away is gone here as well, a moment later at most, also if this computer
//! lost its connection, or slept.

use crate::clock;
use nbk_core::op::{Answer, MayGive, Op};
use nbk_core::{Allowed, Error, Request, Shown};
use nbk_driver::Blob;
use nbk_sync::Server;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, Semaphore, watch};
use tokio::time::{sleep, timeout};

/// How long a yes counts, from the moment the server looked.
pub(crate) const COUNTS: Duration = Duration::from_millis(900);
/// How often it is asked. Without waiting for the answer to the last time, because on
/// a slow line that takes longer than this.
const OFTEN: Duration = Duration::from_millis(200);
/// How many of those can be on their way at once.
const ASKING: usize = 8;
/// How long the clock of the server is remembered. Two clocks never go at quite the
/// same pace.
const MINUTE: Duration = Duration::from_secs(60);

fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn millis(at: Duration) -> i64 {
    i64::try_from(at.as_millis()).unwrap_or(i64::MAX)
}

/// Finds out how old an answer is.
///
/// The server says when it looked, by a clock of its own. It looked after we asked.
/// So its clock is behind ours by at least as much as there was between asking and
/// what it said, and the largest of those is the closest to the truth. An answer that
/// was held up on its way back is found out like that, and one that was only asked
/// slowly still counts for as long as it should. It is never taken for newer than it
/// is.
#[derive(Default)]
struct Fresh {
    run: String,
    /// In this minute, and in the one before.
    behind: [Option<i64>; 2],
    since: Duration,
}

impl Fresh {
    /// Until when an answer counts, by our clock.
    fn until(&mut self, answer: &Allowed, asked: Duration) -> Duration {
        let at = i64::try_from(answer.at).unwrap_or(0);
        if self.run != answer.run {
            // It was started again, and so was its clock.
            self.run.clone_from(&answer.run);
            self.behind = [None, None];
            self.since = asked;
        }
        if asked.saturating_sub(self.since) > MINUTE {
            self.behind = [None, self.behind[0]];
            self.since = asked;
        }
        let least = millis(asked).saturating_sub(at);
        let now = &mut self.behind[0];
        *now = Some(now.map_or(least, |now| now.max(least)));
        let behind = self.behind.iter().flatten().max().copied();
        let looked = at.saturating_add(behind.unwrap_or(least));
        Duration::from_millis(u64::try_from(looked).unwrap_or(0)) + COUNTS
    }
}

/// What is known about one of those who want something.
#[derive(Clone, Default)]
struct Yes {
    blob: Option<Blob>,
    until: Duration,
    /// The server said no. That stays, whatever arrives late.
    over: bool,
}

#[derive(Default)]
struct All {
    fresh: Fresh,
    going: HashMap<u64, (Shown, watch::Sender<Yes>)>,
    next: u64,
}

/// Everybody who gets something from this computer.
pub(crate) struct Leases {
    server: Arc<dyn Server>,
    all: Mutex<All>,
    new: Notify,
    asking: Arc<Semaphore>,
    /// Rings if the server does not know this computer any more.
    pub out: Notify,
}

/// What one of them may have, for as long as somebody holds this.
pub(crate) struct Lease {
    of: Arc<Leases>,
    id: u64,
    now: watch::Receiver<Yes>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        hold(&self.of.all).going.remove(&self.id);
    }
}

impl Leases {
    pub fn new(server: Arc<dyn Server>) -> Arc<Self> {
        Arc::new(Self {
            server,
            all: Mutex::default(),
            new: Notify::new(),
            asking: Arc::new(Semaphore::new(ASKING)),
            out: Notify::new(),
        })
    }

    /// Somebody came with a permit. Whether it is worth anything, the server says.
    pub fn show(self: &Arc<Self>, shown: Shown) -> Lease {
        let (tell, now) = watch::channel(Yes::default());
        let mut all = hold(&self.all);
        let id = all.next;
        all.next += 1;
        all.going.insert(id, (shown, tell));
        drop(all);
        self.new.notify_one();
        let of = self.clone();
        Lease { of, id, now }
    }

    /// Asks the server for as long as there is anybody. Ends when it is dropped.
    pub async fn keep_asking(self: Arc<Self>) {
        loop {
            if hold(&self.all).going.is_empty() {
                self.new.notified().await;
            }
            self.ask();
            tokio::select! {
                () = sleep(OFTEN) => {}
                // Whoever just came does not wait for the next time.
                () = self.new.notified() => {}
            }
        }
    }

    fn ask(self: &Arc<Self>) {
        let shown: Vec<(u64, Shown)> = {
            let all = hold(&self.all);
            let going = all
                .going
                .iter()
                .filter(|(_, (_, tell))| !tell.borrow().over);
            going.map(|(id, (shown, _))| (*id, shown.clone())).collect()
        };
        if shown.is_empty() {
            return;
        }
        // The server does not answer. What it said before runs out by itself.
        let Ok(turn) = self.asking.clone().try_acquire_owned() else {
            return;
        };
        let it = self.clone();
        tokio::task::spawn_blocking(move || {
            let _turn = turn;
            // The server takes no more than this at once.
            for some in shown.chunks(64) {
                let permits = some.iter().map(|(_, shown)| shown.clone()).collect();
                let asked = clock::now();
                let answer = it.server.run(Request::from(Op::from(MayGive { permits })));
                it.hear(some, asked, answer);
            }
        });
    }

    fn hear(&self, some: &[(u64, Shown)], asked: Duration, answer: Result<Answer, Error>) {
        let mut all = hold(&self.all);
        let said = match answer {
            Ok(Answer::MayGive(said)) => said,
            // This computer is nobody any more.
            Err(Error::SignedOut | Error::CutOff) => {
                for (_, tell) in all.going.values() {
                    tell.send_modify(|now| now.over = true);
                }
                self.out.notify_one();
                return;
            }
            // Nobody knows. That is no yes.
            _ => return,
        };
        let until = all.fresh.until(&said, asked);
        let each = some.iter().zip(said.permits.into_iter().map(Some));
        for ((id, _), blob) in each {
            let Some((_, tell)) = all.going.get(id) else {
                continue;
            };
            tell.send_modify(|now| match blob.flatten() {
                Some(blob) => {
                    now.until = now.until.max(until);
                    now.blob = Some(blob);
                }
                None => now.over = true,
            });
        }
    }
}

impl Lease {
    /// Whether they may have it right now.
    pub fn counts(&self) -> bool {
        let now = self.now.borrow();
        !now.over && now.blob.is_some() && clock::now() < now.until
    }

    /// Waits for a yes that counts, but not for long. Gives what they may have.
    pub async fn yes(&mut self, patience: Duration) -> Option<Blob> {
        let wait = async {
            loop {
                if self.now.borrow_and_update().over {
                    return None;
                }
                if self.counts() {
                    return self.now.borrow().blob.clone();
                }
                self.now.changed().await.ok()?;
            }
        };
        timeout(patience, wait).await.ok()?
    }

    /// Comes back when they may not have it any more, as far as anybody knows.
    pub async fn ends(&self) {
        while self.counts() {
            let left = self.now.borrow().until.saturating_sub(clock::now());
            // A no is there before that.
            let mut now = self.now.clone();
            let _ = timeout(left, now.wait_for(|now| now.over)).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(run: &str, at: u64) -> Allowed {
        Allowed {
            run: run.into(),
            at,
            permits: vec![],
        }
    }

    fn ms(all: u64) -> Duration {
        Duration::from_millis(all)
    }

    #[test]
    fn a_yes_counts_from_when_the_server_looked() {
        let mut fresh = Fresh::default();
        // Its clock is 10 seconds behind ours. The first question took 20 ms there.
        assert_eq!(
            fresh.until(&said("a", 5_020), ms(15_000)),
            ms(15_000) + COUNTS
        );
        // This one took a second to get there, and it counts from then on.
        assert_eq!(
            fresh.until(&said("a", 7_000), ms(16_000)),
            ms(16_980) + COUNTS
        );
        // This one was quicker than any before, so we know better.
        assert_eq!(
            fresh.until(&said("a", 8_001), ms(18_000)),
            ms(18_000) + COUNTS
        );
        assert_eq!(
            fresh.until(&said("a", 9_000), ms(18_500)),
            ms(18_999) + COUNTS
        );
    }

    #[test]
    fn a_server_that_was_started_again_has_a_new_clock() {
        let mut fresh = Fresh::default();
        fresh.until(&said("a", 500_000), ms(600_000));
        assert_eq!(
            fresh.until(&said("b", 10), ms(601_000)),
            ms(601_000) + COUNTS
        );
        // An answer from before that arrives now is not taken for a new one.
        assert_eq!(
            fresh.until(&said("a", 500_100), ms(600_100)),
            ms(600_100) + COUNTS
        );
    }

    /// With two clocks that do not go at the same pace, and answers that take any time
    /// in both directions, no yes ever counts for longer than it should.
    #[test]
    fn it_is_never_taken_for_newer_than_it_is() {
        for pace in [0.999_9, 1.0, 1.000_1] {
            let mut fresh = Fresh::default();
            let mut dice = 7_u64;
            let mut roll = |most: u64| {
                dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                (dice >> 33) % most
            };
            let mut now = 1_000_000_u64;
            for _ in 0..20_000 {
                now += roll(400);
                let looks = now + roll(1500);
                let at = (looks as f64 * pace) as u64 - 900_000;
                let until = millis(fresh.until(&said("a", at), ms(now)));
                let most = (looks + 900) as i64;
                // Within two minutes, such clocks are apart by 12 milliseconds.
                assert!(until <= most + 14, "{until} is after {most} at {pace}");
            }
        }
    }
}
