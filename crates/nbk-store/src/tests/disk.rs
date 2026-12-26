//! A disk that forgets. It writes down everything it is asked to do, and can
//! then say what might be left if the power had gone at any point.
//!
//! What it assumes is harsher than real disks: until a folder is flushed, each
//! name made or removed in it may or may not have been kept, in any mix. Until
//! a file is flushed, its bytes may be all there, cut short, or zeros.

use crate::disk::{Disk, NewFile, OnDisk};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// One thing the disk was asked to do. Files are numbers, so that a file and
/// its name can be lost separately.
#[derive(Debug, Clone, PartialEq)]
pub enum Did {
    MakeFolder(String),
    Create(String, usize),
    Write(usize, Vec<u8>),
    FlushFile(usize),
    Rename(String, String),
    Remove(String),
    FlushFolder(String),
    /// Not the disk: the store told somebody this blob is safe.
    Confirmed(String, Vec<u8>),
}

/// What is on a disk: folders, and files with their bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Contents {
    pub folders: BTreeSet<String>,
    pub files: BTreeMap<String, Vec<u8>>,
}

/// A change to the names in a folder that was not flushed yet.
#[derive(Clone)]
enum Name {
    Folder(String),
    File(String, usize),
    Gone(String),
}

impl Name {
    fn path(&self) -> &str {
        match self {
            Name::Folder(p) | Name::File(p, _) | Name::Gone(p) => p,
        }
    }
}

#[derive(Default, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Names {
    folders: BTreeSet<String>,
    files: BTreeMap<String, usize>,
}

impl Names {
    fn apply(&mut self, change: &Name) {
        match change {
            Name::Folder(p) => drop(self.folders.insert(p.clone())),
            Name::File(p, file) => drop(self.files.insert(p.clone(), *file)),
            Name::Gone(p) => drop(self.files.remove(p)),
        }
    }
}

/// Everything that could be left if the power went after these steps.
pub fn after_losing_power(steps: &[Did]) -> BTreeSet<Contents> {
    // `now` is what running programs see, `kept` is what was flushed.
    let (mut now, mut kept) = (Names::default(), Names::default());
    let mut pending: Vec<Name> = Vec::new();
    let mut bytes: BTreeMap<usize, (Vec<u8>, usize)> = BTreeMap::new();
    for step in steps {
        let mut change = |change: Name| {
            now.apply(&change);
            pending.push(change);
        };
        match step {
            Did::MakeFolder(p) => change(Name::Folder(p.clone())),
            Did::Create(p, file) => {
                bytes.insert(*file, (Vec::new(), 0));
                change(Name::File(p.clone(), *file));
            }
            Did::Write(file, more) => bytes.get_mut(file).unwrap().0.extend(more),
            Did::FlushFile(file) => {
                let (all, flushed) = bytes.get_mut(file).unwrap();
                *flushed = all.len();
            }
            Did::Rename(from, to) => {
                let file = now.files[from];
                now.apply(&Name::File(to.clone(), file));
                now.apply(&Name::Gone(from.clone()));
                pending.push(Name::File(to.clone(), file));
                pending.push(Name::Gone(from.clone()));
            }
            Did::Remove(p) => change(Name::Gone(p.clone())),
            Did::FlushFolder(folder) => pending.retain(|change| {
                let here = parent(change.path()) == folder;
                if here {
                    kept.apply(change);
                }
                !here
            }),
            Did::Confirmed(..) => {}
        }
    }
    // Folders that never had a file in them are left out. Whether they were
    // kept makes no difference, because opening the store makes them again.
    let files: Vec<String> = pending
        .iter()
        .filter(|change| !matches!(change, Name::Folder(_)))
        .map(|change| change.path().to_owned())
        .chain(now.files.into_keys())
        .collect();
    let holds_a_file = |folder: &str| {
        let inside = format!("{folder}/");
        files.iter().any(|f| f.starts_with(&inside))
    };
    kept.folders.retain(|f| holds_a_file(f));
    pending.retain(|c| !matches!(c, Name::Folder(f) if !holds_a_file(f)));

    // One name goes through its changes in order, so it can be in any state it
    // passed through. Different names are independent of each other, so every
    // mix of those is tried.
    let mut all = vec![kept];
    let paths: BTreeSet<String> = pending.iter().map(|c| c.path().to_owned()).collect();
    for path in paths {
        let changes: Vec<_> = pending.iter().filter(|c| c.path() == path).collect();
        let before = std::mem::take(&mut all);
        let mut seen = BTreeSet::new();
        for mut names in before {
            seen.insert(names.clone());
            for change in &changes {
                names.apply(change);
                seen.insert(names.clone());
            }
        }
        all.extend(seen);
    }
    let mut out = BTreeSet::new();
    for names in &all {
        for damage in [Damage::None, Damage::Cut, Damage::Zeros] {
            out.insert(contents(names, &bytes, damage));
        }
    }
    out
}

#[derive(Clone, Copy)]
enum Damage {
    None,
    Cut,
    Zeros,
}

fn contents(names: &Names, bytes: &BTreeMap<usize, (Vec<u8>, usize)>, damage: Damage) -> Contents {
    // Something in a folder is only there if the folder is. Folders come before
    // what is in them, because the names are sorted.
    let mut folders = BTreeSet::new();
    for folder in &names.folders {
        if parent(folder) == "/" || folders.contains(parent(folder)) {
            folders.insert(folder.clone());
        }
    }
    let files = names
        .files
        .iter()
        .filter(|(p, _)| folders.contains(parent(p)));
    let files = files.map(|(p, file)| {
        let (all, flushed) = &bytes[file];
        let mut left = all.clone();
        match damage {
            Damage::None => {}
            Damage::Cut => left.truncate(flushed + (all.len() - flushed) / 2),
            Damage::Zeros => left[*flushed..].fill(0),
        }
        (p.clone(), left)
    });
    let files = files.collect();
    Contents { folders, files }
}

