//! Making an organization whole again from a backup and its key.

use crate::backup::{Backup, Found};
use crate::sealed::{Kind, Name, hex, unhex};
use crate::state::{Database, InFolder, It, State, blobs, lines};
use crate::stream::Stream;
use crate::{Error, Result};
use nbk_store::{Key, Store, Unfinished};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// What was restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    /// The state it was restored to.
    pub state: Found,
    /// How many files were written.
    pub files: u64,
    /// How many bytes.
    pub bytes: u64,
    /// What is not as it was in that state, in words. Empty if everything is.
    pub troubles: Vec<String>,
    /// The SHA-256 of files that are lost. The store can say what they were.
    pub lost: Vec<String>,
    /// The IDs of nodes that something in `troubles` is about. The store can say
    /// what they are called.
    pub nodes: Vec<String>,
}

/// What an organization needs and does not have.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Missing {
    /// The SHA-256 of files that something mentions. The store can say what.
    pub files: Vec<String>,
    /// The IDs of nodes whose own database is not there.
    pub nodes: Vec<String>,
}

/// Looks whether everything is there that an organization mentions. For one that
/// was just restored: whatever went wrong on the way, now or when the backup was
/// made, somebody hears of it before they rely on it. It does not read what is in
/// the files.
pub fn missing(store: &Store) -> Result<Missing> {
    let moment = store.moment()?;
    let mut missing = Missing::default();
    for database in moment.databases()? {
        if database.expected && !database.there {
            missing.nodes.extend(node_of(&database.name));
        }
    }
    let mut there = HashSet::new();
    for start in 0..=255 {
        there.extend(moment.blobs(start)?);
    }
    let mentioned = moment.mentioned()?.into_iter();
    let gone = mentioned.filter(|blob| !there.contains(blob));
    missing.files = gone.map(|blob| hex(&blob)).collect();
    Ok(missing)
}

/// The node in `nodes/k29x.db`.
fn node_of(database: &str) -> Option<String> {
    let name = database.strip_prefix("nodes/")?;
    name.strip_suffix(".db").map(str::to_owned)
}

struct Restoring<'a> {
    from: &'a Backup,
    into: &'a Path,
    files: u64,
    bytes: u64,
    troubles: Vec<String>,
    lost: Vec<String>,
    nodes: BTreeSet<String>,
    /// Databases of other states, once one of this state is damaged.
    others: Option<Vec<(Found, HashMap<String, Stream>)>>,
    /// Whether `org.db` is from this state.
    whole: bool,
}

/// Puts a state into a new folder, with the key beside it. After that the folder is
/// a store like any other. `now` is the time in milliseconds since 1970.
///
/// The folder must not have a store in it. If the program dies on the way, nobody
/// can open what is there, and it has to be removed before the next try.
///
/// If something in the backup is damaged, everything else is restored, and the
/// answer says what is missing. A damaged database is taken from the nearest other
/// state that has it whole.
pub fn restore(
    from: &Backup,
    key: &Key,
    state: Option<&str>,
    into: &Path,
    now: i64,
) -> Result<Restored> {
    let all = from.states()?;
    let nothing = || Error::Missing {
        what: "a state in this backup".into(),
    };
    let (found, chosen) = match state {
        Some(name) => {
            let found = all.iter().find(|found| found.name.contains(name));
            let found = found.ok_or_else(|| Error::Missing {
                what: format!("the state {name}"),
            })?;
            (found.clone(), from.state(&found.name)?)
        }
        None => from.last_good()?.ok_or_else(nothing)?,
    };
    let new = Unfinished::begin(into)?;
    let mut restoring = Restoring {
        from,
        into,
        files: 0,
        bytes: 0,
        // What was wrong with the organization when this state was made. It is not
        // in here, or only as it was before, and nobody would know.
        troubles: before(&chosen),
        lost: Vec::new(),
        nodes: BTreeSet::new(),
        others: None,
        whole: true,
    };
    for folder in ["nodes", "logs", "folders", "blobs"] {
        make_folder(&into.join(folder))?;
    }
    restoring.databases(&found, &chosen)?;
    restoring.blobs(&chosen)?;
    restoring.folders(&chosen)?;
    key.write(&into.join("key"))?;
    let Restoring {
        files,
        bytes,
        troubles,
        lost,
        nodes,
        whole,
        ..
    } = restoring;
    // The first start gives out numbers that nobody has seen, so that no device
    // takes new changes for ones it knows.
    nbk_store::say_restored(into, now, whole)?;
    new.finish()?;
    Ok(Restored {
        state: found,
        files,
        bytes,
        troubles,
        lost,
        nodes: nodes.into_iter().collect(),
    })
}

