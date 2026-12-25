//! A slot is held for ten minutes while somebody types their name.

use crate::slots::{Slots, State};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long somebody has to finish.
pub const HOLD: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    NoSuchSlot,
    Taken,
    TooLate,
}

/// The right to finish one booking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    at: u32,
    boat: u8,
    number: u64,
}

/// Who is typing right now, by slot and boat.
#[derive(Default)]
pub struct Holds {
    until: HashMap<(u32, u8), (Instant, u64)>,
    last: u64,
}

impl Holds {
    /// Holds a slot for whoever picked it.
    pub fn hold(&mut self, slots: &mut Slots, at: u32, boat: u8, now: Instant) -> Result<Held, Refused> {
        let slot = slots.find(at, boat).ok_or(Refused::NoSuchSlot)?;
        let held = self.until.get(&(at, boat)).is_some_and(|(until, _)| now < *until);
        if held || slot.state != State::Free {
            return Err(Refused::Taken);
        }
        self.last += 1;
        self.until.insert((at, boat), (now + HOLD, self.last));
        Ok(Held { at, boat, number: self.last })
    }

    /// Writes the name into the slot, if the hold is still the one that counts.
    pub fn finish(&mut self, slots: &mut Slots, held: Held, name: &str, people: u8, now: Instant) -> Result<(), Refused> {
        let key = (held.at, held.boat);
        match self.until.get(&key) {
            Some((until, number)) if *number == held.number && now < *until => {}
            _ => return Err(Refused::TooLate),
        }
        let slot = slots.find(held.at, held.boat).ok_or(Refused::NoSuchSlot)?;
        self.until.remove(&key);
        slot.state = State::Booked { name: name.to_owned(), people };
        Ok(())
    }
}
