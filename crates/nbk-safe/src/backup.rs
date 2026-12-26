//! A backup that is open: its pieces, and its states.

use crate::cache::{Cache, Entry};
use crate::far::{self, AT_ONCE, Ahead, Sending};
use crate::packs::{self, FULL, Filling};
use crate::sealed::{Kind, Name, Seals, about, hex, unhex};
use crate::state::{FORMAT, State};
use crate::stream::Stream;
use crate::target::{Listed, Target};
use crate::{Error, Result};
use nbk_store::Key;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The file that says which backup this is.
const ABOUT: &str = "backup.json";
/// Sealed with the key, to tell whether another one fits.
const PROOF: &[u8] = b"node.black backup";

#[derive(Serialize, Deserialize)]
struct About {
    format: u32,
    id: String,
    proof: String,
    /// For whoever finds this file and wonders.
    what: String,
}

/// A backup, opened with its key.
pub struct Backup {
    pub(crate) target: Arc<dyn Target>,
    pub(crate) seals: Seals,
    pub(crate) cache: Cache,
    pub(crate) filling: Filling,
    /// Pieces that are in no pack yet, or in one that is still on its way.
    waiting: HashSet<Name>,
    /// What was read from a place that is far away.
    ahead: Option<Ahead>,
    /// Packs on their way there.
    sending: Option<Sending>,
    /// Where they may wait on this computer.
    spool: Option<PathBuf>,
    /// Somebody waits until reading is done, so nothing may wait for a slow line.
    pub(crate) hurry: bool,
    /// Packs that cannot be read, and why. Only those that no state was made after.
    pub(crate) broken: Vec<(String, String)>,
    /// Pieces may be gone that were there last time. So what did not change since
    /// is looked at once more.
    pub(crate) doubt: bool,
    /// How many bytes were written since it was opened.
    pub(crate) written: u64,
}

/// A state in a backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What it is called, for asking for this one.
    pub name: String,
    /// When it was made, in milliseconds since 1970.
    pub at: i64,
}

impl Backup {
    /// Begins a backup at a place where nothing is yet, or goes on with one that
    /// has this key. `remember` is a folder on this computer for what makes the
    /// next time faster. It can be thrown away.
    pub fn begin(target: Box<dyn Target>, key: &Key, remember: &Path) -> Result<Self> {
        if let Some(about) = read_about(&*target)? {
            return Self::with(target, key, about, Some(remember));
        }
        if !target.list("states")?.is_empty() || !target.list("packs")?.is_empty() {
            let place = target.place();
            let why = format!("{place} has a backup in it, and {ABOUT} is missing");
            return Err(Error::Refused(why));
        }
        let mut id = [0; 16];
        let random = getrandom::fill(&mut id);
        random.map_err(|e| Error::Refused(format!("the system gives no random numbers: {e}")))?;
        let about = About {
            format: FORMAT,
            id: hex(&id),
            proof: hex(&Seals::new(key, &id).seal(PROOF, PROOF)?),
            what: "A backup made by node.black. Only the key of the organization opens it.".into(),
        };
        let text = serde_json::to_string_pretty(&about).unwrap_or_default();
        target.put_new(ABOUT, text.as_bytes())?;
        // Somebody else may have begun one here in the same moment. All keys depend on
        // this file, so there is only the one that is there now.
        let about = read_about(&*target)?.unwrap_or(about);
        Self::with(target, key, about, Some(remember))
    }

    /// Opens a backup that is there. Without `remember` it first reads the end of
    /// every pack, which takes a moment for a large one.
    pub fn open(target: Box<dyn Target>, key: &Key, remember: Option<&Path>) -> Result<Self> {
        let place = target.place();
        let about = read_about(&*target)?.ok_or(Error::NotThere { place })?;
        Self::with(target, key, about, remember)
    }

