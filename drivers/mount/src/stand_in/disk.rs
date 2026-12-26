//! A disk in memory, for the servers that have one behind them. For the demo it is a
//! real folder, and whatever somebody does in there counts.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Files and folders by their path, without a `/` in front.
#[derive(Clone, Default)]
pub struct Disk(Arc<Mutex<Inside>>);

#[derive(Default)]
pub struct Inside {
    things: BTreeMap<String, Thing>,
    /// Where it is, if it is a real folder.
    kept: Option<PathBuf>,
    /// Goes up with every change, and is the time as well.
    clock: u32,
    /// Hangs up after so many bytes of a file went out or came in. Once.
    pub breaks_after: Option<usize>,
    /// Whether it only knows what every server does, and nothing newer.
    pub is_old: bool,
    /// How much fits on it.
    pub room: Option<usize>,
    /// How many bytes of files came in.
    pub came: usize,
    /// How many people signed in.
    pub entered: usize,
    /// A list over SFTP never ends, and how many names went out with it.
    pub endless: bool,
    pub listed: usize,
}

/// A file, or a folder if it has no bytes.
#[derive(Clone)]
pub struct Thing {
    pub bytes: Option<Vec<u8>>,
    pub written: u32,
    pub mode: u32,
}

/// Why something was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum No {
    Missing,
    There,
    NotEmpty,
}

pub fn tidy(path: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out.join("/")
}

impl Disk {
    /// One with files in it, and the folders they are in.
    pub fn new(files: &[(&str, &str)]) -> Self {
        let disk = Self::default();
        for (path, text) in files {
            disk.put(path, text);
        }
        disk
    }

    /// A real folder. It is read again before every question, so this is only for a
    /// few small files.
    pub fn kept(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let inside = Inside {
            kept: Some(folder.to_owned()),
            ..Inside::default()
        };
        Ok(Self(Arc::new(Mutex::new(inside))))
    }

    /// What is on it at this moment, to look at and to change.
    pub fn now(&self) -> MutexGuard<'_, Inside> {
        let mut inside = self.0.lock().unwrap_or_else(|broken| broken.into_inner());
        if let Some(folder) = inside.kept.clone() {
            let mut now = BTreeMap::new();
            inside.read_again(&folder, "", &mut now);
            inside.things = now;
        }
        inside
    }

    /// Writes a file, as somebody at that computer would.
    pub fn put(&self, path: &str, text: &str) {
        let mut inside = self.now();
        let mut folder = String::new();
        for name in path.rsplit_once('/').map_or("", |(f, _)| f).split('/') {
            folder = crate::words::join(&folder, name);
            if !folder.is_empty() && !inside.things.contains_key(&folder) {
                let _ = inside.make_folder(&folder);
            }
        }
        let _ = inside.write(path, text.into());
    }

    /// Removes something with all that is in it, as somebody at that computer would.
    pub fn remove(&self, path: &str) {
        self.now().remove_all(path);
    }

    /// Makes something that only leads to another path. Only SFTP knows these.
    pub fn link(&self, path: &str, to: &str) {
        self.put(path, to);
        let _ = self.now().change(path, |it| it.mode = 0o120_777);
    }

    /// Everything on it: files with their text, and folders with a `/` at the end.
    pub fn all(&self) -> Vec<String> {
        let one = |(path, it): (&String, &Thing)| match &it.bytes {
            Some(bytes) if bytes.len() > 200 => format!("{path}: {} bytes", bytes.len()),
            Some(bytes) => format!("{path}: {}", String::from_utf8_lossy(bytes)),
            None => format!("{path}/"),
        };
        self.now().things.iter().map(one).collect()
    }
}

fn seconds(at: SystemTime) -> u32 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_secs().try_into().unwrap_or(u32::MAX)
}

