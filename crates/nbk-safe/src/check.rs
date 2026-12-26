//! Looking whether a backup would really work.

use crate::Result;
use crate::backup::Backup;
use crate::clean::Needed;
use crate::far::{self, AT_ONCE};
use crate::packs::name_of;
use crate::sealed::{Seals, about};
use crate::target::{Listed, Target};
use crate::{Error, packs};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

/// What came of looking.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Checked {
    /// How many states there are.
    pub states: u64,
    /// How many of them can be restored as a whole.
    pub whole: u64,
    /// Whether the newest of them can.
    pub newest: bool,
    /// How many bytes were read.
    pub bytes: u64,
    /// What is wrong with it, in words.
    pub troubles: Vec<String>,
    /// What a state lacks because it was wrong with the organization itself when the
    /// state was made, in words, and in how many states. The backup is good, and
    /// still that is not in it.
    pub before: BTreeMap<String, u64>,
}

impl Backup {
    /// Looks whether every state has all it needs. With `read_all` also reads and
    /// opens every byte, which finds what a disk has damaged and takes as long as
    /// reading all of it takes.
    ///
    /// What cannot be read is copied again with the next state, if the organization
    /// still has it.
    pub fn check(&mut self, read_all: bool, stop: &AtomicBool) -> Result<Checked> {
        self.compare()?;
        let mut checked = Checked::default();
        for (pack, why) in &self.broken {
            checked.troubles.push(format!("{pack}: {why}"));
        }
        if read_all {
            let known = self.cache.packs()?.into_iter().filter(|pack| pack.broken);
            let known: HashSet<String> = known.map(|pack| pack.name).collect();
            let far = self.target.is_far();
            let mut packs = self.target.list("packs")?;
            // Said before, and copied again since.
            packs.retain(|pack| !known.contains(&pack.name));
            for some in packs.chunks(if far { AT_ONCE } else { 1 }) {
                if stop.load(Ordering::Relaxed) {
                    return Err(Error::Stopped);
                }
                let (seals, target) = (&self.seals, &*self.target);
                let looked = far::each(some, |pack| read_pack(seals, target, pack));
                for (pack, looked) in some.iter().zip(looked) {
                    let e = match looked {
                        Ok(()) => {
                            checked.bytes += pack.bytes;
                            continue;
                        }
                        // The list is an old one. If a state needs it, that shows below.
                        Err(Error::Missing { .. }) if far => continue,
                        Err(e) if !e.is_about_one_thing() => return Err(e),
                        Err(e) => e,
                    };
                    checked.bytes += pack.bytes;
                    checked.troubles.push(e.to_string());
                    self.say_damaged(&pack.name, &e.to_string())?;
                }
            }
        }
        let all = self.states()?;
        let newest = all.first().map(|found| found.name.clone());
        for found in all {
            let state = self.state(&found.name);
            if self.target.is_far() && matches!(state, Err(Error::Missing { .. })) {
                continue; // Removed since the list was made.
            }
            checked.states += 1;
            let mut needed = Needed::default();
            for what in state.iter().flat_map(|state| &state.troubles) {
                *checked.before.entry(what.clone()).or_default() += 1;
            }
            let looked = state.and_then(|state| self.need(&state, &mut needed));
            match looked {
                Err(e) if e.is_about_one_thing() => needed.missing.push(e.to_string()),
                looked => looked?,
            }
            match needed.missing.first() {
                None => {
                    checked.whole += 1;
                    checked.newest |= newest.as_ref() == Some(&found.name);
                }
                Some(first) => checked.troubles.push(format!(
                    "{}: {} things are missing, the first is {first}",
                    found.name,
                    needed.missing.len()
                )),
            }
        }
        Ok(checked)
    }
}

fn read_pack(
    seals: &Seals,
    target: &dyn Target,
    Listed { name, bytes, .. }: &Listed,
) -> Result<()> {
    let pack = target.get(name, 0, *bytes as usize)?;
    if name_of(&pack) != *name {
        return Err(Error::damaged(name, "it is not what was written"));
    }
    for entry in packs::list_in(seals, name, &pack)? {
        let start = entry.start as usize;
        let sealed = pack.get(start..start + entry.bytes as usize);
        let opened = sealed.and_then(|it| seals.open(&about(entry.name, entry.kind), it));
        if opened.is_none() {
            return Err(Error::damaged(name, "a piece in it cannot be opened"));
        }
    }
    Ok(())
}
