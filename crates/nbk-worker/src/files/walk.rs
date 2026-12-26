//! The way to a file, one step at a time.
//!
//! A path comes from the other side, and what is on the disk can change at any
//! moment. So nothing here looks at a path and then opens it. Each folder on the way
//! is opened from the one before, never through a link, and stays open. A link is
//! read, and what it says is walked the same way, beginning at a folder that is open
//! already. So there is no moment in which something else could take its place, and
//! no way out of a folder that is given.
//!
//! The folder of this program is known by what it is and not by its name. Whoever
//! walks into it does not get in, whatever it is called by then.

use super::names;
use crate::settings::Files;
use crate::{Home, Result};
use cap_fs_ext::{DirExt as _, MetadataExt as _};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, Metadata};
use nbk_link::files::Why;
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};

/// How many links one path may go through.
const LINKS: usize = 40;

/// Something that is not done, with why.
pub(super) type Not = (Why, String);
type Answer<T> = std::result::Result<T, Not>;

/// What makes a file or folder the same one, whatever it is called.
type Same = (u64, u64);

fn same(meta: &Metadata) -> Same {
    (meta.dev(), meta.ino())
}

/// A folder that is given.
#[derive(Debug, Clone)]
pub(super) struct Given {
    /// What it is called in a path.
    pub name: String,
    path: PathBuf,
    pub change: bool,
}

/// Everything that somebody can reach.
#[derive(Debug, Clone)]
pub(super) struct Reach {
    pub given: Vec<Given>,
    /// The folder of this program, and the one with its jobs, which have secrets in
    /// their environment.
    own: Vec<Same>,
    /// The same, and every folder they are in. None of them goes anywhere.
    stays: Vec<Same>,
}

/// The end of a way.
#[derive(Debug)]
pub(super) struct Spot<'a> {
    pub given: &'a Given,
    /// Every folder on the way, all open. The first is the one that is given.
    way: Vec<(OsString, Dir)>,
    /// Its name in the last of them. `None` for that folder itself.
    pub name: Option<OsString>,
    /// What is there, if something is. Never a link, unless it was not to be followed.
    pub meta: Option<Metadata>,
}

/// What to do with a link at the end.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Last {
    /// It stands for what it leads to.
    Follow,
    /// It is the thing itself, such as for giving it another name.
    Stay,
}

pub(super) fn not(e: &io::Error) -> Not {
    use io::ErrorKind::*;
    let why = match e.kind() {
        NotFound | NotADirectory => return missing(),
        AlreadyExists | DirectoryNotEmpty => Why::Taken,
        StorageFull | QuotaExceeded => Why::Full,
        PermissionDenied | ReadOnlyFilesystem => Why::Closed,
        _ => Why::Other,
    };
    let more = match why {
        Why::Closed if cfg!(target_os = "macos") => {
            ". On a Mac, its owner allows it for the program that runs nbk, in System Settings \
             under Privacy & Security, Full Disk Access"
        }
        _ => "",
    };
    (why, format!("the computer says: {e}{more}"))
}

pub(super) fn missing() -> Not {
    (Why::Missing, "it is not there".into())
}

fn outside() -> Not {
    let text = "it leads out of the folders that this computer gives";
    (Why::Closed, text.into())
}

fn ours() -> Not {
    let text = "the program of this computer is in there, and stays closed";
    (Why::Closed, text.into())
}

/// A name for each folder, that no other has.
fn named(path: &Path, taken: &[Given]) -> String {
    let last = path.file_name().map(names::write);
    let base = last.unwrap_or_else(|| "Computer".into());
    let mut name = base.clone();
    let mut number = 2;
    while taken.iter().any(|one| one.name == name) {
        name = format!("{base} {number}");
        number += 1;
    }
    name
}

impl Reach {
    pub(super) fn new(settings: &Files, home: &Home) -> Result<Self> {
        let look = |path: &Path| {
            let dir = Dir::open_ambient_dir(path, ambient_authority());
            let meta = dir.and_then(|dir| dir.dir_metadata());
            meta.map(|meta| same(&meta))
        };
        let ours = look(home.path()).map_err(|e| format!("{}: {e}", home.path().display()))?;
        let mut own = vec![ours];
        // There is none before the first start that knows about jobs.
        own.extend(look(&crate::jobs::folder_of(home)).ok());
        let above = home.path().ancestors().skip(1);
        let stays = above.filter_map(|one| look(one).ok());
        let stays = stays.chain(own.iter().copied()).collect();
        let mut given: Vec<Given> = Vec::new();
        for folder in &settings.folders {
            // One that is not there right now, such as a disk, is not given right now.
            let Ok(path) = folder.path.canonicalize() else {
                continue;
            };
            // Nor is one in our own folder.
            let is_ours = path
                .ancestors()
                .any(|one| look(one).is_ok_and(|it| own.contains(&it)));
            if path.is_dir() && !is_ours {
                given.push(Given {
                    name: named(&path, &given),
                    path,
                    change: folder.change,
                });
            }
        }
        Ok(Self { given, own, stays })
    }

    fn enter(&self, dir: Dir) -> Answer<Dir> {
        let meta = dir.dir_metadata().map_err(|e| not(&e))?;
        match self.is_ours(&meta) {
            true => Err(missing()),
            false => Ok(dir),
        }
    }

