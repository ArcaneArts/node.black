//! One text that several people are in. No disk and no network: it is told what
//! happens and says what follows.

use crate::bytes::{Form, open};
use crate::say::{Guest, Tell, Update, Who};
use crate::{Change, Wrong, length};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// How many changes are kept for editors that were away for a moment. Others get
/// the whole text.
const KEPT: usize = 5000;

/// Everything about a text that has to survive the server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// This time of working on it.
    pub session: String,
    /// How many changes there have been.
    pub version: u64,
    /// The text now.
    pub text: String,
    /// The version of the file it grew from.
    pub revision: i64,
    /// The text of that.
    pub base: String,
    /// The version that was saved as `revision`.
    pub saved: u64,
    /// The rest of the file.
    pub form: Form,
    /// How many changes of each editor have been taken.
    pub accepted: BTreeMap<String, u64>,
    /// Who changed something since it was saved, the last one last.
    pub by: Vec<String>,
}

impl State {
    /// A file that somebody opened.
    pub fn new(
        session: String,
        bytes: &[u8],
        revision: i64,
        accepted: BTreeMap<String, u64>,
    ) -> Self {
        let (text, form) = open(bytes);
        Self {
            session,
            version: 0,
            base: text.clone(),
            text,
            revision,
            saved: 0,
            form,
            accepted,
            by: Vec::new(),
        }
    }

    /// Takes in one more change.
    pub fn add(&mut self, update: &Update) -> Result<(), Wrong> {
        self.text = update.change.apply(&self.text)?;
        self.form.follow(&update.change);
        self.version += 1;
        if !update.client.is_empty() {
            *self.accepted.entry(update.client.clone()).or_default() += 1;
        }
        // An AI or a program has saved its own change already.
        if !update.client.is_empty() {
            self.by.retain(|by| *by != update.by);
            self.by.push(update.by.clone());
        }
        Ok(())
    }

    /// The file as it should be now.
    pub fn bytes(&self) -> Vec<u8> {
        self.form.save(&self.text)
    }

    /// Whether the file has everything.
    pub fn is_saved(&self) -> bool {
        self.saved == self.version || self.text == self.base
    }
}

/// Why somebody's change was not taken.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// They may only read.
    Access,
    /// It does not fit the text. The editor has to start from the text again.
    Lost,
}

struct Seat {
    guest: Guest,
    can_write: bool,
}

/// A text and everybody in it.
pub struct Room {
    /// What is kept.
    pub state: State,
    /// The latest changes, up to the version now.
    updates: VecDeque<Update>,
    seats: BTreeMap<u64, Seat>,
}

impl Room {
    /// Goes on from a state, with the changes that led to it if they are known.
    pub fn new(state: State, updates: Vec<Update>) -> Self {
        Self {
            state,
            updates: updates.into(),
            seats: BTreeMap::new(),
        }
    }

    /// Lets somebody in. `seat` is their connection.
    pub fn join(&mut self, seat: u64, client: String, who: Who, can_write: bool) {
        let ranges = Vec::new();
        let guest = Guest {
            client,
            who,
            ranges,
        };
        self.seats.insert(seat, Seat { guest, can_write });
    }

    /// The answer to that. Somebody who was here a moment ago gets what they
    /// missed, and everybody else the text.
    pub fn welcome(&self, seat: u64, session: Option<&str>, version: u64) -> Option<Tell> {
        let Seat { guest, can_write } = self.seats.get(&seat)?;
        let known = session == Some(self.state.session.as_str());
        let missed = known.then(|| self.since(version)).flatten();
        Some(Tell::Welcome {
            session: self.state.session.clone(),
            version: self.state.version,
            revision: self.state.revision,
            text: missed.is_none().then(|| self.state.text.clone()),
            updates: missed.unwrap_or_default(),
            here: self.here(),
            can_write: *can_write,
            accepted: self.state.accepted.get(&guest.client).copied().unwrap_or(0),
        })
    }

    /// Lets somebody go.
    pub fn leave(&mut self, seat: u64) {
        self.seats.remove(&seat);
    }

    /// Whether nobody is here.
    pub fn is_empty(&self) -> bool {
        self.seats.is_empty()
    }

    /// Changes what somebody may do.
    pub fn allow(&mut self, seat: u64, can_write: bool) -> bool {
        match self.seats.get_mut(&seat) {
            Some(seat) if seat.can_write != can_write => {
                seat.can_write = can_write;
                true
            }
            _ => false,
        }
    }

    /// Everybody here and where they are.
    pub fn here(&self) -> Vec<Guest> {
        self.seats.values().map(|seat| seat.guest.clone()).collect()
    }

