//! Making backups by itself: where they go, when the next one is due, and how the
//! last ones went.
//!
//! Three small files beside the organization hold this, in `backup/`:
//! `places.json` is what somebody asked for, `status.json` how it went, and `now`
//! is there when somebody does not want to wait. So the program that somebody types
//! commands to and the server that runs need no other way to talk.

use crate::backup::{Backup, Found};
use crate::make::StillFolders;
use crate::target::Folder;
use crate::{Error, Result};
use nbk_store::{Key, Store};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MINUTE: i64 = 60 * 1000;
const DAY: i64 = 24 * 60 * MINUTE;
/// How long after a try that failed comes the next one.
const AGAIN: i64 = 5 * MINUTE;
/// How long a backup may fail before somebody is told. A disk that is pulled out
/// for a moment is no news.
const PATIENCE: i64 = 60 * MINUTE;

/// A place that gets backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// The folder.
    pub path: PathBuf,
    /// How many minutes there are between two states.
    pub every: u32,
}

/// What somebody asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Wishes {
    /// Where backups go.
    #[serde(default)]
    pub places: Vec<Place>,
    /// Whether somebody said that the key is written down somewhere else.
    #[serde(default)]
    pub key_is_saved: bool,
}

/// How it went at one place.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Status {
    /// When everything was last known to be in the backup, in milliseconds since
    /// 1970. This also moves on when nothing had changed.
    pub good: Option<i64>,
    /// When the last try ended.
    pub tried: Option<i64>,
    /// When the last try began. If it went well, what was there before that is in it.
    #[serde(default)]
    pub began: Option<i64>,
    /// Since when it does not work, and why.
    pub failing: Option<(i64, String)>,
    /// What is wrong with the organization itself, in words.
    #[serde(default)]
    pub troubles: Vec<String>,
    /// How many states there are.
    #[serde(default)]
    pub states: u64,
    /// When old states were last removed.
    pub cleaned: Option<i64>,
    /// How many bytes the last try wrote.
    #[serde(default)]
    pub written: u64,
    /// Whether somebody was told that it does not work.
    #[serde(default)]
    pub told: bool,
}

/// Something that whoever looks after the organization should hear, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// A backup does not work any more.
    Stopped {
        /// Where.
        place: PathBuf,
        /// Why.
        why: String,
    },
    /// Something in the organization itself is damaged.
    Damaged {
        /// What, in words.
        what: String,
    },
}

/// Looks after the backups of one organization.
pub struct Keeper {
    folder: PathBuf,
    organization: PathBuf,
}

impl Keeper {
    /// For the organization in this folder.
    pub fn new(organization: &Path) -> Self {
        Self {
            folder: organization.join("backup"),
            organization: organization.to_owned(),
        }
    }

    /// The key of the organization. It has one since it was first opened, and no
    /// other is ever made here.
    pub fn key(&self) -> Result<Key> {
        Ok(Key::of(&self.organization)?)
    }

    /// The file the key is in.
    pub fn key_file(&self) -> Result<PathBuf> {
        Ok(nbk_store::key_file(&self.organization)?)
    }

    /// Whether the key is on another disk than the organization, so that nobody gets
    /// both with one of them.
    pub fn key_is_apart(&self) -> Result<bool> {
        Ok(self.key_file()?.exists() && !self.is_on_the_same_disk(&self.key_file()?))
    }

    /// What somebody asked for.
    pub fn wishes(&self) -> Result<Wishes> {
        Ok(self.read("places.json")?.unwrap_or_default())
    }

    /// How it went, by the path of the place.
    pub fn status(&self) -> Result<BTreeMap<PathBuf, Status>> {
        // It can be made again, so nonsense in it is no reason to stop.
        Ok(self.read("status.json").ok().flatten().unwrap_or_default())
    }

