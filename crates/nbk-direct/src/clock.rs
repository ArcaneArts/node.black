//! A clock that goes on while the computer sleeps.
//!
//! The one in Rust stands still meanwhile on a Mac and on Linux. A yes from the
//! server would then be as fresh after a night as it was before.

use std::time::Duration;

/// How long some moment in the past is ago. Only of use to compare two of them.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
pub(crate) fn now() -> Duration {
    use rustix::time::{ClockId, clock_gettime};
    // The two have it under different names.
    #[cfg(target_os = "linux")]
    let clock = ClockId::Boottime;
    #[cfg(target_vendor = "apple")]
    let clock = ClockId::Monotonic;
    let now = clock_gettime(clock);
    let seconds = u64::try_from(now.tv_sec).unwrap_or(0);
    Duration::new(seconds, u32::try_from(now.tv_nsec).unwrap_or(0))
}

/// The same. Here the usual one goes on.
#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
pub(crate) fn now() -> Duration {
    use std::sync::OnceLock;
    use std::time::Instant;
    static BEGAN: OnceLock<Instant> = OnceLock::new();
    BEGAN.get_or_init(Instant::now).elapsed()
}
