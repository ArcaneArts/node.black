//! Which states stay, and removing what only the others needed.

use crate::backup::{Backup, note_of};
use crate::packs::FULL;
use crate::sealed::{Kind, Name, about};
use crate::state::{Database, InFolder, It, State, blobs, lines};
use crate::stream::Stream;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;

/// What was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cleaned {
    /// How many states.
    pub states: u64,
    /// How many bytes were given back.
    pub bytes: u64,
    /// Things that states need and that cannot be read any more. If there are any,
    /// only states were removed and nothing else, because nobody can say what is
    /// still needed.
    pub missing: u64,
    /// Whoever signs in there may not remove anything, so everything stays.
    pub not_allowed: bool,
}

/// Which of these moments to keep: the last state of each of the last 24 hours, 31
/// days and 13 months that have one, and always the newest.
///
/// It counts hours, days and months that have a state, and not how long ago they
/// were. So a clock that was wrong once cannot make everything look too old.
pub fn kept(at: &[i64]) -> Vec<bool> {
    let mut order: Vec<usize> = (0..at.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(at[*i]));
    let mut keep = vec![false; at.len()];
    let month = |at: i64| {
        // Close enough to a month, and simple: 365.25 days in twelve parts.
        at.div_euclid(DAY * 1461 / 48)
    };
    let rules: [(usize, &dyn Fn(i64) -> i64); 3] = [
        (24, &|at| at.div_euclid(HOUR)),
        (31, &|at| at.div_euclid(DAY)),
        (13, &month),
    ];
    for (many, of) in rules {
        let mut seen = HashSet::new();
        for i in &order {
            if seen.len() < many && seen.insert(of(at[*i])) {
                keep[*i] = true;
            }
        }
    }
    keep
}

/// Everything that is needed for some states.
#[derive(Default)]
pub(crate) struct Needed {
    pub names: HashSet<Name>,
    /// Pieces that are needed and cannot be read, and for what.
    pub missing: Vec<String>,
}

