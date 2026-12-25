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
/// How many editors a file remembers after everybody left. One that comes back
/// after so many others may send again what it sent before.
const EDITORS: usize = 2000;
/// The most changes an editor may send at once. It joins what was not sent yet
/// into one, so two are already unusual.
const AT_ONCE: usize = 100;
/// How much work it may be to move them over what others did meanwhile, in parts
/// of a change that are looked at. More than that is started again from the text,
/// and then there is nothing to move them over.
const WORK: usize = 4_000_000;
/// The most letters a text may grow to while people are in it.
const LONGEST: usize = 16 * 1024 * 1024;

/// What has been taken from one editor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    /// How many changes, ever.
    pub count: u64,
    /// Higher than that of every editor whose last change was before its own.
    pub turn: u64,
}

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
    /// What has been taken from each editor.
    pub accepted: BTreeMap<String, Taken>,
    /// Who changed something since it was saved, the last one last.
    pub by: Vec<String>,
    /// Whether the last one is somebody whose changes are saved
    /// [apart](Who::apart).
    #[serde(default)]
    pub apart: bool,
}

impl State {
    /// A file that somebody opened.
    pub fn new(
        session: String,
        bytes: &[u8],
        revision: i64,
        mut accepted: BTreeMap<String, Taken>,
    ) -> Self {
        let (text, form) = open(bytes);
        if accepted.len() > EDITORS {
            let mut turns: Vec<u64> = accepted.values().map(|taken| taken.turn).collect();
            turns.sort_unstable();
            let first = turns[turns.len() - EDITORS];
            accepted.retain(|_, taken| taken.turn >= first);
        }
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
            apart: false,
        }
    }

    /// Takes in one more change.
    pub fn add(&mut self, update: &Update) -> Result<(), Wrong> {
        self.text = update.change.apply(&self.text)?;
        self.form.follow(&update.change);
        self.version += 1;
        if !update.client.is_empty() {
            let last = self.accepted.values().map(|taken| taken.turn).max();
            let taken = self.accepted.entry(update.client.clone()).or_default();
            taken.count += 1;
            taken.turn = last.unwrap_or(0) + 1;
        }
        // An AI or a program has saved its own change already.
        if !update.client.is_empty() {
            self.by.retain(|by| *by != update.by);
            self.by.push(update.by.clone());
            self.apart = update.apart;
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
    /// The text would be too long.
    Long,
}

struct Seat {
    guest: Guest,
    can_write: bool,
}

/// The name of an editor here. Everybody in a text hears the names of the others,
/// so the one an editor gives itself proves nothing. The account does, because it
/// comes from the server.
pub fn editor_of(who: &Who, client: &str) -> String {
    let short: String = client.chars().take(64).collect();
    format!("{}/{short}", who.id)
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

    /// Lets somebody in. `seat` is their connection, and `client` comes from
    /// [`editor_of`].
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
            client: guest.client.clone(),
            session: self.state.session.clone(),
            version: self.state.version,
            revision: self.state.revision,
            text: missed.is_none().then(|| self.state.text.clone()),
            updates: missed.unwrap_or_default(),
            here: self.here(),
            can_write: *can_write,
            accepted: self
                .state
                .accepted
                .get(&guest.client)
                .map_or(0, |taken| taken.count),
        })
    }

    /// Lets somebody go.
    pub fn leave(&mut self, seat: u64) {
        self.seats.remove(&seat);
    }

    /// The seats this editor has already. It came back on a new connection, and
    /// what is still on its way in the old one would count as new changes.
    pub fn seats_of(&self, client: &str) -> Vec<u64> {
        let own = self
            .seats
            .iter()
            .filter(|(_, seat)| seat.guest.client == client);
        own.map(|(seat, _)| *seat).collect()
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

    /// Whether a change from this seat must not be saved together with what is
    /// not saved yet, because an AI made one of the two and somebody else the
    /// other.
    pub fn changes_hands(&self, seat: u64) -> bool {
        let (Some(seat), Some(last)) = (self.seats.get(&seat), self.state.by.last()) else {
            return false;
        };
        let who = &seat.guest.who;
        let apart = self.state.apart || who.apart;
        seat.can_write && apart && *last != who.id && !self.state.is_saved()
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
        let apart = guest.who.apart;
        if changes.len() > AT_ONCE {
            return Err(Refused::Lost);
        }
        let missed = self.since(version).ok_or(Refused::Lost)?;
        let parts = |change: &Change| change.parts();
        let own: usize = changes.iter().map(parts).sum();
        let others: usize = missed.iter().map(|update| parts(&update.change)).sum();
        // Every change of theirs goes over every one of ours, and back.
        let work = own * missed.len() + others * changes.len();
        if work > WORK {
            return Err(Refused::Lost);
        }
        let mut mine: VecDeque<Change> = changes.into();
        for theirs in missed {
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
            apart,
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
        if next.text.len() > LONGEST.max(self.state.text.len()) {
            return Err(Refused::Long);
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
            let apart = false;
            self.take(vec![Update {
                client,
                by,
                apart,
                change,
            }])?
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

#[cfg(test)]
mod tests {
    use super::*;

    fn who() -> Who {
        let (id, name) = ("sam".to_owned(), "Sam".to_owned());
        let apart = false;
        Who { id, name, apart }
    }

    #[test]
    fn a_file_remembers_the_latest_editors() {
        let mut state = State::new("one".to_owned(), b"", 1, BTreeMap::new());
        for editor in 0..EDITORS + 5 {
            let turn = editor as u64 + 1;
            let taken = Taken { count: 3, turn };
            state.accepted.insert(format!("editor {editor}"), taken);
        }
        let state = State::new("two".to_owned(), b"", 1, state.accepted);
        assert_eq!(state.accepted.len(), EDITORS);
        assert!(!state.accepted.contains_key("editor 4"));
        assert_eq!(state.accepted["editor 5"].count, 3);
    }

    #[test]
    fn a_text_does_not_grow_without_end() {
        let mut room = Room::new(
            State::new("one".to_owned(), b"", 1, BTreeMap::new()),
            vec![],
        );
        room.join(1, "a".to_owned(), who(), true);
        let much = Change::between("", &"x".repeat(LONGEST + 1));
        assert_eq!(room.push(1, 0, vec![much]), Err(Refused::Long));
        assert_eq!(room.state.version, 0);
        let word = Change::between("", "word");
        assert_eq!(room.push(1, 0, vec![word]).map(|taken| taken.len()), Ok(1));
        assert_eq!(room.state.accepted["a"], Taken { count: 1, turn: 1 });
    }
}
