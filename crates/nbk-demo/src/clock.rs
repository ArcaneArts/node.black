//! A clock that can stand still in the past.

use nbk_core::Time;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The time of the organization. While it is being filled, that is whenever the
/// next thing happened. After that it is the real time.
///
/// Every clone is the same clock.
#[derive(Clone, Default)]
pub struct Clock(Arc<AtomicI64>);

/// Stands for the real time.
const REAL: i64 = 0;

impl Clock {
    /// A clock that shows the real time.
    pub fn new() -> Self {
        Self::default()
    }

    /// The time on it, in milliseconds since 1970.
    pub fn now(&self) -> Time {
        match self.0.load(Ordering::SeqCst) {
            REAL => real(),
            set => set,
        }
    }

    /// The same as a function, for [`Setup`](nbk_tree::Setup).
    pub fn tells(&self) -> Arc<dyn Fn() -> Time + Send + Sync> {
        let clock = self.clone();
        Arc::new(move || clock.now())
    }

    pub(crate) fn set(&self, to: Time) {
        self.0.store(to, Ordering::SeqCst);
    }

    pub(crate) fn set_real(&self) {
        self.set(REAL);
    }

    /// Back to the real time once this is dropped, however the filling ended.
    pub(crate) fn borrow(&self) -> Borrowed<'_> {
        Borrowed(self)
    }
}

pub(crate) struct Borrowed<'a>(&'a Clock);

impl Drop for Borrowed<'_> {
    fn drop(&mut self) {
        self.0.set(REAL);
    }
}

fn real() -> Time {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as i64)
}
