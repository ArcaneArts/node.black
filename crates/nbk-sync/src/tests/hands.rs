//! Somebody who works in a real folder, with programs that save the way real
//! programs do. Also while the device is in the middle of something.

use super::play::Dice;
use crate::cache::hash_of;
use crate::folder::disk::{Disk, ThisDisk};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// What somebody did in folders, for looking at the end whether it is there.
#[derive(Default)]
pub struct Deeds {
    /// Contents that somebody saved, and what they saw before.
    pub saved: Vec<(String, Option<String>)>,
    /// Contents that somebody removed.
    pub thrown: BTreeSet<String>,
    pub story: Vec<String>,
    count: u64,
}

/// One person at one folder.
pub struct Hands {
    pub root: PathBuf,
    pub dice: Dice,
    pub deeds: Rc<RefCell<Deeds>>,
    pub name: &'static str,
    /// A file that is still being written.
    open: Option<(PathBuf, Vec<u8>)>,
}

const NAMES: &[&str] = &[
    "plan.md",
    "Plan.md",
    "notes.txt",
    "a",
    "docs",
    "work",
    "x.bin",
    "Caf\u{e9}.txt",
];

fn ours(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == ".node.black")
}

/// Everything below a folder: folders and files, without ours and without links.
pub fn below(folder: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut folders, mut files) = (vec![folder.to_owned()], Vec::new());
    let mut at = 0;
    while at < folders.len() {
        let mut inside: Vec<PathBuf> = match fs::read_dir(&folders[at]) {
            Ok(all) => all.flatten().map(|entry| entry.path()).collect(),
            Err(_) => vec![],
        };
        inside.sort();
        for path in inside.into_iter().filter(|path| !ours(path)) {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                folders.push(path);
            } else if meta.is_file() && !path.ends_with(".DS_Store") {
                files.push(path);
            }
        }
        at += 1;
    }
    (folders, files)
}

fn hash_at(path: &Path) -> Option<String> {
    fs::read(path).ok().map(|bytes| hash_of(&bytes))
}

impl Hands {
    pub fn new(root: PathBuf, name: &'static str, seed: u64, deeds: &Rc<RefCell<Deeds>>) -> Self {
        Self {
            root,
            dice: Dice::new(seed),
            deeds: deeds.clone(),
            name,
            open: None,
        }
    }

    fn words(&mut self) -> Vec<u8> {
        let count = {
            let mut deeds = self.deeds.borrow_mut();
            deeds.count += 1;
            deeds.count
        };
        let more = "and more ".repeat(self.dice.below(4) * self.dice.below(20));
        format!("disk version {count} {more}").into_bytes()
    }

    fn say(&self, what: String) {
        let what = format!("{} on the disk {what}", self.name);
        if std::env::var("NBK_SEED").is_ok() {
            eprintln!("{what}");
        }
        self.deeds.borrow_mut().story.push(what);
    }

    fn short(&self, path: &Path) -> String {
        let within = path.strip_prefix(&self.root).unwrap_or(path);
        within.display().to_string()
    }

    fn saved(&self, bytes: &[u8], on: Option<String>) {
        self.deeds.borrow_mut().saved.push((hash_of(bytes), on));
    }

    /// Everything in something that is about to go.
    fn throw(&self, path: &Path) {
        let (_, mut files) = below(path);
        files.push(path.to_owned());
        let hashes = files.iter().filter_map(|file| hash_at(file));
        self.deeds.borrow_mut().thrown.extend(hashes);
    }

    /// Finishes what is still being written.
    pub fn finish(&mut self) {
        let Some((path, bytes)) = self.open.take() else {
            return;
        };
        // Whoever has a file open writes to the place where they began, over
        // whatever is there by now.
        let on = hash_at(&path);
        if fs::write(&path, &bytes).is_ok() {
            self.saved(&bytes, on);
            self.say(format!("finishes {}", self.short(&path)));
        } else {
            self.deeds.borrow_mut().thrown.insert(hash_of(&bytes));
        }
    }

