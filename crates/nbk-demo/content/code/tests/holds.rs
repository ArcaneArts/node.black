//! Two people, one boat.

use boathouse::holds::{HOLD, Holds, Refused};
use boathouse::slots::Slots;
use std::time::Instant;

const AT: u32 = 24 * 60 + 14 * 60;

#[test]
fn a_hold_that_ran_out_does_not_win() {
    let (mut slots, mut holds) = (Slots::for_a_month(), Holds::default());
    let start = Instant::now();
    // Jo picks the slot and is slow. Lee picks it after the ten minutes.
    let jo = holds.hold(&mut slots, AT, 7, start).unwrap();
    let late = start + HOLD;
    let lee = holds.hold(&mut slots, AT, 7, late).unwrap();
    assert_eq!(holds.finish(&mut slots, jo, "Jo", 1, late), Err(Refused::TooLate));
    assert_eq!(holds.finish(&mut slots, lee, "Lee", 1, late), Ok(()));
}