impl Backup {
    /// Removes states that are not [`kept`], and pieces that nothing needs any more.
    /// `now` is the time in milliseconds since 1970.
    ///
    /// Removes nothing if a state that stays cannot be read as a whole. Nobody could
    /// say then what it needs.
    ///
    /// Somewhere else a list can be an old one, and leave out a state that needs
    /// something. So a pack that nothing needs is only noted there. Nothing new relies on
    /// it from then on, and it goes a day later, if still nothing needs it.
    pub fn clean(&mut self, now: i64) -> Result<Cleaned> {
        self.flush()?;
        let states = self.states()?;
        let at: Vec<i64> = states.iter().map(|state| state.at).collect();
        let keep = kept(&at);
        let (stay, go): (Vec<_>, Vec<_>) =
            states.into_iter().zip(keep).partition(|(_, keep)| *keep);
        let mut needed = Needed::default();
        let far = self.target.is_far();
        for (state, _) in &stay {
            match self.state(&state.name) {
                Err(Error::Missing { .. }) if far => self.cache.forget_state(&state.name)?,
                state => self.need(&state?, &mut needed)?,
            }
        }
        let mut cleaned = Cleaned {
            missing: needed.missing.len() as u64,
            ..Cleaned::default()
        };
        for (state, _) in go {
            if !self.may_remove(&state.name)? {
                cleaned.not_allowed = true;
                return Ok(cleaned);
            }
            self.cache.forget_state(&state.name)?;
            cleaned.states += 1;
        }
        if cleaned.missing > 0 {
            return Ok(cleaned);
        }
        // The states are gone from the disk by now. If the program dies here, there
        // are pieces that nobody needs, and the next time finds them.
        let listed = self.target.list("packs")?.into_iter();
        let listed: HashMap<_, _> = listed.map(|it| (it.name, (it.bytes, it.at))).collect();
        let mut half_empty = Vec::new();
        for pack in self.cache.packs()? {
            let Some((bytes, at)) = listed.get(&pack.name).copied() else {
                continue;
            };
            // Another program may just be writing a state that needs it.
            if at > now - DAY {
                continue;
            }
            let mut used = 0;
            for (name, place) in self.cache.inside(pack.number)? {
                // What is in a damaged one counts only if it is nowhere else.
                // The same in one that is about to go.
                let stays = !pack.broken && pack.unneeded.is_none();
                let here = stays || !self.cache.has(name)?;
                if here && needed.names.contains(&name) {
                    used += place.bytes;
                }
            }
            if used > 0 && pack.unneeded.is_some() {
                // A state needs it after all.
                self.cache.set_unneeded(pack.number, None)?;
            }
            if used == 0 {
                if far && !pack.unneeded.is_some_and(|since| now - since >= DAY) {
                    let since = pack.unneeded.map_or(now, |since| since.min(now));
                    self.cache.set_unneeded(pack.number, Some(since))?;
                    continue;
                }
                if !self.may_remove(&pack.name)? {
                    cleaned.not_allowed = true;
                    return Ok(cleaned);
                }
                if pack.broken {
                    self.target.remove(&note_of(&pack.name))?;
                }
                self.cache.forget(&pack.name)?;
                cleaned.bytes += bytes;
            } else if !pack.broken && pack.unneeded.is_none() && (used as u64) < bytes / 2 {
                half_empty.push((pack, bytes));
            }
        }
        // What is still needed from those moves together, and only then they go.
        let mut moved = Vec::new();
        let mut size = 0;
        for (pack, bytes) in half_empty {
            for (name, place) in self.cache.inside(pack.number)? {
                if !needed.names.contains(&name) {
                    continue;
                }
                let sealed = self.read(&place.pack, place.start, place.bytes)?;
                if self.seals.open(&about(name, place.kind), &sealed).is_none() {
                    let why = "a piece in it cannot be opened";
                    return Err(Error::damaged(place.pack, why));
                }
                size += sealed.len();
                self.keep_sealed(name, place.kind, &sealed)?;
            }
            moved.push((pack, bytes));
            if size >= 4 * FULL {
                cleaned.bytes += self.let_go(&mut moved, &mut size, now)?;
            }
        }
        cleaned.bytes += self.let_go(&mut moved, &mut size, now)?;
        // What somebody was writing there when they were cut off.
        let left = match self.target.list("new") {
            Err(Error::Missing { .. }) => Vec::new(),
            left => left?,
        };
        for file in left.iter().filter(|file| file.at < now - DAY) {
            self.target.remove(&file.name)?;
        }
        Ok(cleaned)
    }

    /// Removes something, unless whoever signs in there may not.
    fn may_remove(&self, name: &str) -> Result<bool> {
        match self.target.remove(name) {
            Err(Error::NotAllowed { .. }) => Ok(false),
            removed => removed.map(|()| true),
        }
    }

    /// Removes packs whose pieces are in others now.
    fn let_go(
        &mut self,
        moved: &mut Vec<(crate::cache::Pack, u64)>,
        size: &mut usize,
        now: i64,
    ) -> Result<u64> {
        self.flush()?;
        let mut freed = 0;
        if self.target.is_far() {
            // The next time they are ones that nothing needs.
            for (pack, _) in moved.drain(..) {
                self.cache.set_unneeded(pack.number, Some(now))?;
            }
            *size = 0;
            return Ok(0);
        }
        for (pack, bytes) in moved.drain(..) {
            self.target.remove(&pack.name)?;
            self.cache.forget(&pack.name)?;
            freed += bytes;
        }
        freed = freed.saturating_sub(*size as u64);
        *size = 0;
        Ok(freed)
    }

