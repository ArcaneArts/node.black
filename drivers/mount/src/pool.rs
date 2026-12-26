//! Connections that wait for the next question. Signing in over SSH takes longer
//! than most of what is asked afterwards.
//!
//! Nothing depends on one being here. It is only taken if it was used a moment ago,
//! and whoever finds it broken opens a new one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How many wait for each folder.
const EACH: usize = 3;
/// How long one waits. Many servers hang up after a minute or a few.
const STAYS: Duration = Duration::from_secs(45);

/// Each with the moment since when it waits.
type Waiting<T> = HashMap<String, Vec<(Instant, T)>>;

pub struct Pool<T>(Arc<Mutex<Waiting<T>>>);

impl<T> Clone for Pool<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Default for Pool<T> {
    fn default() -> Self {
        Self(Arc::default())
    }
}

impl<T: Send + 'static> Pool<T> {
    fn hold(&self) -> std::sync::MutexGuard<'_, Waiting<T>> {
        self.0.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    /// One that was used a moment ago, the last one first.
    pub fn take(&self, key: &str) -> Option<T> {
        let mut all = self.hold();
        let waiting = all.get_mut(key)?;
        waiting.retain(|(since, _)| since.elapsed() < STAYS);
        waiting.pop().map(|(_, one)| one)
    }

    /// Hangs up on all of them.
    pub fn clear(&self) {
        let all = std::mem::take(&mut *self.hold());
        drop(all);
    }

    /// Lets one wait that is ready for the next question.
    pub fn give(&self, key: &str, one: T) {
        {
            let mut all = self.hold();
            let waiting = all.entry(key.to_owned()).or_default();
            if waiting.len() >= EACH {
                return;
            }
            waiting.push((Instant::now(), one));
        }
        // Hangs up after a while, also if nobody asks anything again.
        let this = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(STAYS + Duration::from_millis(100)).await;
            this.hold().retain(|_, waiting| {
                waiting.retain(|(since, _)| since.elapsed() < STAYS);
                !waiting.is_empty()
            });
        });
    }
}