    /// Does one thing, the way a person or a program would.
    pub fn meddle(&mut self) {
        if !self.root.is_dir() {
            return;
        }
        if self.open.is_some() && self.dice.often(60) {
            return self.finish();
        }
        let (folders, files) = below(&self.root);
        let Some(folder) = self.dice.pick(&folders).cloned() else {
            return;
        };
        let name = *self.dice.pick(NAMES).unwrap();
        let file = self.dice.pick(&files).cloned();
        match self.dice.below(100) {
            0..18 => {
                // Writes over what is there, as simple programs do.
                let Some(file) = file else { return };
                let (on, bytes) = (hash_at(&file), self.words());
                if fs::write(&file, &bytes).is_ok() {
                    self.say(format!(
                        "writes {} {}",
                        self.short(&file),
                        &hash_of(&bytes)[..6]
                    ));
                    self.saved(&bytes, on);
                }
            }
            18..28 => {
                // A new file that takes the name of the old one, as TextEdit and
                // most others do.
                let Some(file) = file else { return };
                let aside = file.with_file_name(".saving.tmp");
                let (on, bytes) = (hash_at(&file), self.words());
                if fs::write(&aside, &bytes).is_ok() && fs::rename(&aside, &file).is_ok() {
                    self.say(format!(
                        "replaces {} {}",
                        self.short(&file),
                        &hash_of(&bytes)[..6]
                    ));
                    self.saved(&bytes, on);
                }
            }
            28..34 => {
                // The old one out of the way, a new one, and the old one gone, as
                // Vim does.
                let Some(file) = file else { return };
                let backup = file.with_extension("bak~");
                let (on, bytes) = (hash_at(&file), self.words());
                if fs::rename(&file, &backup).is_ok() && fs::write(&file, &bytes).is_ok() {
                    let _ = fs::remove_file(&backup);
                    self.say(format!(
                        "saves {} {}",
                        self.short(&file),
                        &hash_of(&bytes)[..6]
                    ));
                    self.saved(&bytes, on);
                }
            }
            34..40 => {
                // Half of it now and the rest later.
                let Some(file) = file.filter(|_| self.open.is_none()) else {
                    return;
                };
                let (on, bytes) = (hash_at(&file), self.words());
                if fs::write(&file, &bytes[..bytes.len() / 2]).is_ok() {
                    self.say(format!(
                        "begins {} {}",
                        self.short(&file),
                        &hash_of(&bytes)[..6]
                    ));
                    self.saved(&bytes, on);
                    self.open = Some((file, bytes));
                }
            }
            40..58 => {
                let path = folder.join(name);
                if fs::symlink_metadata(&path).is_ok() {
                    return;
                }
                let bytes = match self.dice.often(15) {
                    true => b"the same everywhere".to_vec(),
                    false => self.words(),
                };
                if fs::write(&path, &bytes).is_ok() {
                    self.say(format!(
                        "makes {} {}",
                        self.short(&path),
                        &hash_of(&bytes)[..6]
                    ));
                    self.saved(&bytes, None);
                }
            }
            58..66 => {
                let path = folder.join(name);
                if fs::create_dir(&path).is_ok() {
                    self.say(format!("makes the folder {}", self.short(&path)));
                }
            }
            66..84 => {
                let all: Vec<PathBuf> = files.iter().chain(&folders[1..]).cloned().collect();
                let Some(from) = self.dice.pick(&all).cloned() else {
                    return;
                };
                let folder = match self.dice.often(60) {
                    true => folder,
                    false => from.parent().unwrap().to_owned(),
                };
                let name = match self.dice.often(60) {
                    true => name.into(),
                    false => from.file_name().unwrap().to_owned(),
                };
                let to = folder.join(name);
                let taken = fs::symlink_metadata(&to).is_ok();
                // On some disks two names that differ in letter case are two files.
                let number = |path: &Path| ThisDisk.look(path).ok().flatten().map(|it| it.file);
                let only_letters = from.parent() == to.parent()
                    && from.as_os_str().eq_ignore_ascii_case(to.as_os_str())
                    && number(&from) == number(&to);
                if (taken && !only_letters) || to.starts_with(&from) && to != from {
                    return;
                }
                if self
                    .open
                    .as_ref()
                    .is_some_and(|(open, _)| open.starts_with(&from))
                {
                    self.finish();
                }
                if from != to && fs::rename(&from, &to).is_ok() {
                    self.say(format!(
                        "moves {} to {}",
                        self.short(&from),
                        self.short(&to)
                    ));
                }
            }
            84..92 => {
                let all: Vec<PathBuf> = files.iter().chain(&folders[1..]).cloned().collect();
                let Some(path) = self.dice.pick(&all).cloned() else {
                    return;
                };
                if self
                    .open
                    .as_ref()
                    .is_some_and(|(open, _)| open.starts_with(&path))
                {
                    self.finish();
                }
                self.throw(&path);
                let done = match path.is_dir() {
                    true => fs::remove_dir_all(&path),
                    false => fs::remove_file(&path),
                };
                if done.is_ok() {
                    self.say(format!("removes {}", self.short(&path)));
                }
            }
            92..95 => {
                // Somebody copies a file and gets another one with the same in it.
                let Some(file) = file else { return };
                let to = folder.join(name);
                if fs::symlink_metadata(&to).is_err() && fs::copy(&file, &to).is_ok() {
                    self.say(format!(
                        "copies {} to {}",
                        self.short(&file),
                        self.short(&to)
                    ));
                }
            }
            95..97 => {
                // Another time and the same contents.
                let Some(file) = file else { return };
                let then = std::time::SystemTime::UNIX_EPOCH
                    + std::time::Duration::from_secs(self.dice.below(2_000_000_000) as u64);
                if let Ok(open) = fs::File::options().write(true).open(&file) {
                    let _ = open.set_modified(then);
                }
            }
            97..99 =>
            {
                #[cfg(unix)]
                if fs::symlink_metadata(folder.join("a link")).is_err() {
                    let _ = std::os::unix::fs::symlink("/", folder.join("a link"));
                }
            }
            _ => {
                let _ = fs::write(folder.join(".DS_Store"), "x");
            }
        }
    }
}
