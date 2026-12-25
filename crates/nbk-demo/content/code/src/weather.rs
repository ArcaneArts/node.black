//! The wind decides once, at seven in the morning.

/// Above this force nobody rows.
pub const CLOSE_ABOVE: f32 = 5.0;

/// What the station on the breakwater says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub force: f32,
}

/// Whether today is on.
pub fn is_on(reading: Option<Reading>) -> bool {
    // No answer is not good weather.
    reading.is_some_and(|reading| reading.force <= CLOSE_ABOVE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_station_closes_the_day() {
        assert!(is_on(Some(Reading { force: 3.0 })));
        assert!(!is_on(Some(Reading { force: 6.0 })));
        assert!(!is_on(None));
    }
}