impl Restoring<'_> {
    fn databases(&mut self, found: &Found, state: &State) -> Result<()> {
        let all = match lines::<Database>(self.from, &state.databases) {
            Err(e) if e.is_about_one_thing() => {
                self.troubles.push(format!(
                    "The list of databases is damaged. All of them are from other states. ({e})"
                ));
                Vec::new()
            }
            all => all?,
        };
        let mut all: HashMap<_, _> = all
            .into_iter()
            .map(|db| (db.name, Some(db.stream)))
            .collect();
        if all.is_empty() {
            let others = self
                .others(found)?
                .first()
                .map(|(_, all)| all.keys().cloned());
            all.extend(others.into_iter().flatten().map(|name| (name, None)));
        }
        // Always there, or it is not an organization.
        all.entry("org.db".into()).or_default();
        let mut all: Vec<_> = all.into_iter().collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, stream) in all {
            check(&name)?;
            let wrong = match stream {
                None => Error::Missing { what: name.clone() },
                Some(stream) => match self.file(&*name, &stream) {
                    Ok(()) => continue,
                    Err(e) => e,
                },
            };
            if !wrong.is_about_one_thing() {
                return Err(wrong);
            }
            self.nodes.extend(node_of(&name));
            self.take_from_another(found, &name, &wrong)?;
        }
        Ok(())
    }

    /// Takes a database from the nearest state that has it whole.
    fn take_from_another(&mut self, found: &Found, name: &str, wrong: &Error) -> Result<()> {
        let others = self.others(found)?;
        let streams = others.iter().filter_map(|(state, all)| {
            let stream = all.get(name)?;
            Some((state.clone(), stream.clone()))
        });
        let streams: Vec<_> = streams.collect();
        for (state, stream) in streams {
            match self.file(name, &stream) {
                Ok(()) => {
                    self.whole &= name != "org.db";
                    self.troubles.push(format!(
                        "{name} is damaged in this state. It is as it was in {}.",
                        state.name
                    ));
                    return Ok(());
                }
                Err(e) if e.is_about_one_thing() => {}
                Err(e) => return Err(e),
            }
        }
        if name == "org.db" {
            // Without it nobody knows what the rest is.
            return Err(Error::damaged(
                "org.db",
                format!("it is damaged in every state: {wrong}"),
            ));
        }
        // It may never have been made.
        let _ = std::fs::remove_file(self.into.join(name));
        self.troubles
            .push(format!("{name} is lost. It is damaged in every state."));
        Ok(())
    }

    /// The databases of every other state, the nearest first.
    fn others(&mut self, found: &Found) -> Result<&[(Found, HashMap<String, Stream>)]> {
        if self.others.is_none() {
            let mut states = self.from.states()?;
            states.retain(|state| state.name != found.name);
            states.sort_by_key(|state| (state.at - found.at).abs());
            let mut all = Vec::new();
            for state in states {
                let read = self.from.state(&state.name);
                let read = read.and_then(|it| lines::<Database>(self.from, &it.databases));
                match read {
                    Ok(list) => {
                        let list = list.into_iter().map(|db| (db.name, db.stream));
                        all.push((state, list.collect()));
                    }
                    Err(e) if e.is_about_one_thing() => {}
                    Err(e) => return Err(e),
                }
            }
            self.others = Some(all);
        }
        Ok(self.others.as_deref().unwrap_or_default())
    }

    /// Writes a file. Nothing is flushed on the way: it is not a store before all
    /// of it is.
    fn file(&mut self, inside: impl AsRef<Path>, stream: &Stream) -> Result<()> {
        let path = self.into.join(inside);
        let about = |e| Error::io(&path, &e);
        let mut file = File::create(&path).map_err(about)?;
        stream.read(self.from, &mut |part| file.write_all(part).map_err(about))?;
        self.files += 1;
        self.bytes += stream.bytes;
        Ok(())
    }

    fn blobs(&mut self, state: &State) -> Result<()> {
        let all = match blobs(self.from, &state.blobs) {
            Err(e) if e.is_about_one_thing() => {
                self.troubles.push(format!(
                    "The list of files is damaged, so none is back. ({e})"
                ));
                return Ok(());
            }
            all => all?,
        };
        // In the order they are in the packs, so that each pack is read once.
        let mut order = Vec::with_capacity(all.len());
        for blob in all {
            let name = self.from.seals.name(Kind::Blob, &blob);
            let place = self.from.cache.places(name)?.into_iter().next();
            order.push((place.map(|place| (place.pack, place.start)), blob, name));
        }
        order.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (_, blob, name) in order {
            match self.blob(blob, name) {
                Err(e) if e.is_about_one_thing() => self.lost.push(hex(&blob)),
                done => done?,
            }
        }
        if !self.lost.is_empty() {
            let many = self.lost.len();
            self.troubles.push(match many {
                1 => "1 file is damaged in the backup, and lost.".into(),
                _ => format!("{many} files are damaged in the backup, and lost."),
            });
        }
        Ok(())
    }

    fn blob(&mut self, blob: [u8; 32], name: Name) -> Result<()> {
        let text = hex(&blob);
        let folder = self.into.join("blobs").join(&text[..2]);
        make_folder(&folder)?;
        let path = folder.join(&text[2..]);
        let about = |e| Error::io(&path, &e);
        let (kind, bytes) = self.from.any_piece(name)?;
        let mut hash = Sha256::new();
        let mut long = 0;
        let written = File::create(&path).map_err(about).and_then(|mut file| {
            let mut write = |part: &[u8]| {
                hash.update(part);
                long += part.len() as u64;
                file.write_all(part).map_err(about)
            };
            match kind {
                Kind::LongBlob => {
                    let stream = self.from.long_blob(&bytes)?;
                    stream.read(self.from, &mut write)
                }
                _ => write(&bytes),
            }
        });
        // It is named by what is in it, so this compares it with the original.
        let right = <[u8; 32]>::from(hash.finalize()) == blob;
        if written.is_err() || !right {
            let _ = std::fs::remove_file(&path);
            written?;
            return Err(Error::damaged(text, "it has other bytes"));
        }
        self.files += 1;
        self.bytes += long;
        Ok(())
    }

    fn folders(&mut self, state: &State) -> Result<()> {
        let all = match lines::<InFolder>(self.from, &state.folders) {
            Err(e) if e.is_about_one_thing() => {
                self.troubles.push(format!(
                    "The list of what was in folders of repositories is damaged, so none is \
                     back. ({e})"
                ));
                return Ok(());
            }
            all => all?,
        };
        for line in all {
            let inside = match &line.raw {
                Some(raw) => from_raw(raw),
                None => Some(PathBuf::from(&line.path)),
            };
            let name = format!("{} in {}", line.path, line.node);
            let inside = inside.ok_or_else(|| Error::damaged(&name, "this is no path"))?;
            check(&line.node)?;
            check(&inside)?;
            let root = PathBuf::from("folders").join(&line.node);
            make_folder(&self.into.join(&root))?;
            let path = self.into.join(root).join(inside);
            let about = |e| Error::io(&path, &e);
            match line.it {
                It::Folder => make_folder(&path)?,
                It::Link(to) => link(Path::new(&to), &path).map_err(about)?,
                It::File { stream, runs } => {
                    let written = self.file(&path, &stream);
                    match written {
                        Err(e) if e.is_about_one_thing() => {
                            let _ = std::fs::remove_file(&path);
                            self.nodes.insert(line.node.clone());
                            self.troubles
                                .push(format!("{name} is damaged in the backup, and lost."));
                        }
                        written => {
                            written?;
                            if runs {
                                let_run(&path).map_err(about)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// What was wrong already when a state was made, in words.
pub(crate) fn before(state: &State) -> Vec<String> {
    let all = state.troubles.iter();
    all.map(|what| format!("When this state was made: {what}"))
        .collect()
}

/// Makes a folder, unless it is there.
fn make_folder(folder: &Path) -> Result<()> {
    match std::fs::create_dir(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(Error::io(folder, &e)),
        _ => Ok(()),
    }
}

/// Only paths that stay where they belong. Nobody without the key could have
/// written another one, and still.
fn check(path: impl AsRef<Path>) -> Result<()> {
    let path = path.as_ref();
    let mut parts = path.components();
    match parts.all(|part| matches!(part, Component::Normal(_))) {
        true => Ok(()),
        false => Err(Error::damaged(
            path.display().to_string(),
            "it leads elsewhere",
        )),
    }
}

#[cfg(unix)]
fn from_raw(raw: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(unhex(raw)?).into())
}

#[cfg(not(unix))]
fn from_raw(raw: &str) -> Option<PathBuf> {
    String::from_utf8(unhex(raw)?).ok().map(PathBuf::from)
}

#[cfg(unix)]
fn link(to: &Path, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}

#[cfg(not(unix))]
fn link(to: &Path, at: &Path) -> std::io::Result<()> {
    // Making links needs a right that few have on Windows.
    std::fs::write(at, to.to_string_lossy().as_bytes())
}

#[cfg(unix)]
fn let_run(file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut rights = std::fs::metadata(file)?.permissions();
    rights.set_mode(rights.mode() | 0o111);
    std::fs::set_permissions(file, rights)
}

#[cfg(not(unix))]
fn let_run(_: &Path) -> std::io::Result<()> {
    Ok(())
}
