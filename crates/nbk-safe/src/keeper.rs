//! Making backups by itself: where they go, when the next one is due, and how the
//! last ones went.
//!
//! A few small files beside the organization hold this, in `backup/`:
//! `places.json` is what somebody asked for, `status.json` how it went, and `now` and
//! `now-away` are there when somebody does not want to wait. So the program that somebody types
//! commands to and the server that runs need no other way to talk.

use crate::backup::{Backup, Found};
use crate::make::StillFolders;
use crate::sealed::{Seals, hex, unhex};
use crate::target::{Folder, Target};
use crate::{Error, Result};
use nbk_store::{Key, Secret, Store};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MINUTE: i64 = 60 * 1000;
const DAY: i64 = 24 * 60 * MINUTE;
/// How long after a try that failed comes the next one.
const AGAIN: i64 = 5 * MINUTE;
/// How long a backup may fail before somebody is told. A disk that is pulled out
/// for a moment is no news.
const PATIENCE: i64 = 60 * MINUTE;
/// How long somebody can take back that a place was removed, without typing its
/// password again.
const TAKE_BACK: Duration = Duration::from_secs(60 * 60);
/// What the passwords of places are sealed for.
const WAYS: &[u8] = b"the ways to the places of backups";

/// A place that gets backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// The folder, or the address of a place that is somewhere else, such as
    /// `sftp://sam@nas.home/srv/backup`.
    pub path: PathBuf,
    /// How many minutes there are between two states.
    pub every: u32,
    /// How to get there, if it is not a folder on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub away: Option<Away>,
}

/// How to get to a place that is somewhere else, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Away {
    /// The server, the folder there, the name to sign in with. Nothing secret.
    pub settings: BTreeMap<String, String>,
    /// The password and the like, sealed with the key of the organization.
    secrets: String,
}

/// How to get to a place that is somewhere else.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Way {
    /// The server, the folder there, the name to sign in with.
    pub settings: BTreeMap<String, String>,
    /// The password and the like. They are never shown.
    pub secrets: BTreeMap<String, Secret>,
}

/// Knows servers that can keep a backup. This crate only knows folders.
pub trait Doors: Send + Sync {
    /// What this place is called. The same place has the same name, whoever signs in.
    fn name(&self, way: &Way) -> Result<String>;
    /// Gets there for the first time, and makes what has to be there before a backup
    /// begins. Also gives the settings with what it found out.
    fn meet(&self, way: &Way) -> Result<(BTreeMap<String, String>, Box<dyn Target>)>;
    /// Gets there. That it is not there may only show when somebody asks for something.
    fn open(&self, way: &Way) -> Result<Box<dyn Target>>;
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
    /// Whether nothing can be removed there, because whoever signs in may not.
    #[serde(default)]
    pub keeps_all: bool,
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
        /// The backup that noticed. Another one may still have what is missing.
        place: PathBuf,
        /// What, in words.
        what: String,
    },
}

/// Which places to look after. A first backup to another server can take many hours, and
/// the one on the disk beside it is still due every hour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Places {
    /// Folders on this computer.
    Here,
    /// Everything on other servers.
    Away,
}

impl Places {
    fn has(self, place: &Place) -> bool {
        place.away.is_some() == (self == Self::Away)
    }

    /// The file that says that somebody does not want to wait.
    fn asked(self) -> &'static str {
        match self {
            Self::Here => "now",
            Self::Away => "now-away",
        }
    }
}

/// Looks after the backups of one organization.
pub struct Keeper {
    folder: PathBuf,
    organization: PathBuf,
    doors: Option<Arc<dyn Doors>>,
    /// What was removed a while ago.
    removed: Mutex<Vec<(Instant, Place)>>,
    /// Held while a place writes down how it went, because others may as well.
    noting: Mutex<()>,
}

impl Keeper {
    /// For the organization in this folder.
    pub fn new(organization: &Path) -> Self {
        Self {
            folder: organization.join("backup"),
            organization: organization.to_owned(),
            doors: None,
            removed: Mutex::default(),
            noting: Mutex::default(),
        }
    }

