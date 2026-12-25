//! A backup that is open: its pieces, and its states.

use crate::cache::Cache;
use crate::packs::{self, FULL, Filling};
use crate::sealed::{Kind, Name, Seals, about, hex, unhex};
use crate::state::{FORMAT, State};
use crate::stream::Stream;
use crate::target::Target;
use crate::{Error, Result};
use nbk_store::Key;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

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
    pub(crate) target: Box<dyn Target>,
    pub(crate) seals: Seals,
    pub(crate) cache: Cache,
    pub(crate) filling: Filling,
    /// Pieces that are in no pack yet.
    waiting: HashSet<Name>,
    /// Packs that cannot be read, and why. Only those that are news.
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
        target.put(ABOUT, text.as_bytes())?;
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
        let mut backup = Self {
            target,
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
        let mut known: HashMap<String, bool> = known.map(|pack| (pack.name, pack.broken)).collect();
        self.broken.clear();
        // What somebody found when they read everything.
        let damaged = match self.target.list("damaged") {
            Err(Error::Missing { .. }) => Vec::new(),
            damaged => damaged?,
        };
        let damaged: HashSet<String> = damaged.iter().filter_map(|it| pack_of(&it.name)).collect();
        for pack in self.target.list("packs")? {
            let bad = damaged.contains(&pack.name);
            let news = match known.remove(&pack.name) {
                Some(false) if bad => true,
                Some(_) => continue,
                None => false,
            };
            if news {
                self.cache.set_broken(&pack.name)?;
                self.broken
                    .push((pack.name, "something in it was found damaged".into()));
                continue;
            }
            match packs::list(&self.seals, &*self.target, &pack.name, pack.bytes) {
                Ok(entries) => {
                    self.cache.add(&pack.name, &entries)?;
                    if bad {
                        self.cache.set_broken(&pack.name)?;
                        self.doubt = true;
                    }
                }
                // One damaged pack does not keep the others from being used.
                Err(e) if e.is_about_one_thing() => {
                    self.broken.push((pack.name, e.to_string()));
                }
                Err(e) => return Err(e),
            }
        }
        self.doubt |= !self.broken.is_empty();
        for (gone, was_broken) in known {
            self.cache.forget(&gone)?;
            self.doubt |= !was_broken;
        }
        Ok(())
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
            self.flush()?;
        }
        Ok(())
    }

    /// Writes the pieces that are in no pack yet.
    pub(crate) fn flush(&mut self) -> Result<()> {
        if self.filling.entries.is_empty() {
            return Ok(());
        }
        let name = self.filling.write(&self.seals, &*self.target)?;
        self.written += self.filling.bytes.len() as u64;
        let filled = std::mem::take(&mut self.filling);
        self.waiting.clear();
        self.cache.add(&name, &filled.entries)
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
            let sealed = self.target.get(&place.pack, place.start, place.bytes);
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

    /// Every state, the newest first.
    pub fn states(&self) -> Result<Vec<Found>> {
        let mut all = Vec::new();
        for file in self.target.list("states")? {
            // Anything else in there is not ours.
            let at = file
                .name
                .strip_prefix("states/")
                .and_then(|name| name.split_once('-'));
            if let Some(at) = at.and_then(|(at, _)| at.parse().ok()) {
                let name = file.name;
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