    /// Whether something is the folder of this program.
    pub(super) fn is_ours(&self, meta: &Metadata) -> bool {
        self.own.contains(&same(meta))
    }

    /// Whether something has to stay where it is, because this program is in it.
    pub(super) fn may_go(&self, meta: &Metadata) -> Answer<()> {
        match self.stays.contains(&same(meta)) {
            true => Err(ours()),
            false => Ok(()),
        }
    }

    /// Walks to something.
    pub(super) fn find(&self, path: &str, last: Last) -> Answer<Spot<'_>> {
        let mut parts = path.split('/');
        let first = parts.next().unwrap_or_default();
        let given = self.given.iter().find(|one| one.name == first);
        let given = given.ok_or_else(missing)?;
        let mut left = VecDeque::new();
        for part in parts {
            let part = names::read(part);
            // Dots are nothing that a list shows.
            if !names::is_one(&part) {
                return Err(missing());
            }
            left.push_back(Step::Into(part));
        }
        let root = Dir::open_ambient_dir(&given.path, ambient_authority());
        let root = self.enter(root.map_err(|e| not(&e))?)?;
        self.walk(given, vec![(OsString::new(), root)], left, last)
    }

    /// Goes on from a spot that has a folder open, to something in it.
    pub(super) fn follow<'a>(&'a self, from: &Spot<'a>, name: &OsStr) -> Answer<Spot<'a>> {
        let mut way = Vec::new();
        for (name, dir) in &from.way {
            way.push((name.clone(), dir.try_clone().map_err(|e| not(&e))?));
        }
        let left = VecDeque::from([Step::Into(name.to_owned())]);
        self.walk(from.given, way, left, Last::Follow)
    }

    fn walk<'a>(
        &'a self,
        given: &'a Given,
        mut way: Vec<(OsString, Dir)>,
        mut left: VecDeque<Step>,
        last: Last,
    ) -> Answer<Spot<'a>> {
        let mut links = 0;
        while let Some(step) = left.pop_front() {
            let name = match step {
                Step::Up if way.len() > 1 => {
                    way.pop();
                    continue;
                }
                Step::Up => return Err(outside()),
                Step::Into(name) => name,
            };
            let Some((_, here)) = way.last() else {
                return Err(outside());
            };
            let meta = match here.symlink_metadata(&name) {
                Ok(meta) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound && left.is_empty() => {
                    return Ok(Spot {
                        given,
                        way,
                        name: Some(name),
                        meta: None,
                    });
                }
                Err(e) => return Err(not(&e)),
            };
            if meta.is_symlink() && (last == Last::Follow || !left.is_empty()) {
                links += 1;
                if links > LINKS {
                    return Err((Why::Other, "it leads round in a circle".into()));
                }
                let to = here.read_link_contents(&name).map_err(|e| not(&e))?;
                let to = match to.is_absolute() || to.has_root() {
                    false => to,
                    // Only if it is in the same folder. From its top, then.
                    true => {
                        let inside = to.strip_prefix(&given.path);
                        let inside = inside.map_err(|_| outside())?.to_owned();
                        way.truncate(1);
                        inside
                    }
                };
                for part in to.components().rev() {
                    match part {
                        Component::Normal(part) => left.push_front(Step::Into(part.to_owned())),
                        Component::ParentDir => left.push_front(Step::Up),
                        Component::CurDir => {}
                        Component::RootDir | Component::Prefix(_) => return Err(outside()),
                    }
                }
                continue;
            }
            if meta.is_dir() {
                if left.is_empty() && last == Last::Stay {
                    if self.is_ours(&meta) {
                        return Err(missing());
                    }
                    return Ok(Spot {
                        given,
                        way,
                        name: Some(name),
                        meta: Some(meta),
                    });
                }
                // If a link took its place just now, this fails.
                let dir = here.open_dir_nofollow(&name).map_err(|e| not(&e))?;
                let dir = self.enter(dir)?;
                way.push((name, dir));
                continue;
            }
            if !left.is_empty() {
                return Err(missing());
            }
            return Ok(Spot {
                given,
                way,
                name: Some(name),
                meta: Some(meta),
            });
        }
        let here = way.last().ok_or_else(outside)?;
        let meta = here.1.dir_metadata().map_err(|e| not(&e))?;
        Ok(Spot {
            given,
            way,
            name: None,
            meta: Some(meta),
        })
    }
}

enum Step {
    Into(OsString),
    Up,
}

impl Spot<'_> {
    /// The folder it is in, or that it is.
    pub(super) fn dir(&self) -> &Dir {
        // There always is one: the way begins with the folder that is given.
        &self.way[self.way.len() - 1].1
    }

    /// Where it really is, for what can only be told a path.
    pub(super) fn real(&self) -> PathBuf {
        let mut out = self.given.path.clone();
        out.extend(self.way.iter().skip(1).map(|(name, _)| name));
        out.extend(&self.name);
        out
    }

    /// An error if nothing may be changed here.
    pub(super) fn may_change(&self) -> Answer<()> {
        match self.given.change {
            true => Ok(()),
            false => Err((
                Why::Closed,
                format!("this computer gives {} only to look at", self.given.name),
            )),
        }
    }
}