    /// Lets backups go to other servers as well.
    #[must_use]
    pub fn with(self, doors: Arc<dyn Doors>) -> Self {
        let doors = Some(doors);
        Self { doors, ..self }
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
        self.wish(Place {
            path,
            every: every.max(1),
            away: None,
        })
    }

    /// Puts a place on the list, instead of the same one from before.
    fn wish(&self, place: Place) -> Result<()> {
        let mut wishes = self.wishes()?;
        match wishes.places.iter_mut().find(|it| it.path == place.path) {
            Some(before) => *before = place,
            None => wishes.places.push(place),
        }
        self.write("places.json", &wishes)?;
        self.ask()
    }

    /// Adds a place on another server, and begins a backup there if there is none. The
    /// same place again is how to change its password. Without a password it is the one
    /// from before. Gives what the place is called.
    pub fn add_away(&self, mut way: Way, every: u32) -> Result<PathBuf> {
        let doors = self.doors()?;
        let typed = PathBuf::from(doors.name(&way)?);
        if let Some(before) = self.known(&typed)? {
            // The key that the server showed is as good as the password.
            if let Some(key) = before.settings.get("server_key") {
                let given = way.settings.entry("server_key".into());
                given.or_insert_with(|| key.clone());
            }
            if way.secrets.is_empty() {
                way.secrets = before.secrets;
            }
        }
        let (settings, target) = doors.meet(&way)?;
        drop(Backup::begin(target, &self.key()?, &self.folder)?);
        way.settings.clone_from(&settings);
        // Signing in can show where it really is.
        let path = PathBuf::from(doors.name(&way)?);
        let secrets = self.close(&path, &way.secrets)?;
        self.wish(Place {
            path: path.clone(),
            every: every.max(1),
            away: Some(Away { settings, secrets }),
        })?;
        Ok(path)
    }

    fn doors(&self) -> Result<&dyn Doors> {
        let none = || Error::Refused("this program only knows folders".into());
        self.doors.as_deref().ok_or_else(none)
    }

    /// How to get to a place that is on the list, or was a moment ago.
    fn known(&self, path: &Path) -> Result<Option<Way>> {
        let mut places = self.wishes()?.places;
        let mut removed = self.removed.lock().unwrap_or_else(PoisonError::into_inner);
        removed.retain(|(when, _)| when.elapsed() < TAKE_BACK);
        // The last one first, if it was removed more than once.
        places.extend(removed.iter().rev().map(|(_, place)| place.clone()));
        let known = places.into_iter().find(|place| place.path == path);
        let away = known.and_then(|place| place.away);
        away.map(|away| self.way(path, &away)).transpose()
    }

    fn seals(&self) -> Result<Seals> {
        Ok(Seals::new(&self.key()?, WAYS))
    }

    fn close(&self, path: &Path, secrets: &BTreeMap<String, Secret>) -> Result<String> {
        let mut plain = BTreeMap::new();
        for (name, secret) in secrets {
            let text = std::str::from_utf8(secret.reveal());
            let text = text.map_err(|_| Error::Input {
                field: name.clone(),
                why: "is not a text".into(),
            })?;
            plain.insert(name, text);
        }
        let text = Zeroizing::new(serde_json::to_vec(&plain).unwrap_or_default());
        let sealed = self
            .seals()?
            .seal(path.as_os_str().as_encoded_bytes(), &text)?;
        Ok(hex(&sealed))
    }

    fn way(&self, path: &Path, away: &Away) -> Result<Way> {
        let about = path.as_os_str().as_encoded_bytes();
        let seals = self.seals()?;
        let opened = unhex(&away.secrets).and_then(|sealed| seals.open(about, &sealed));
        let wrong = || {
            let place = path.display().to_string();
            let why = "its password cannot be opened with this key. Add the place again";
            Error::Server {
                place,
                why: why.into(),
            }
        };
        let text = Zeroizing::new(opened.ok_or_else(wrong)?);
        let secrets: BTreeMap<String, String> =
            serde_json::from_slice(&text).map_err(|_| wrong())?;
        let secrets = secrets.into_iter();
        Ok(Way {
            settings: away.settings.clone(),
            secrets: secrets
                .map(|(name, text)| (name, Secret::new(text)))
                .collect(),
        })
    }