    /// Adds everything that a state needs, and what of that is not there.
    ///
    /// What is below a list that cannot be read is not among them. Nobody can get
    /// at it through this state either.
    pub(crate) fn need(&self, state: &State, needed: &mut Needed) -> Result<()> {
        let mut all = vec![
            ("the list of databases".to_owned(), state.databases.clone()),
            ("the list of files".into(), state.blobs.clone()),
            ("the list of folders".into(), state.folders.clone()),
        ];
        let list = |wrong: Result<Vec<_>>, needed: &mut Needed| match wrong {
            Err(e) if e.is_about_one_thing() => {
                needed.missing.push(e.to_string());
                Ok(Vec::new())
            }
            other => other,
        };
        let databases = lines::<Database>(self, &state.databases);
        let databases = databases.map(|all| all.into_iter().map(|it| (it.name, it.stream)));
        all.extend(list(databases.map(Iterator::collect), needed)?);
        let folders = lines::<InFolder>(self, &state.folders);
        let folders = folders.map(|all| {
            let files = all.into_iter().filter_map(|it| match it.it {
                It::File { stream, .. } => Some((format!("{} in {}", it.path, it.node), stream)),
                _ => None,
            });
            files.collect()
        });
        all.extend(list(folders, needed)?);
        for (what, stream) in all {
            self.need_stream(&what, &stream, needed)?;
        }
        let names = match blobs(self, &state.blobs) {
            Err(e) if e.is_about_one_thing() => return Ok(()), // Said above.
            names => names?,
        };
        for blob in names {
            let name = self.seals.name(Kind::Blob, &blob);
            if !needed.names.insert(name) {
                continue;
            }
            let what = || format!("the file {}", crate::sealed::hex(&blob));
            let places = self.cache.places(name)?;
            if !self.can_read(name)? {
                needed.missing.push(what());
            } else if places.iter().any(|place| place.kind == Kind::LongBlob) {
                match self
                    .piece(name, Kind::LongBlob)
                    .and_then(|it| self.long_blob(&it))
                {
                    Err(e) if e.is_about_one_thing() => needed.missing.push(what()),
                    stream => self.need_stream(&what(), &stream?, needed)?,
                }
            }
        }
        Ok(())
    }

    fn need_stream(&self, what: &str, stream: &Stream, needed: &mut Needed) -> Result<()> {
        let mut gone = false;
        let walked = stream.walk(self, &mut |name, list| {
            // What is below a list that was seen before was seen before.
            let new = needed.names.insert(name);
            if new && !self.can_read(name)? {
                gone = true;
                return Ok(false);
            }
            Ok(new || !list)
        });
        match walked {
            Err(e) if e.is_about_one_thing() => gone = true,
            walked => walked?,
        }
        if gone {
            needed.missing.push(what.to_owned());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_every_hour_for_two_years_leaves_a_few() {
        let start = 1_798_000_000_000;
        let all: Vec<i64> = (0..24 * 730).map(|n| start + n * HOUR).collect();
        // As it really goes: one more each time, and then cleaning up.
        let mut there: Vec<i64> = Vec::new();
        for at in &all {
            there.push(*at);
            let keep = kept(&there);
            let mut keep = keep.into_iter();
            there.retain(|_| keep.next().unwrap());
        }
        let now = *all.last().unwrap();
        assert!((60..=68).contains(&there.len()), "{}", there.len());
        let within = |days: i64| there.iter().filter(|at| now - **at < days * DAY).count();
        assert!(within(1) >= 24, "every hour of the last day");
        assert!(within(30) >= 24 + 29, "every day of the last month");
        let oldest = now - there.iter().min().unwrap();
        assert!((330 * DAY..400 * DAY).contains(&oldest), "a year back");
        let gaps = there.windows(2).map(|two| two[1] - two[0]).max().unwrap();
        assert!(gaps <= 62 * DAY, "at least every second month");
    }

    #[test]
    fn a_wrong_clock_costs_nothing() {
        let start = 1_798_000_000_000;
        let mut all: Vec<i64> = (0..20).map(|n| start + n * HOUR).collect();
        all.push(start + 50 * 365 * DAY);
        assert!(kept(&all).into_iter().all(|keep| keep));
        assert_eq!(kept(&[]), Vec::<bool>::new());
        assert_eq!(kept(&[5, 5]), [true, false]);
    }
}
