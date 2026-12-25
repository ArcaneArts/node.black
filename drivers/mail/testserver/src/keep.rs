//! Keeps everything in a folder, so that a demo has its mail again after a
//! restart.
//!
//! ```text
//! server.json                  passwords, other addresses, the last validity
//! folders/<hash>.json          one folder of somebody: numbers, flags, times
//! letters/<hash>.eml           each letter once, however many got it
//! ```
//!
//! What a client was told has to be there after a restart, numbers and all. A
//! client asks for "everything since change 40", and would miss things if the
//! numbers started over. So every change is written before anybody hears of it,
//! and a folder that cannot be read again stops the server from starting. Coming
//! back empty would tell every client that its mail was deleted.

use crate::state::{Account, Folder, Message, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, mem};

/// Where things are kept, and what is there already.
pub(crate) struct Keep {
    at: PathBuf,
    /// Each folder as it was last written.
    written: BTreeMap<(String, String), Mark>,
    top: Vec<u8>,
}

/// Changes whenever something in a folder does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    validity: u32,
    next: u32,
    modseq: u64,
    count: usize,
}

impl From<&Folder> for Mark {
    fn from(folder: &Folder) -> Self {
        Self {
            validity: folder.validity,
            next: folder.next,
            modseq: folder.modseq,
            count: folder.messages.len(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Top {
    validity: u32,
    aliases: BTreeMap<String, String>,
    /// Addresses with their passwords, in the open: nobody real has one here.
    accounts: BTreeMap<String, String>,
    /// Every folder there has to be, as an address and a name.
    folders: BTreeSet<(String, String)>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    special: Option<String>,
    validity: u32,
    next: u32,
    modseq: u64,
    messages: Vec<Letter>,
}

#[derive(Serialize, Deserialize)]
struct Letter {
    uid: u32,
    flags: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    labels: BTreeSet<String>,
    at: i64,
    modseq: u64,
    letter: String,
}

/// The special folders, because a folder only has the names we know.
const SPECIAL: [&str; 6] = [
    "\\All",
    "\\Archive",
    "\\Drafts",
    "\\Junk",
    "\\Sent",
    "\\Trash",
];

fn hash(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Where a folder is kept. Its name can have anything in it, so it is not used
/// as the name of a file.
fn place((address, folder): &(String, String)) -> String {
    format!(
        "folders/{}.json",
        hash(format!("{address}\0{folder}").as_bytes())
    )
}

fn broken(at: &Path, why: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::InvalidData, format!("{}: {why}", at.display()))
}

fn read<T: for<'a> Deserialize<'a>>(at: &Path) -> Result<T> {
    let bytes = fs::read(at).map_err(|e| Error::new(e.kind(), format!("{}: {e}", at.display())))?;
    serde_json::from_slice(&bytes).map_err(|e| broken(at, e))
}

/// Replaces a file in one step, so it is never cut in half.
fn write(at: &Path, bytes: &[u8]) -> Result<()> {
    let half = at.with_extension("new");
    fs::write(&half, bytes)?;
    fs::rename(&half, at)
}

impl Keep {
    /// Reads what is in a folder into an empty state, or starts there.
    pub fn open(at: &Path, state: &mut State) -> Result<Self> {
        for inside in ["folders", "letters"] {
            fs::create_dir_all(at.join(inside))?;
        }
        let mut keep = Self {
            at: at.to_owned(),
            written: BTreeMap::new(),
            top: vec![],
        };
        let top = at.join("server.json");
        if !fs::exists(&top)? {
            // Letters without the list of who has them: something is gone.
            if fs::read_dir(at.join("folders"))?.next().is_some() {
                return Err(broken(&top, "is missing, and there is mail here"));
            }
            return Ok(keep);
        }
        let top: Top = read(&top)?;
        state.validity = top.validity;
        state.aliases = top.aliases;
        for (address, password) in top.accounts {
            let folders = BTreeMap::new();
            state
                .accounts
                .insert(address, Account { password, folders });
        }
        for key in top.folders {
            let folder = keep.folder(&at.join(place(&key)))?;
            keep.written.insert(key.clone(), Mark::from(&folder));
            let (address, name) = key;
            let account = state.accounts.get_mut(&address);
            let account = account.ok_or_else(|| broken(at, format!("nobody is {address}")))?;
            account.folders.insert(name, folder);
        }
        keep.top = keep.top_of(state)?;
        Ok(keep)
    }

    fn folder(&self, at: &Path) -> Result<Folder> {
        let kept: Kept = read(at)?;
        let mut messages = Vec::with_capacity(kept.messages.len());
        for one in kept.messages {
            let file = self.letter(&one.letter);
            let bytes = fs::read(&file).map_err(|e| broken(&file, e))?;
            messages.push(Message {
                uid: one.uid,
                flags: one.flags,
                labels: one.labels,
                at: one.at,
                modseq: one.modseq,
                bytes: bytes.into(),
                kept: Some(one.letter.into()),
            });
        }
        let special = kept.special.as_deref();
        Ok(Folder {
            special: SPECIAL.into_iter().find(|name| Some(*name) == special),
            validity: kept.validity,
            next: kept.next,
            modseq: kept.modseq,
            messages,
        })
    }

    fn letter(&self, hash: &str) -> PathBuf {
        self.at.join("letters").join(format!("{hash}.eml"))
    }

    fn top_of(&self, state: &State) -> Result<Vec<u8>> {
        let accounts = state.accounts.iter();
        let folders = accounts.clone().flat_map(|(address, account)| {
            let names = account.folders.keys();
            names.map(|name| (address.clone(), name.clone()))
        });
        let top = Top {
            validity: state.validity,
            aliases: state.aliases.clone(),
            folders: folders.collect(),
            accounts: accounts
                .map(|(address, account)| (address.clone(), account.password.clone()))
                .collect(),
        };
        Ok(serde_json::to_vec_pretty(&top)?)
    }

    /// Writes down whatever is different from the last time.
    pub fn save(&mut self, state: &mut State) -> Result<()> {
        let mut now = BTreeMap::new();
        for (address, account) in &mut state.accounts {
            for (name, folder) in &mut account.folders {
                let (key, mark) = ((address.clone(), name.clone()), Mark::from(&*folder));
                if self.written.get(&key) != Some(&mark) {
                    self.save_folder(&self.at.join(place(&key)), folder)?;
                    // Already now. If something below fails, the next change
                    // does not have to write this one again.
                    self.written.insert(key.clone(), mark);
                }
                now.insert(key, mark);
            }
        }
        // The list after the folders in it, so it never names one that is not
        // there. One that is gone is removed after the list no longer has it.
        let top = self.top_of(state)?;
        if top != self.top {
            write(&self.at.join("server.json"), &top)?;
            self.top = top;
        }
        for gone in mem::replace(&mut self.written, now).into_keys() {
            if !self.written.contains_key(&gone) {
                fs::remove_file(self.at.join(place(&gone)))?;
            }
        }
        Ok(())
    }

    fn save_folder(&self, at: &Path, folder: &mut Folder) -> Result<()> {
        let mut messages = Vec::with_capacity(folder.messages.len());
        for message in &mut folder.messages {
            let letter = match &message.kept {
                Some(letter) => letter.clone(),
                None => {
                    let bytes = message.bytes.get();
                    let letter: Arc<str> = hash(&bytes).into();
                    let file = self.letter(&letter);
                    if !fs::exists(&file)? {
                        write(&file, &bytes)?;
                    }
                    message.kept = Some(letter.clone());
                    letter
                }
            };
            messages.push(Letter {
                uid: message.uid,
                flags: message.flags.clone(),
                labels: message.labels.clone(),
                at: message.at,
                modseq: message.modseq,
                letter: letter.to_string(),
            });
        }
        let kept = Kept {
            special: folder.special.map(str::to_owned),
            validity: folder.validity,
            next: folder.next,
            modseq: folder.modseq,
            messages,
        };
        write(at, &serde_json::to_vec(&kept)?)
    }
}