    /// Adds a place, and begins a backup there if there is none. The first state
    /// comes with the next [`Self::run`].
    pub fn add(&self, path: &Path, every: u32) -> Result<()> {
        let path = std::path::absolute(path).map_err(|e| Error::io(path, &e))?;
        let organization = real(self.folder.parent().unwrap_or(&self.folder));
        let place = Folder::new(&path);
        let there = real(&path);
        if there.starts_with(&organization) || organization.starts_with(&there) {
            let why = "a backup beside the organization is lost together with it. Choose a folder \
                       on another disk";
            return Err(Error::Refused(why.into()));
        }
        place.make()?;
        drop(Backup::begin(Box::new(place), &self.key()?, &self.folder)?);
        let mut wishes = self.wishes()?;
        wishes.places.retain(|place| place.path != path);
        let every = every.max(1);
        wishes.places.push(Place { path, every });
        self.write("places.json", &wishes)?;
        self.ask()
    }

    /// Whether a place is on the same disk as the organization. Then one broken disk
    /// takes both.
    #[cfg(unix)]
    pub fn is_on_the_same_disk(&self, path: &Path) -> bool {
        use std::os::unix::fs::MetadataExt;
        let disk = |path: &Path| path.metadata().ok().map(|it| it.dev());
        let here = disk(self.folder.parent().unwrap_or(&self.folder));
        here.is_some() && here == disk(path)
    }

    /// Whether a place is on the same disk as the organization. Windows does not
    /// say.
    #[cfg(not(unix))]
    pub fn is_on_the_same_disk(&self, _: &Path) -> bool {
        false
    }

    /// Makes no more backups at a place. What is there stays.
    pub fn forget(&self, path: &Path) -> Result<bool> {
        let path = std::path::absolute(path).map_err(|e| Error::io(path, &e))?;
        let mut wishes = self.wishes()?;
        let before = wishes.places.len();
        wishes.places.retain(|place| place.path != path);
        self.write("places.json", &wishes)?;
        Ok(wishes.places.len() < before)
    }

    /// Remembers that somebody has the key somewhere else.
    pub fn key_is_saved(&self) -> Result<()> {
        let mut wishes = self.wishes()?;
        wishes.key_is_saved = true;
        self.write("places.json", &wishes)
    }

    /// Asks for a state now, from whoever has the organization open.
    pub fn ask(&self) -> Result<()> {
        self.write("now", &true)
    }

    /// Opens the backup at a place, to look at it. It remembers nothing, so it can
    /// be used while the server makes backups.
    pub fn open(&self, path: &Path) -> Result<Backup> {
        Backup::open(Box::new(Folder::new(path)), &self.key()?, None)
    }

    /// Every state at a place, the newest first.
    pub fn states(&self, path: &Path) -> Result<Vec<Found>> {
        self.open(path)?.states()
    }

    /// Makes every backup that is due. Call this every few seconds: if nothing is
    /// due, it only looks at two small files. `now` is the time in milliseconds
    /// since 1970.
    pub fn run(
        &self,
        store: &Store,
        folders: &dyn StillFolders,
        now: &dyn Fn() -> i64,
        stop: &AtomicBool,
    ) -> Result<Vec<News>> {
        let wishes = self.wishes()?;
        let asked = self.folder.join("now");
        let at_once = asked.exists();
        if wishes.places.is_empty() {
            return Ok(Vec::new());
        }
        let mut all = self.status()?;
        let mut news = Vec::new();
        let due = |place: &Place| {
            let status = all.get(&place.path);
            let Some(tried) = status.and_then(|status| status.tried) else {
                return true;
            };
            let failing = status.is_some_and(|status| status.failing.is_some());
            let every = i64::from(place.every) * MINUTE;
            let wait = if failing { every.min(AGAIN) } else { every };
            // Also if the clock was set back.
            at_once || !(0..wait).contains(&(now() - tried))
        };
        let due: Vec<_> = wishes.places.iter().filter(|place| due(place)).collect();
        if at_once {
            // Before it is made. Whoever asks meanwhile gets another one.
            let gone = std::fs::remove_file(&asked);
            gone.map_err(|e| Error::io(&asked, &e))?;
        }
        for place in due {
            let status = all.entry(place.path.clone()).or_default();
            let began = now();
            let made = self.make(place, status, store, folders, now, stop);
            if made == Err(Error::Stopped) {
                break; // The program ends. This one is made the next time.
            }
            (status.began, status.tried) = (Some(began), Some(now()));
            match made {
                Ok(()) => (status.failing, status.told) = (None, false),
                Err(e) => {
                    let since = status.failing.take().map_or(now(), |(since, _)| since);
                    status.failing = Some((since, e.to_string()));
                    // Failing for a while, or there was never a good one.
                    let last = status.good.unwrap_or(since).max(since);
                    if !status.told && now() - last >= PATIENCE {
                        status.told = true;
                        let (place, why) = (place.path.clone(), e.to_string());
                        news.push(News::Stopped { place, why });
                    }
                }
            }
            let troubles = std::mem::take(&mut status.troubles);
            let before = self
                .status()?
                .remove(&place.path)
                .unwrap_or_default()
                .troubles;
            for what in troubles.iter().filter(|what| !before.contains(what)) {
                news.push(News::Damaged { what: what.clone() });
            }
            status.troubles = troubles;
            self.write("status.json", &all)?;
        }
        Ok(news)
    }