/// The real folder. Something in it that cannot be read is not there.
impl Inside {
    fn read_again(&mut self, folder: &Path, at: &str, now: &mut BTreeMap<String, Thing>) {
        for one in fs::read_dir(folder).into_iter().flatten().flatten() {
            let (Ok(about), Ok(name)) = (one.metadata(), one.file_name().into_string()) else {
                continue;
            };
            if name.starts_with('.') || about.is_symlink() {
                continue;
            }
            let path = crate::words::join(at, &name);
            let written = about.modified().map_or(0, seconds);
            let had = self.things.remove(&path);
            let same = |had: &Thing| {
                let long = had.bytes.as_ref().map(Vec::len);
                had.written == written && long == Some(about.len() as usize)
            };
            let bytes = match had.filter(same) {
                _ if about.is_dir() => None,
                Some(had) => had.bytes,
                None => match fs::read(one.path()) {
                    Ok(bytes) => Some(bytes),
                    Err(_) => continue,
                },
            };
            if about.is_dir() {
                self.read_again(&one.path(), &path, now);
            }
            let mode = 0o644;
            now.insert(
                path,
                Thing {
                    bytes,
                    written,
                    mode,
                },
            );
        }
    }

    /// Does the same in the real folder, if there is one.
    fn also(&self, path: &str, does: impl FnOnce(&Path) -> io::Result<()>) -> Result<(), No> {
        match &self.kept {
            Some(folder) => does(&folder.join(path)).map_err(|_| No::There),
            None => Ok(()),
        }
    }
}

/// Writes a real file all at once, with the time it was written.
fn put_real(at: &Path, bytes: &[u8], written: u32) -> io::Result<()> {
    let half = at.with_file_name(".half");
    fs::write(&half, bytes)?;
    let time = UNIX_EPOCH + Duration::from_secs(written.into());
    fs::File::options()
        .write(true)
        .open(&half)?
        .set_modified(time)?;
    fs::rename(&half, at)
}

impl Inside {
    pub fn get(&self, path: &str) -> Option<Thing> {
        match path {
            "" => Some(Thing {
                bytes: None,
                written: 0,
                mode: 0o755,
            }),
            path => self.things.get(path).cloned(),
        }
    }

    /// How long a file is.
    pub fn long(&self, path: &str) -> usize {
        let bytes = self.things.get(path).and_then(|it| it.bytes.as_ref());
        bytes.map_or(0, Vec::len)
    }

    /// How many bytes are on it.
    pub fn size(&self) -> usize {
        let files = self.things.values().filter_map(|it| it.bytes.as_ref());
        files.map(Vec::len).sum()
    }

    pub fn mode(&self, path: &str) -> u32 {
        self.things.get(path).map_or(0, |it| it.mode)
    }

    /// A piece of a file, without copying the rest of it.
    pub fn piece(&self, path: &str, from: usize, long: usize) -> &[u8] {
        let bytes = self.things.get(path).and_then(|it| it.bytes.as_deref());
        let bytes = bytes.unwrap_or_default();
        let end = bytes.len().min(from.saturating_add(long));
        &bytes[from.min(end)..end]
    }

    fn is_folder(&self, path: &str) -> bool {
        self.get(path).is_some_and(|it| it.bytes.is_none())
    }

    fn has_place(&self, path: &str) -> Result<(), No> {
        let folder = crate::words::split(path).0;
        self.is_folder(folder).then_some(()).ok_or(No::Missing)
    }

    fn tick(&mut self) -> u32 {
        self.clock += 1;
        match self.kept {
            // Never the same twice, or a change could go unnoticed.
            Some(_) => {
                let last = self.things.values().map(|it| it.written).max();
                seconds(SystemTime::now()).max(last.unwrap_or(0) + 1)
            }
            None => 1_700_000_000 + self.clock,
        }
    }

    pub fn write(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), No> {
        self.has_place(path)?;
        if self.is_folder(path) {
            return Err(No::There);
        }
        let mode = self.things.get(path).map_or(0o644, |it| it.mode);
        let written = self.tick();
        self.also(path, |at| put_real(at, &bytes, written))?;
        let bytes = Some(bytes);
        self.things.insert(
            path.into(),
            Thing {
                bytes,
                written,
                mode,
            },
        );
        Ok(())
    }

