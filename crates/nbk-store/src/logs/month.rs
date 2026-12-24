//! Which month a moment is in, in UTC.

use nbk_driver::Time;

const DAY: i64 = 24 * 60 * 60 * 1000;

/// Such as `2026-12`.
pub(super) fn month(at: Time) -> String {
    // Counted in years that start on the 1st of March, so the leap day comes
    // last. An era is 400 of those, which is always the same number of days.
    // https://howardhinnant.github.io/date_algorithms.html#civil_from_days
    let days = at.div_euclid(DAY) + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let from_march = (5 * day + 2) / 153;
    let month = if from_march < 10 {
        from_march + 3
    } else {
        from_march - 9
    };
    let year = era * 400 + year + i64::from(month <= 2);
    format!("{year:04}-{month:02}")
}

#[cfg(test)]
mod tests {
    use super::month;

    #[test]
    fn every_month_starts_and_ends_on_time() {
        // Counts days the slow way, over two leap year exceptions.
        let mut at = -2_208_988_800_000; // 1900-01-01
        for year in 1900..2101 {
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let february = if leap { 29 } else { 28 };
            let days = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
            for (i, days) in days.into_iter().enumerate() {
                let name = format!("{year}-{:02}", i + 1);
                let next = at + days * super::DAY;
                assert_eq!(month(at), name);
                assert_eq!(month(next - 1), name);
                at = next;
            }
        }
        assert_eq!(month(i64::MAX).len(), "292278994-08".len());
        month(i64::MIN);
    }
}
