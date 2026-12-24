//! What was typed and is not in the file yet, on disk. A change is only
//! confirmed after it is here, so a server that dies loses nothing.
//!
//! One file for each text that is open. Its first line is the state of the text
//! at some moment, and each line after it is one change.

use crate::room::State;
use crate::say::Update;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// One line.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Line {
    Start(Box<State>),
    Update(Update),
    /// This version is being saved, with this name for the request. If the
    /// server dies now, sending it again finds out whether it was.
    Saving {
        version: u64,
        request: String,
    },
}

/// A save that may or may not have happened.
#[derive(Debug)]
pub struct Unsure {
    /// What was being saved.
    pub state: State,
    /// The name of the request.
    pub request: String,
}

/// What was found in a journal.
#[derive(Debug)]
pub struct Found {
    /// The text as it was last confirmed.
    pub state: State,
    /// The changes that are still known.
    pub updates: Vec<Update>,
    /// A save that was under way.
    pub unsure: Option<Unsure>,
}

/// The journal of one text.
pub struct Journal {
    path: PathBuf,
    file: File,
}

/// Writes a file and its name so that they survive losing power.
fn put(path: &Path, bytes: &[u8]) -> io::Result<File> {
    let new = path.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&new, path)?;
    flush_folder(path)?;
    Ok(file)
}

fn flush_folder(path: &Path) -> io::Result<()> {
    // Windows cannot flush a folder.
    if let (true, Some(folder)) = (cfg!(unix), path.parent()) {
        File::open(folder)?.sync_all()?;
    }
    Ok(())
}

fn line(line: &Line) -> io::Result<Vec<u8>> {
    let mut out = serde_json::to_vec(line)?;
    out.push(b'\n');
    Ok(out)
}

impl Journal {
    /// Starts a new one, in place of an old one with the same name.
    pub fn start(path: PathBuf, state: &State) -> io::Result<Self> {
        put(&path, &line(&Line::Start(Box::new(state.clone())))?)?;
        let file = OpenOptions::new().append(true).open(&path)?;
        Ok(Self { path, file })
    }

    /// Adds changes. When this returns, they are safe.
    pub fn add(&mut self, updates: &[Update]) -> io::Result<()> {
        let mut bytes = Vec::new();
        for update in updates {
            bytes.extend(line(&Line::Update(update.clone()))?);
        }
        if bytes.is_empty() {
            return Ok(());
        }
        self.write(&bytes)
    }

    /// Says that a version is about to be saved.
    pub fn saving(&mut self, version: u64, request: &str) -> io::Result<()> {
        let request = request.to_owned();
        self.write(&line(&Line::Saving { version, request })?)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.file.write_all(bytes)?;
        self.file.sync_all()
    }

    /// Begins again from this state, once the file has what came before.
    pub fn again(&mut self, state: &State) -> io::Result<()> {
        *self = Self::start(self.path.clone(), state)?;
        Ok(())
    }

    /// Everything is in the file, so the journal goes. What stays is which
    /// changes were taken, for editors that come back later.
    pub fn end(self, state: &State) -> io::Result<()> {
        let past = Past {
            accepted: state.accepted.clone(),
        };
        put(
            &self.path.with_extension("past"),
            &serde_json::to_vec(&past)?,
        )?;
        fs::remove_file(&self.path)?;
        flush_folder(&self.path)
    }
}

/// Reads a journal. A last line that was cut off was never confirmed.
pub fn read(path: &Path) -> io::Result<Option<Found>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut found: Option<Found> = None;
    for one in bytes.split_inclusive(|byte| *byte == b'\n') {
        let Some(one) = one.strip_suffix(b"\n") else {
            break;
        };
        match (serde_json::from_slice(one)?, &mut found) {
            (Line::Start(state), found) => {
                *found = Some(Found {
                    state: *state,
                    updates: Vec::new(),
                    unsure: None,
                });
            }
            (Line::Update(update), Some(found)) => {
                let added = found.state.add(&update);
                added.map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                found.updates.push(update);
            }
            (Line::Saving { version, request }, Some(found)) if version == found.state.version => {
                let state = found.state.clone();
                found.unsure = Some(Unsure { state, request });
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a journal without a start",
                ));
            }
        }
    }
    Ok(found)
}

#[derive(Default, Serialize, Deserialize)]
struct Past {
    accepted: BTreeMap<String, u64>,
}

/// Which changes were taken the last times this text was open.
pub fn past(path: &Path) -> io::Result<BTreeMap<String, u64>> {
    match fs::read(path.with_extension("past")) {
        Ok(bytes) => Ok(serde_json::from_slice::<Past>(&bytes)?.accepted),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e),
    }
}
