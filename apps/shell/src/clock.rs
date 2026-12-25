//! The time on this device, for notices.

use nbk_desktop::Clock;

/// What the clock on the wall says.
pub(crate) fn now() -> Clock {
    let now = jiff::Zoned::now();
    Clock {
        now: now.timestamp().as_millisecond(),
        minutes: u16::try_from(i32::from(now.hour()) * 60 + i32::from(now.minute())).unwrap_or(0),
        day: now.weekday().to_monday_zero_offset().unsigned_abs(),
    }
}

/// A moment in words.
pub(crate) fn moment(at: i64) -> String {
    let at = jiff::Timestamp::from_millisecond(at).unwrap_or_default();
    let at = at.to_zoned(jiff::tz::TimeZone::system());
    at.strftime("%-d %b, %H:%M").to_string()
}
