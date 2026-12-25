//! Every half hour somebody could row, whether it is taken or not.
//!
//! All slots of a month are made ahead, empty, and filled in. See the first
//! decision for why.

/// How long one row is, in minutes.
pub const LONG: u32 = 30;

/// Who has a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Free,
    Booked { name: String, people: u8 },
}

/// One boat for half an hour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    /// Minutes since the first of the month.
    pub starts: u32,
    pub boat: u8,
    pub state: State,
}

#[derive(Debug, Default)]
pub struct Slots {
    all: Vec<Slot>,
}

impl Slots {
    /// Four hours on three days a week, for two boats.
    pub fn for_a_month() -> Self {
        let mut all = Vec::new();
        for day in (0..28).filter(|day| matches!(day % 7, 1 | 3 | 5)) {
            for step in 0..8 {
                for boat in [6, 7] {
                    let starts = day * 24 * 60 + 14 * 60 + step * LONG;
                    all.push(Slot { starts, boat, state: State::Free });
                }
            }
        }
        Self { all }
    }

    pub fn free(&self) -> impl Iterator<Item = &Slot> {
        self.all.iter().filter(|slot| slot.state == State::Free)
    }

    pub fn find(&mut self, starts: u32, boat: u8) -> Option<&mut Slot> {
        self.all.iter_mut().find(|slot| slot.starts == starts && slot.boat == boat)
    }
}