    fn with(
        target: Box<dyn Target>,
        key: &Key,
        about: About,
        remember: Option<&Path>,
    ) -> Result<Self> {
        if about.format > FORMAT {
            return Err(Error::Newer);
        }
        let wrong = || Error::damaged(ABOUT, "it makes no sense");
        let id = unhex(&about.id).ok_or_else(wrong)?;
        let proof = unhex(&about.proof).ok_or_else(wrong)?;
        let seals = Seals::new(key, &id);
        if seals.open(PROOF, &proof).as_deref() != Some(PROOF) {
            return Err(Error::WrongKey);
        }
        let cache = match remember {
            Some(folder) => Cache::open(&folder.join(format!("{}.db", about.id)))?,
            None => Cache::in_memory()?,
        };
        let target: Arc<dyn Target> = target.into();
        let spool = remember.map(|folder| folder.join(format!("{}.waiting", about.id)));
        let mut backup = Self {
            ahead: target.is_far().then(Ahead::default),
            target,
            sending: None,
            spool,
            hurry: false,
            seals,
            cache,
            filling: Filling::default(),
            waiting: HashSet::new(),
            broken: Vec::new(),
            doubt: false,
            written: 0,
        };
        backup.compare()?;
        Ok(backup)
    }

    /// Where it is.
    pub fn place(&self) -> String {
        self.target.place()
    }

