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
}

/// Who is typing right now, by slot and boat.
#[derive(Default)]
pub struct Holds {
    until: HashMap<(u32, u8), Instant>,
}

impl Holds {
    /// Holds a slot for whoever picked it.
    pub fn hold(&mut self, slots: &mut Slots, at: u32, boat: u8, now: Instant) -> Result<(), Refused> {
        let slot = slots.find(at, boat).ok_or(Refused::NoSuchSlot)?;
        let held = self.until.get(&(at, boat)).is_some_and(|until| now < *until);
        if held || slot.state != State::Free {
            return Err(Refused::Taken);
        }
        self.until.insert((at, boat), now + HOLD);
        Ok(())
    }

    /// Writes the name into the slot.
    pub fn finish(&mut self, slots: &mut Slots, at: u32, boat: u8, name: &str, people: u8) -> Result<(), Refused> {
        let slot = slots.find(at, boat).ok_or(Refused::NoSuchSlot)?;
        self.until.remove(&(at, boat));
        slot.state = State::Booked { name: name.to_owned(), people };
        Ok(())
    }
}