    /// The place itself, whether it is there or not.
    fn target(&self, place: &Place) -> Result<Box<dyn Target>> {
        match &place.away {
            Some(away) => self.doors()?.open(&self.way(&place.path, away)?),
            None => Ok(Box::new(Folder::new(&place.path))),
        }
    }

    /// A place on the list, as somebody types it.
    fn find(&self, path: &Path) -> Result<Option<Place>> {
        let whole = std::path::absolute(path).map_err(|e| Error::io(path, &e))?;
        let mut places = self.wishes()?.places.into_iter();
        Ok(places.find(|place| place.path == path || place.path == whole))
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
        let Some(found) = self.find(path)? else {
            return Ok(false);
        };
        let mut wishes = self.wishes()?;
        wishes.places.retain(|place| place.path != found.path);
        self.write("places.json", &wishes)?;
        let mut removed = self.removed.lock().unwrap_or_else(PoisonError::into_inner);
        removed.push((Instant::now(), found));
        Ok(true)
    }

    /// Remembers that somebody has the key somewhere else.
    pub fn key_is_saved(&self) -> Result<()> {
        let mut wishes = self.wishes()?;
        wishes.key_is_saved = true;
        self.write("places.json", &wishes)
    }

    /// Asks for a state now, from whoever has the organization open.
    pub fn ask(&self) -> Result<()> {
        self.write(Places::Here.asked(), &true)?;
        self.write(Places::Away.asked(), &true)
    }

    /// Opens the backup at a place, to look at it. It remembers nothing, so it can
    /// be used while the server makes backups.
    pub fn open(&self, path: &Path) -> Result<Backup> {
        let target = match self.find(path)? {
            Some(place) => self.target(&place)?,
            None => Box::new(Folder::new(path)),
        };
        Backup::open(target, &self.key()?, None)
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
        let mut news = self.run_only(Places::Here, store, folders, now, stop)?;
        news.extend(self.run_only(Places::Away, store, folders, now, stop)?);
        Ok(news)
    }

    /// The same for some of the places, so that a thread for each kind can do this at the
    /// same time.
    pub fn run_only(
        &self,
        which: Places,
        store: &Store,
        folders: &dyn StillFolders,
        now: &dyn Fn() -> i64,
        stop: &AtomicBool,
    ) -> Result<Vec<News>> {
        let mut wishes = self.wishes()?;
        wishes.places.retain(|place| which.has(place));
        let asked = self.folder.join(which.asked());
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
                news.push(News::Damaged {
                    place: place.path.clone(),
                    what: what.clone(),
                });
            }
            status.troubles = troubles;
            self.note(&place.path, status)?;
        }
        Ok(news)
    }

    /// Writes down how it went at one place, and leaves the others as they are.
    fn note(&self, path: &Path, status: &Status) -> Result<()> {
        let _alone = self.noting.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = self.status()?;
        all.insert(path.to_owned(), status.clone());
        self.write("status.json", &all)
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
        let mut backup = Backup::open(self.target(place)?, &self.key()?, Some(&self.folder))?;
        // What is in it is as it was when this began, or newer.
        let began = now();
        let made = backup.make(store, folders, began, stop)?;
        (status.good, status.written) = (Some(began), made.written);
        status.troubles = made.troubles;
        if !(0..DAY).contains(&(now() - status.cleaned.unwrap_or(0))) {
            // The backup itself is good, whatever comes of this.
            let cleaned = backup.clean(now());
            if let Ok(cleaned) = &cleaned {
                status.keeps_all = cleaned.not_allowed;
            }
            let wrong = match cleaned {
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