    fn since(&self, version: u64) -> Option<Vec<Update>> {
        let missed = usize::try_from(self.state.version.checked_sub(version)?).ok()?;
        let start = self.updates.len().checked_sub(missed)?;
        Some(self.updates.range(start..).cloned().collect())
    }

    /// Takes changes from somebody. They may be made for an older version, and
    /// some may have been taken before, when the answer did not arrive.
    ///
    /// The editor works out the same with the same steps, in `live/text.ts`.
    pub fn push(
        &mut self,
        seat: u64,
        version: u64,
        changes: Vec<Change>,
    ) -> Result<Vec<Update>, Refused> {
        let Seat { guest, can_write } = self.seats.get(&seat).ok_or(Refused::Lost)?;
        if !can_write {
            return Err(Refused::Access);
        }
        let (client, by) = (guest.client.clone(), guest.who.id.clone());
        let mut mine: VecDeque<Change> = changes.into();
        for theirs in self.since(version).ok_or(Refused::Lost)? {
            if theirs.client == client {
                mine.pop_front();
                continue;
            }
            let mut other = theirs.change;
            for change in &mut mine {
                let next = change.over(&other, false).map_err(|_| Refused::Lost)?;
                other = other.over(change, true).map_err(|_| Refused::Lost)?;
                *change = next;
            }
        }
        let update = |change| Update {
            client: client.clone(),
            by: by.clone(),
            change,
        };
        self.take(mine.into_iter().map(update).collect())
    }

    /// Takes in changes that fit the text as it is, all or none.
    fn take(&mut self, updates: Vec<Update>) -> Result<Vec<Update>, Refused> {
        if updates.is_empty() {
            return Ok(updates);
        }
        let mut next = self.state.clone();
        for update in &updates {
            next.add(update).map_err(|_| Refused::Lost)?;
        }
        self.state = next;
        for update in &updates {
            for seat in self.seats.values_mut() {
                let own = seat.guest.client == update.client;
                for (from, to) in &mut seat.guest.ranges {
                    *from = update.change.place(*from, own);
                    *to = update.change.place(*to, own);
                }
            }
        }
        self.updates.extend(updates.iter().cloned());
        let old = self.updates.len().saturating_sub(KEPT);
        self.updates.drain(..old);
        Ok(updates)
    }

    /// Where somebody's cursor is now.
    pub fn at(&mut self, seat: u64, version: u64, mut ranges: Vec<(usize, usize)>) -> bool {
        let Some(missed) = self.since(version) else {
            return false;
        };
        let most = length(&self.state.text);
        let Some(seat) = self.seats.get_mut(&seat) else {
            return false;
        };
        ranges.truncate(50);
        for update in missed {
            let own = update.client == seat.guest.client;
            for (from, to) in &mut ranges {
                *from = update.change.place(*from, own);
                *to = update.change.place(*to, own);
            }
        }
        for (from, to) in &mut ranges {
            (*from, *to) = ((*from).min(most), (*to).min(most));
        }
        let moved = seat.guest.ranges != ranges;
        seat.guest.ranges = ranges;
        moved
    }

    /// Somebody else wrote the file, such as an AI or another program. What they
    /// changed comes to everybody here as a change, and what was typed here and
    /// not saved yet stays.
    pub fn outside(
        &mut self,
        bytes: &[u8],
        revision: i64,
        by: &str,
    ) -> Result<Vec<Update>, Refused> {
        let (new, mut form) = open(bytes);
        let theirs = Change::between(&self.state.base, &new);
        let ours = Change::between(&self.state.base, &self.state.text);
        let change = theirs.over(&ours, false).map_err(|_| Refused::Lost)?;
        // The rest of the file is as they left it, with our words in it.
        form.follow(&ours.over(&theirs, true).map_err(|_| Refused::Lost)?);
        let updates = if change.is_nothing() {
            Vec::new()
        } else {
            let client = String::new();
            let by = by.to_owned();
            self.take(vec![Update { client, by, change }])?
        };
        self.state.form = form;
        self.state.base = new;
        self.state.revision = revision;
        if self.state.text == self.state.base {
            self.state.saved = self.state.version;
            self.state.by.clear();
        }
        Ok(updates)
    }

    /// The file has this state now.
    pub fn saved(&mut self, was: &State, revision: i64) {
        self.state.saved = was.version;
        self.state.revision = revision;
        self.state.base.clone_from(&was.text);
        if self.state.version == was.version {
            self.state.by.clear();
        }
    }
}