/// The folder something is in. Paths here are plain text from the top, because
/// comparing thousands of real ones takes most of the time.
fn parent(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((folder, _)) => folder,
    }
}

fn text(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

/// The disk itself.
#[derive(Default, Clone)]
pub struct Forgetful(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    did: Vec<Did>,
    folders: BTreeSet<String>,
    files: BTreeMap<String, usize>,
    bytes: Vec<Vec<u8>>,
}

impl Forgetful {
    /// A disk with something on it already.
    pub fn with(contents: &Contents) -> Self {
        let disk = Self::default();
        for folder in &contents.folders {
            disk.make_folder(Path::new(folder)).unwrap();
        }
        for (path, bytes) in &contents.files {
            let mut file = disk.create(Path::new(path)).unwrap();
            file.write_all(bytes).unwrap();
        }
        disk.0.lock().unwrap().did.clear();
        disk
    }
    /// A disk that did all this, with the power still on. `/store` was there
    /// before.
    pub fn after(steps: &[Did]) -> Self {
        let disk = Self::default();
        disk.0.lock().unwrap().folders.insert("/store".into());
        let mut files = Vec::new();
        for step in steps {
            match step {
                Did::MakeFolder(p) => disk.make_folder(Path::new(p)).unwrap(),
                Did::Create(p, _) => files.push(disk.create(Path::new(p)).unwrap()),
                Did::Write(file, bytes) => files[*file].write_all(bytes).unwrap(),
                Did::FlushFile(file) => files[*file].flush_to_disk().unwrap(),
                Did::Rename(a, b) => disk.rename(Path::new(a), Path::new(b)).unwrap(),
                Did::Remove(p) => disk.remove(Path::new(p)).unwrap(),
                Did::FlushFolder(p) => disk.flush_folder(Path::new(p)).unwrap(),
                Did::Confirmed(blob, bytes) => disk.confirmed(blob, bytes),
            }
        }
        disk
    }
    pub fn did(&self) -> Vec<Did> {
        self.0.lock().unwrap().did.clone()
    }
    /// Notes that the store said a blob is safe.
    pub fn confirmed(&self, blob: &str, bytes: &[u8]) {
        let said = Did::Confirmed(blob.to_owned(), bytes.to_vec());
        self.0.lock().unwrap().did.push(said);
    }
}

fn missing() -> io::Error {
    io::ErrorKind::NotFound.into()
}

impl Disk for Forgetful {
    fn make_folder(&self, folder: &Path) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.folders.insert(text(folder)) {
            state.did.push(Did::MakeFolder(text(folder)));
        }
        Ok(())
    }

    fn create(&self, file: &Path) -> io::Result<Box<dyn NewFile>> {
        let mut state = self.0.lock().unwrap();
        if !state.folders.contains(parent(&text(file))) {
            return Err(missing());
        }
        if state.files.contains_key(&text(file)) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let number = state.bytes.len();
        state.bytes.push(Vec::new());
        state.files.insert(text(file), number);
        state.did.push(Did::Create(text(file), number));
        Ok(Box::new(Writing(self.clone(), number)))
    }

    fn open(&self, file: &Path) -> io::Result<Box<dyn OnDisk>> {
        let state = self.0.lock().unwrap();
        let number = state.files.get(&text(file)).ok_or_else(missing)?;
        Ok(Box::new(io::Cursor::new(state.bytes[*number].clone())))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        if !state.folders.contains(parent(&text(to))) {
            return Err(missing());
        }
        let number = state.files.remove(&text(from)).ok_or_else(missing)?;
        state.files.insert(text(to), number);
        state.did.push(Did::Rename(text(from), text(to)));
        Ok(())
    }

    fn remove(&self, file: &Path) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        state.files.remove(&text(file)).ok_or_else(missing)?;
        state.did.push(Did::Remove(text(file)));
        Ok(())
    }

    fn list(&self, folder: &Path) -> io::Result<Vec<String>> {
        let state = self.0.lock().unwrap();
        let inside = format!("{}/", text(folder));
        // Folders too, and only what is right in it, like any disk.
        let all = state.files.keys().chain(&state.folders);
        let names = all.filter_map(|p| p.strip_prefix(&inside));
        let names = names.filter(|name| !name.contains('/'));
        Ok(names.map(str::to_owned).collect())
    }

    fn size(&self, file: &Path) -> io::Result<u64> {
        let state = self.0.lock().unwrap();
        let number = state.files.get(&text(file)).ok_or_else(missing)?;
        Ok(state.bytes[*number].len() as u64)
    }

    fn flush_folder(&self, folder: &Path) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        state.did.push(Did::FlushFolder(text(folder)));
        Ok(())
    }
}

struct Writing(Forgetful, usize);

impl Write for Writing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut state = self.0.0.lock().unwrap();
        state.bytes[self.1].extend(bytes);
        state.did.push(Did::Write(self.1, bytes.to_vec()));
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl NewFile for Writing {
    fn flush_to_disk(&mut self) -> io::Result<()> {
        self.0.0.lock().unwrap().did.push(Did::FlushFile(self.1));
        Ok(())
    }
}
