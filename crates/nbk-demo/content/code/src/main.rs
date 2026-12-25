//! The booking service of Tidewater.

mod slots;

use slots::Slots;

fn main() {
    let slots = Slots::for_a_month();
    println!("{} slots are free", slots.free().count());
}
