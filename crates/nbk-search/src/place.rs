//! The number of a row in the index, which says when, where and which.
//!
//! ```text
//! 27 bits  the minute, since 1970
//! 26 bits  the node it belongs to
//! 10 bits  which of the things of that minute in that node
//! ```
//!
//! SQLite's text index goes through what it finds by this number. So the newest
//! come first without sorting, a time is a range, and whether somebody can open
//! something is known from the number alone, without reading a row.

use crate::map::Num;
use nbk_core::Time;

const MINUTE: Time = 60_000;
const MINUTES: i64 = 1 << 27;
pub(crate) const NUM_BITS: u32 = 26;
const SLOT_BITS: u32 = 10;

/// How many places there are in one minute of one node for its own text, and as
/// many again for what is in it.
pub(crate) const SLOTS: i64 = 1 << (SLOT_BITS - 1);

/// The number of a row.
pub(crate) type Place = i64;

/// The minute of a time. Everything before 1970 is in the first, and after the
/// year 2225 in the last.
pub(crate) fn minute(at: Time) -> i64 {
    at.div_euclid(MINUTE).clamp(0, MINUTES - 1)
}

/// The first place of a node in a minute, for its own text or for what is in it.
pub(crate) fn first(minute: i64, num: Num, own: bool) -> Place {
    let slot = if own { 0 } else { SLOTS };
    (minute << (NUM_BITS + SLOT_BITS)) | (i64::from(num) << SLOT_BITS) | slot
}

/// The minute after this one, if there is one.
pub(crate) fn later(minute: i64) -> Option<i64> {
    (minute + 1 < MINUTES).then_some(minute + 1)
}

/// The node of a place, and whether this is the node's own text.
pub(crate) fn node(place: Place) -> (Num, bool) {
    let num = (place >> SLOT_BITS) & ((1 << NUM_BITS) - 1);
    let slot = place & ((1 << SLOT_BITS) - 1);
    (num as Num, slot < SLOTS)
}

/// Every place from the minute of one time up to the minute of another.
pub(crate) fn range(from: Option<Time>, to: Option<Time>) -> (Place, Place) {
    let low = from.map_or(0, |at| first(minute(at), 0, true));
    let high = to.map_or(i64::MAX, |at| first(minute(at), 0, true) | LAST);
    (low, high)
}

/// Everything below the minute.
const LAST: i64 = (1 << (NUM_BITS + SLOT_BITS)) - 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_says_when_where_and_which() {
        let noon = 1_798_000_000_000;
        let place = first(minute(noon), 77, false) + 3;
        assert_eq!(node(place), (77, false));
        assert_eq!(node(first(minute(noon), 77, true) + 5), (77, true));
        assert!(first(minute(noon), 5, true) > first(minute(noon - MINUTE), 9, false));
        let (low, high) = range(Some(noon), Some(noon));
        assert!(low <= place && place <= high);
        let (low, _) = range(Some(noon + MINUTE), None);
        assert!(place < low);
        assert!(first(minute(i64::MAX), crate::map::MOST - 1, false) > 0);
        assert_eq!(minute(-5), 0);
        assert_eq!(later(MINUTES - 1), None);
    }
}