    fn make(
        &self,
        place: &Place,
        status: &mut Status,
        store: &Store,
        folders: &dyn StillFolders,
        now: &dyn Fn() -> i64,
        stop: &AtomicBool,
    ) -> Result<()> {
        // Never `begin`: if the backup is gone, somebody has to hear of it.
        let target = Box::new(Folder::new(&place.path));
        let mut backup = Backup::open(target, &self.key()?, Some(&self.folder))?;
        // What is in it is as it was when this began, or newer.
        let began = now();
        let made = backup.make(store, folders, began, stop)?;
        (status.good, status.written) = (Some(began), made.written);
        status.troubles = made.troubles;
        if !(0..DAY).contains(&(now() - status.cleaned.unwrap_or(0))) {
            // The backup itself is good, whatever comes of this.
            let wrong = match backup.clean(now()) {
                Ok(cleaned) if cleaned.missing > 0 => Some(format!(
                    "{} things in older states cannot be read any more",
                    cleaned.missing
                )),
                Ok(_) => None,
                Err(e) => Some(format!("old states could not be removed: {e}")),
            };
            let wrong = wrong.map(|why| format!("{}: {why}", place.path.display()));
            status.troubles.extend(wrong);
            status.cleaned = Some(now());
        }
        status.states = backup.states()?.len() as u64;
        Ok(())
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        let path = self.folder.join(name);
        let text = match std::fs::read(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            text => text.map_err(|e| Error::io(&path, &e))?,
        };
        let read = serde_json::from_slice(&text);
        read.map(Some)
            .map_err(|e| Error::damaged(path.display().to_string(), e.to_string()))
    }

    /// All of it or nothing, so nobody ever reads half a file.
    fn write(&self, name: &str, what: &impl Serialize) -> Result<()> {
        std::fs::create_dir_all(&self.folder).map_err(|e| Error::io(&self.folder, &e))?;
        let path = self.folder.join(name);
        let new = self
            .folder
            .join(format!("{name}.{}.new", std::process::id()));
        let about = |e| Error::io(&path, &e);
        let text = serde_json::to_vec_pretty(what).unwrap_or_default();
        let mut file = std::fs::File::create(&new).map_err(about)?;
        file.write_all(&text).map_err(about)?;
        file.sync_all().map_err(about)?;
        drop(file);
        std::fs::rename(&new, &path).map_err(about)
    }
}

/// Where a path really leads, also if the end of it is not there yet.
fn real(path: &Path) -> PathBuf {
    for above in path.ancestors() {
        if let Ok(real) = above.canonicalize() {
            return real.join(path.strip_prefix(above).unwrap_or(path));
        }
    }
    path.to_owned()
}