    /// Brings what we remember in line with the packs that are there.
    pub(crate) fn compare(&mut self) -> Result<()> {
        let known = self.cache.packs()?.into_iter();
        let mut known: HashMap<_, _> = known.map(|pack| (pack.name.clone(), pack)).collect();
        // What somebody found when they read everything.
        let damaged = match self.target.list("damaged") {
            Err(Error::Missing { .. }) => Vec::new(),
            damaged => damaged?,
        };
        let damaged: HashSet<String> = damaged.iter().filter_map(|it| pack_of(&it.name)).collect();
        let far = self.target.is_far();
        let mut new = Vec::new();
        for pack in self.target.list("packs")? {
            let bad = damaged.contains(&pack.name);
            let why = match known.remove(&pack.name) {
                None => {
                    new.push(pack);
                    continue;
                }
                Some(known) if known.broken => continue,
                Some(_) if bad => "something in it was found damaged",
                // It was whole when it was written. A disk that lost power can do this.
                Some(known) if known.bytes != pack.bytes => "it has another length than before",
                Some(_) => continue,
            };
            self.cache.set_broken(&pack.name)?;
            self.is_broken(&pack.name, why.into());
        }
        // What is new was written by somebody else, or everything is because nothing
        // was remembered.
        for some in new.chunks(16 * AT_ONCE) {
            let (seals, target) = (&self.seals, &*self.target);
            let list = |pack: &Listed| packs::list(seals, target, &pack.name, pack.bytes);
            let lists: Vec<_> = match far {
                true => far::each(some, list),
                false => some.iter().map(list).collect(),
            };
            for (pack, entries) in some.iter().zip(lists) {
                match entries {
                    Ok(entries) => {
                        self.cache.add(&pack.name, pack.bytes, &entries)?;
                        if damaged.contains(&pack.name) {
                            self.cache.set_broken(&pack.name)?;
                            self.doubt = true;
                        }
                    }
                    // The list is an old one, and somebody has removed this since.
                    Err(Error::Missing { .. }) if far => {}
                    // One damaged pack does not keep the others from being used.
                    Err(e) if e.is_about_one_thing() => {
                        self.is_broken(&pack.name, e.to_string());
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        self.doubt |= !self.broken.is_empty();
        if far {
            // An old list may leave out what was written a moment ago.
            let names: Vec<_> = known.keys().cloned().collect();
            for (name, there) in far::still_there(&*self.target, &names)? {
                if there {
                    known.remove(&name);
                }
            }
        }
        for (gone, was) in known {
            self.cache.forget(&gone)?;
            self.doubt |= !was.broken;
        }
        Ok(())
    }

    /// Remembers it for whoever makes the next state, who says it.
    fn is_broken(&mut self, pack: &str, why: String) {
        if !self.broken.iter().any(|(known, _)| known == pack) {
            self.broken.push((pack.to_owned(), why));
        }
    }

    /// Remembers in the backup itself that something in a pack is damaged, so that
    /// whoever makes the next state copies it again.
    pub(crate) fn say_damaged(&mut self, pack: &str, why: &str) -> Result<()> {
        self.cache.set_broken(pack)?;
        self.doubt = true;
        // A disk that cannot be written to any more is no reason to stop looking.
        let _ = self.target.put(&note_of(pack), why.as_bytes());
        Ok(())
    }

    /// Whether a piece can be read, if need be from a pack that is damaged.
    pub(crate) fn can_read(&self, name: Name) -> Result<bool> {
        if self.cache.has(name)? {
            return Ok(true);
        }
        match self.any_piece(name) {
            Err(e) if e.is_about_one_thing() => Ok(false),
            piece => piece.map(|_| true),
        }
    }

    /// Whether a piece is there already.
    pub(crate) fn has(&self, name: Name) -> Result<bool> {
        Ok(self.waiting.contains(&name) || self.cache.has(name)?)
    }

    /// Keeps a piece, unless it is there already. Returns its name.
    pub(crate) fn keep(&mut self, kind: Kind, bytes: &[u8]) -> Result<Name> {
        let name = self.seals.name(kind, bytes);
        self.keep_as(name, kind, bytes)?;
        Ok(name)
    }

    pub(crate) fn keep_as(&mut self, name: Name, kind: Kind, bytes: &[u8]) -> Result<()> {
        if self.has(name)? {
            return Ok(());
        }
        let sealed = self.seals.seal(&about(name, kind), bytes)?;
        self.keep_sealed(name, kind, &sealed)
    }

    pub(crate) fn keep_sealed(&mut self, name: Name, kind: Kind, sealed: &[u8]) -> Result<()> {
        self.filling.add(name, kind, sealed);
        self.waiting.insert(name);
        if self.filling.bytes.len() >= FULL {
            self.ship()?;
        }
        Ok(())
    }

    /// Writes the pieces that are in no pack yet, and waits until everything is there.
    pub(crate) fn flush(&mut self) -> Result<()> {
        self.ship()?;
        let Some(sending) = &self.sending else {
            return Ok(());
        };
        let went = sending.wait();
        self.arrived(went)
    }

    /// Closes the pack that is being filled, and writes it or sends it on its way.
    fn ship(&mut self) -> Result<()> {
        if self.filling.entries.is_empty() {
            return Ok(());
        }
        if !self.target.is_far() {
            let (name, bytes) = self.filling.write(&self.seals, &*self.target)?;
            self.written += bytes;
            let filled = std::mem::take(&mut self.filling);
            self.waiting.clear();
            return self.cache.add(&name, bytes, &filled.entries);
        }
        let filled = std::mem::take(&mut self.filling);
        let (name, bytes, entries) = filled.take(&self.seals)?;
        let sending = match &mut self.sending {
            Some(sending) => sending,
            none => none.insert(Sending::new(&self.target, self.spool.as_deref())?),
        };
        let went = sending.put(name, bytes, entries, self.hurry);
        self.arrived(went)
    }

    /// Remembers the packs that the place has by now. Only these count.
    fn arrived(&mut self, went: Result<()>) -> Result<()> {
        let sent = self.sending.iter().flat_map(Sending::sent);
        for sent in sent.collect::<Vec<_>>() {
            self.cache.add(&sent.name, sent.bytes, &sent.entries)?;
            self.written += sent.bytes;
            for Entry { name, .. } in sent.entries {
                self.waiting.remove(&name);
            }
        }
        if went.is_err() {
            // Whatever was still on its way is nowhere now.
            self.sending = None;
            self.waiting = self.filling.entries.iter().map(|it| it.name).collect();
        }
        went
    }

    /// A part of a pack.
    pub(crate) fn read(&self, pack: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        match &self.ahead {
            Some(ahead) => ahead.get(&*self.target, pack, from, bytes),
            None => self.target.get(pack, from, bytes),
        }
    }

    /// Opens a piece. It is what it was, or this is an error.
    pub(crate) fn piece(&self, name: Name, kind: Kind) -> Result<Vec<u8>> {
        let (found, bytes) = self.any_piece(name)?;
        match found == kind {
            true => Ok(bytes),
            false => Err(Error::damaged("a piece", "it is of another kind")),
        }
    }

    pub(crate) fn any_piece(&self, name: Name) -> Result<(Kind, Vec<u8>)> {
        let mut wrong = Error::Missing {
            what: "a piece".into(),
        };
        for place in self.cache.places(name)? {
            let sealed = self.read(&place.pack, place.start, place.bytes);
            let opened = sealed.map(|sealed| self.seals.open(&about(name, place.kind), &sealed));
            match opened {
                Ok(Some(bytes)) => return Ok((place.kind, bytes)),
                Ok(None) => wrong = Error::damaged(place.pack, "a piece in it cannot be opened"),
                Err(e) if e.is_about_one_thing() => wrong = e,
                Err(e) => return Err(e),
            }
        }
        Err(wrong)
    }

    /// What a blob is made of, if it is long.
    pub(crate) fn long_blob(&self, bytes: &[u8]) -> Result<Stream> {
        let stream = serde_json::from_slice(bytes);
        stream.map_err(|e| Error::damaged("a blob", e.to_string()))
    }

    /// Every state, the newest first. Somewhere else the list may be an old one, and
    /// have a state in it that was removed a moment ago.
    pub fn states(&self) -> Result<Vec<Found>> {
        let mut all = Vec::new();
        let listed = self.target.list("states")?;
        let mut names: Vec<_> = listed.into_iter().map(|file| file.name).collect();
        if self.target.is_far() {
            let mut left_out = self.cache.states()?;
            left_out.retain(|name| !names.contains(name));
            for (name, there) in far::still_there(&*self.target, &left_out)? {
                match there {
                    true => names.push(name),
                    false => self.cache.forget_state(&name)?,
                }
            }
        }
        for name in names {
            // Anything else in there is not ours.
            let at = name
                .strip_prefix("states/")
                .and_then(|name| name.split_once('-'));
            if let Some(at) = at.and_then(|(at, _)| at.parse().ok()) {
                all.push(Found { name, at });
            }
        }
        all.sort_by(|a, b| (b.at, &b.name).cmp(&(a.at, &a.name)));
        Ok(all)
    }

    pub(crate) fn state(&self, name: &str) -> Result<State> {
        let sealed = self.target.get(name, 0, 64 << 20)?;
        let text = self.seals.open(name.as_bytes(), &sealed);
        let text = text.ok_or_else(|| Error::damaged(name, "it cannot be opened"))?;
        let state = serde_json::from_slice::<State>(&text);
        let state = state.map_err(|e| Error::damaged(name, e.to_string()))?;
        if state.format > FORMAT {
            return Err(Error::Newer);
        }
        Ok(state)
    }

    pub(crate) fn write_state(&mut self, state: &State) -> Result<Found> {
        self.flush()?;
        let mut id = [0; 4];
        let random = getrandom::fill(&mut id);
        random.map_err(|e| Error::Refused(format!("the system gives no random numbers: {e}")))?;
        let name = format!("states/{:013}-{}", state.at, hex(&id));
        let text = serde_json::to_vec(state).unwrap_or_default();
        // Its own name is part of what is checked, so nobody can pass off an old
        // state as a new one.
        let sealed = self.seals.seal(name.as_bytes(), &text)?;
        self.target.put(&name, &sealed)?;
        self.cache.add_state(&name)?;
        self.written += sealed.len() as u64;
        Ok(Found { name, at: state.at })
    }
}

/// The note that a pack is damaged.
pub(crate) fn note_of(pack: &str) -> String {
    let name = pack.trim_start_matches("packs/").replace('/', "-");
    format!("damaged/{name}")
}

/// Which pack such a note is about.
fn pack_of(note: &str) -> Option<String> {
    let (folder, rest) = note.strip_prefix("damaged/")?.split_once('-')?;
    Some(format!("packs/{folder}/{rest}"))
}

fn read_about(target: &dyn Target) -> Result<Option<About>> {
    let text = match target.get(ABOUT, 0, 64 << 10) {
        Err(Error::Missing { .. }) => return Ok(None),
        text => text?,
    };
    let about = serde_json::from_slice(&text);
    about
        .map(Some)
        .map_err(|e| Error::damaged(ABOUT, e.to_string()))
}
