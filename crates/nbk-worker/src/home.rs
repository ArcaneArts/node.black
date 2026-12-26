//! The folder of the program: its key, its settings, and what it writes down.
//!
//! Whoever reads the key can be this computer. So the folder is closed to
//! everybody else who has an account here, and nothing that runs for somebody
//! gets to see it.

use crate::Result;
use crate::rules::Known;
use nbk_link::words::Who;
use nbk_link::{Pair, Public};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// The folder of one program. One organization each.
#[derive(Debug, Clone)]
pub struct Home(PathBuf);

/// What is known once a computer has joined.
#[derive(Debug, Clone)]
pub struct Joined {
    /// The address of the server.
    pub server: String,
    /// Who the server is. Any other that answers there is not ours.
    pub key: Public,
    /// Who we are.
    pub me: Pair,
}

#[derive(Serialize, Deserialize)]
struct Written {
    server: String,
    server_key: String,
    key: Zeroizing<String>,
}

fn at(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Keeps a second program out for as long as it is there.
#[derive(Debug)]
pub struct Alone(#[expect(dead_code, reason = "it is only held")] File);

impl Home {
    /// The folder, made if it is not there.
    pub fn open(folder: &Path) -> Result<Self> {
        let wrong = at(folder);
        if !folder.is_dir() {
            if let Some(above) = folder.parent() {
                std::fs::create_dir_all(above).map_err(&wrong)?;
            }
            #[cfg_attr(not(unix), allow(unused_mut))]
            let mut new = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
            new.create(folder).map_err(&wrong)?;
        }
        // Without links in it, so that it can be compared with other paths.
        folder.canonicalize().map(Self).map_err(&wrong)
    }

    /// Where it is.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The settings, which are for people to change.
    pub fn settings(&self) -> PathBuf {
        self.0.join("settings.toml")
    }

    fn key(&self) -> PathBuf {
        self.0.join("key")
    }

    /// Writes a file that only its owner reads, and never half of it.
    pub(crate) fn write(&self, name: &str, all: &[u8]) -> Result<()> {
        let (place, new) = (self.0.join(name), self.0.join(format!("{name}.new")));
        let wrong = at(&place);
        // One that is left from before could be open to others.
        let _ = std::fs::remove_file(&new);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&new).map_err(&wrong)?;
        file.write_all(all).map_err(&wrong)?;
        file.sync_all().map_err(&wrong)?;
        std::fs::rename(&new, &place).map_err(&wrong)
    }

    /// Whether this computer has joined, and where.
    pub fn joined(&self) -> Result<Option<Joined>> {
        let place = self.key();
        let text = match std::fs::read(&place) {
            Ok(text) => Zeroizing::new(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(at(&place)(e)),
        };
        let wrong = || format!("{} is damaged. Join again with a new code", place.display());
        let written: Written = serde_json::from_slice(&text).map_err(|_| wrong())?;
        Ok(Some(Joined {
            server: written.server,
            key: Public::parse(&written.server_key).ok_or_else(wrong)?,
            me: Pair::read(&written.key).ok_or_else(wrong)?,
        }))
    }

    /// Remembers that it joined.
    pub fn set_joined(&self, joined: &Joined) -> Result<()> {
        let written = Written {
            server: joined.server.clone(),
            server_key: joined.key.to_string(),
            key: joined.me.write(),
        };
        let text = serde_json::to_vec_pretty(&written).map_err(|e| e.to_string())?;
        self.write("key", &Zeroizing::new(text))
    }

    /// Forgets the key. The settings stay.
    pub fn leave(&self) -> Result<()> {
        let place = self.key();
        match std::fs::remove_file(&place) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(at(&place)(e)),
            _ => Ok(()),
        }
    }

    /// Who was behind each handle when it first came here.
    pub(crate) fn people(&self) -> BTreeMap<String, Known> {
        let text = std::fs::read(self.0.join("people.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    pub(crate) fn set_people(&self, people: &BTreeMap<String, Known>) -> Result<()> {
        let text = serde_json::to_vec_pretty(people).map_err(|e| e.to_string())?;
        self.write("people.json", &text)
    }

    /// Writes down who was behind a handle, if nobody else was first, and gives whoever
    /// is bound to it now. The file decides, under a lock, so that the parts
    /// of the program that each keep their own copy do not lose what another learned.
    pub(crate) fn remember(&self, handle: &str, who: &Who) -> Result<Known> {
        let place = self.0.join("people.lock");
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        let lock = options.open(&place).map_err(at(&place))?;
        lock.lock().map_err(at(&place))?;
        let mut all = self.people();
        let before = all.get(handle);
        if let Some(known) = before.filter(|it| !it.is(who) || it.person.is_some()) {
            return Ok(known.clone());
        }
        // Nobody told the person at first. From now on it counts.
        let them = Known::of(who);
        if before != Some(&them) {
            all.insert(handle.to_owned(), them.clone());
            self.set_people(&all)?;
        }
        Ok(them)
    }

    /// What others with an account on this computer can change, if there is
    /// something. Whoever can change the folder or the settings file can open this
    /// computer to themselves, whatever the server says.
    pub fn open_to_others(&self) -> Option<PathBuf> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // Writable by its group or by everybody.
            let loose = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.mode() & 0o022 != 0);
            if loose(&self.0) {
                return Some(self.0.clone());
            }
            let settings = self.settings();
            // Follows a link, so one that points at a file others can write is caught.
            if settings.exists() && loose(&settings) {
                return Some(settings);
            }
        }
        None
    }

    /// Keeps a second program out. They would throw each other off the line for
    /// ever.
    pub fn alone(&self) -> Result<Alone> {
        let place = self.0.join("running");
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(false);
        let file = options.open(&place).map_err(at(&place))?;
        match file.try_lock() {
            Ok(()) => Ok(Alone(file)),
            Err(std::fs::TryLockError::WouldBlock) => {
                Err("it is running already, with the same folder".into())
            }
            Err(std::fs::TryLockError::Error(e)) => Err(at(&place)(e)),
        }
    }
}