    pub fn change(&mut self, path: &str, change: impl FnOnce(&mut Thing)) -> Result<(), No> {
        change(self.things.get_mut(path).ok_or(No::Missing)?);
        Ok(())
    }

    /// Writes into the middle of a file, or behind its end.
    pub fn write_at(&mut self, path: &str, at: usize, new: &[u8]) -> Result<(), No> {
        let written = self.tick();
        self.came += new.len();
        self.change(path, |it| {
            let bytes = it.bytes.get_or_insert_default();
            if bytes.len() < at + new.len() {
                bytes.resize(at + new.len(), 0);
            }
            bytes[at..at + new.len()].copy_from_slice(new);
            it.written = written;
        })
    }

    pub fn make_folder(&mut self, path: &str) -> Result<(), No> {
        self.has_place(path)?;
        if self.things.contains_key(path) {
            return Err(No::There);
        }
        let written = self.tick();
        self.also(path, |at| fs::create_dir(at))?;
        let folder = Thing {
            bytes: None,
            written,
            mode: 0o755,
        };
        self.things.insert(path.into(), folder);
        Ok(())
    }

    /// The names in a folder, with what they are.
    pub fn list(&self, path: &str) -> Result<Vec<(String, Thing)>, No> {
        if !self.is_folder(path) {
            return Err(No::Missing);
        }
        let below = if path.is_empty() {
            String::new()
        } else {
            format!("{path}/")
        };
        let all = self.things.iter().filter_map(|(it, thing)| {
            let name = it.strip_prefix(&below)?;
            (!name.contains('/')).then(|| (name.to_owned(), thing.clone()))
        });
        Ok(all.collect())
    }

    pub fn rename(&mut self, from: &str, to: &str, over: bool) -> Result<(), No> {
        let thing = self.get(from).ok_or(No::Missing)?;
        self.has_place(to)?;
        if format!("{to}/").starts_with(&format!("{from}/")) && from != to {
            return Err(No::There);
        }
        match self.get(to) {
            Some(there) if !over || there.bytes.is_none() || thing.bytes.is_none() => {
                return Err(No::There);
            }
            _ => {}
        }
        if let Some(folder) = self.kept.clone() {
            self.also(from, |at| fs::rename(at, folder.join(to)))?;
        }
        let below = format!("{from}/");
        let all = std::mem::take(&mut self.things);
        for (path, thing) in all {
            let path = match path.strip_prefix(&below) {
                Some(rest) => format!("{to}/{rest}"),
                None if path == from => to.to_owned(),
                None if path == to => continue,
                None => path,
            };
            self.things.insert(path, thing);
        }
        Ok(())
    }

    /// Removes a file, or a folder with nothing in it.
    pub fn remove(&mut self, path: &str) -> Result<(), No> {
        let below = format!("{path}/");
        if self.things.keys().any(|it| it.starts_with(&below)) {
            return Err(No::NotEmpty);
        }
        self.things.remove(path).ok_or(No::Missing)?;
        self.also(path, |at| match at.is_dir() {
            true => fs::remove_dir(at),
            false => fs::remove_file(at),
        })
    }

    pub fn remove_all(&mut self, path: &str) {
        let below = format!("{path}/");
        self.things
            .retain(|it, _| it != path && !it.starts_with(&below));
        let _ = self.also(path, |at| match at.is_dir() {
            true => fs::remove_dir_all(at),
            false => fs::remove_file(at),
        });
    }

    /// Whether the connection should break now, after so many bytes more.
    pub fn breaks(&mut self, bytes: usize) -> bool {
        let Some(left) = &mut self.breaks_after else {
            return false;
        };
        if *left > bytes {
            *left -= bytes;
            return false;
        }
        self.breaks_after = None;
        true
    }
}
