//! Folders and files, as they were at some commit.

use super::objects::Objects;
use super::run::{Pieces, Stream, joined};
use super::{Error, Id, Repo, RepoPath, Result, run};
use gix_object::Kind;
use gix_object::bstr::{BString, ByteSlice};
use gix_object::tree::EntryKind as GitKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How big a file may be to be read in one go when we need its text. Bigger
/// ones are streamed.
pub(super) const TEXT_LIMIT: u64 = 32 * 1024 * 1024;

/// What something in a folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    /// A folder.
    Folder,
    /// A file.
    File,
    /// A file that can be run.
    Program,
    /// A pointer to another path. Its contents are that path.
    Link,
    /// A commit of another repository. Its files are not here.
    Submodule,
}

impl EntryKind {
    pub(super) fn of(mode: gix_object::tree::EntryMode) -> Self {
        match mode.kind() {
            GitKind::Tree => Self::Folder,
            GitKind::Blob => Self::File,
            GitKind::BlobExecutable => Self::Program,
            GitKind::Link => Self::Link,
            GitKind::Commit => Self::Submodule,
        }
    }

    /// From a mode as Git writes it, such as `100644`. Zero means nothing.
    pub(super) fn from_git(mode: &[u8]) -> Option<Self> {
        let mode = gix_object::tree::EntryMode::from_bytes(mode)?;
        (mode.value() != 0).then(|| Self::of(mode))
    }

    pub(super) fn to_git(self) -> GitKind {
        match self {
            Self::Folder => GitKind::Tree,
            Self::File => GitKind::Blob,
            Self::Program => GitKind::BlobExecutable,
            Self::Link => GitKind::Link,
            Self::Submodule => GitKind::Commit,
        }
    }

    /// Whether its contents are in this repository.
    pub fn has_contents(self) -> bool {
        matches!(self, Self::File | Self::Program | Self::Link)
    }
}

/// Something in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Its name in the folder.
    pub name: String,
    /// Its whole path.
    pub path: RepoPath,
    /// What it is.
    pub kind: EntryKind,
    /// The ID of its contents. For a submodule, a commit that is elsewhere.
    pub id: Id,
    /// How big it is, for things with contents.
    pub bytes: Option<u64>,
}

/// A page of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Folder {
    /// Folders first, then everything else, by name.
    pub entries: Vec<Entry>,
    /// How many there are in all.
    pub total: usize,
}

/// Another repository, used at one commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submodule {
    /// Where it goes.
    pub path: RepoPath,
    /// Where it comes from, as written in `.gitmodules`. Someone else wrote
    /// this, so look at it before making it a link.
    pub from: String,
}

impl Objects {
    /// What is at a path. `None` if there is nothing, or a file in the way.
    pub fn at(&self, top: Id, path: &RepoPath) -> Result<Option<(EntryKind, Id)>> {
        let mut here = (EntryKind::Folder, self.top(top)?);
        for name in path.names() {
            if here.0 != EntryKind::Folder {
                return Ok(None);
            }
            let entries = self.entries(here.1)?;
            let Some(next) = entries.iter().find(|e| e.filename == name) else {
                return Ok(None);
            };
            here = (EntryKind::of(next.mode), Id(next.oid));
        }
        Ok(Some(here))
    }

    fn sized(&self, path: RepoPath, kind: EntryKind, id: Id) -> Result<Entry> {
        let bytes = kind.has_contents().then(|| self.header(id)).transpose()?;
        Ok(Entry {
            name: path.name(),
            path,
            kind,
            id,
            bytes: bytes.map(|(_, bytes)| bytes),
        })
    }

    /// The contents of a file, unless it is too big.
    pub fn contents(&self, id: Id, limit: u64) -> Result<Vec<u8>> {
        self.expect(id, Kind::Blob, limit)
    }
}

impl Repo {
    /// A page of a folder at a commit.
    pub fn folder_at(&self, at: Id, path: &RepoPath, skip: usize, limit: usize) -> Result<Folder> {
        let objects = self.objects();
        let folder = match objects.at(at, path)? {
            Some((EntryKind::Folder, id)) => id,
            Some(_) => return Err(Error::bad(path.to_string(), "is not a folder")),
            None => return Err(Error::not_found(path.to_string())),
        };
        let all = sorted(objects.entries(folder)?);
        let total = all.len();
        let page = all.into_iter().skip(skip).take(limit);
        let entries = page.map(|e| {
            let path = path.with(&e.filename);
            objects.sized(path, EntryKind::of(e.mode), Id(e.oid))
        });
        let entries = entries.collect::<Result<_>>()?;
        Ok(Folder { entries, total })
    }

    /// A page of a folder, in the same order, by the name the last page ended
    /// with.
    pub fn folder_after(
        &self,
        at: Id,
        path: &RepoPath,
        after: Option<&RepoPath>,
        limit: usize,
    ) -> Result<Folder> {
        let skip = match after {
            None => 0,
            Some(after) => {
                let objects = self.objects();
                let all = match objects.at(at, path)? {
                    Some((EntryKind::Folder, id)) => sorted(objects.entries(id)?),
                    _ => return Err(Error::not_found(path.to_string())),
                };
                let last = all.iter().position(|e| path.with(&e.filename) == *after);
                last.ok_or_else(|| Error::not_found(after.to_string()))? + 1
            }
        };
        self.folder_at(at, path, skip, limit)
    }

    /// What is at a path at a commit.
    pub fn entry(&self, at: Id, path: &RepoPath) -> Result<Entry> {
        let objects = self.objects();
        let found = objects.at(at, path)?;
        let (kind, id) = found.ok_or_else(|| Error::not_found(path.to_string()))?;
        objects.sized(path.clone(), kind, id)
    }

    pub(super) fn is_folder(&self, at: Id, path: &RepoPath) -> Result<bool> {
        let found = self.objects().at(at, path)?;
        Ok(found.is_some_and(|(kind, _)| kind == EntryKind::Folder))
    }

    /// The contents of a file, by the ID in its [`Entry`]. If there is more
    /// than `limit`, nothing is read and the error says how big it is.
    pub fn read(&self, id: Id, limit: u64) -> Result<Vec<u8>> {
        self.objects().contents(id, limit)
    }

    /// The contents of a file of any size, a part at a time.
    pub fn stream(&self, id: Id) -> Result<impl Read + Send + use<>> {
        self.objects().header(id)?;
        let run = self.run("cat-file").within(run::LONG);
        run.args(["blob", &id.to_string()]).stream()
    }

    /// Every file at a commit whose path has these words in it, up to `limit`.
    /// Capital letters do not matter. No words means every file.
    pub fn files(&self, at: Id, words: &str, limit: usize) -> Result<Vec<RepoPath>> {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        let objects = self.objects();
        let mut found = Vec::new();
        let mut folders = vec![(RepoPath::top(), objects.top(at)?)];
        while let Some((folder, id)) = folders.pop() {
            let mut below = Vec::new();
            for entry in objects.entries(id)? {
                let path = folder.with(&entry.filename);
                if entry.mode.is_tree() {
                    below.push((path, Id(entry.oid)));
                    continue;
                }
                let name = path.as_bytes().to_str_lossy().to_lowercase();
                if words.iter().all(|w| name.contains(w)) {
                    found.push(path);
                }
                if found.len() == limit {
                    return Ok(found);
                }
            }
            folders.extend(below.into_iter().rev());
        }
        Ok(found)
    }

    /// For everything directly in a folder, the commit that made it what it is.
    /// That can mean reading a lot of history, so it stops after `within` and
    /// leaves out what it had not found by then.
    pub fn last_changes(
        &self,
        at: Id,
        folder: &RepoPath,
        within: Duration,
    ) -> Result<BTreeMap<String, Id>> {
        let objects = self.objects();
        let mut past = Past {
            objects: &objects,
            folder,
            commits: HashMap::new(),
            folders: HashMap::new(),
            found: BTreeMap::new(),
        };
        let start = past.commit(at)?.folder;
        let start = start.ok_or_else(|| Error::not_found(folder.to_string()))?;
        let names = (*past.entries(Some(start))?).clone();
        if folder.is_top() {
            past.walk(at, names, within)?;
        } else {
            let run = self.run("rev-list").within(within).arg("--parents");
            let run = run.args([at.to_string(), "--".into()]).arg(folder.as_arg());
            past.walk_with(run.stream()?, names)?;
        }
        Ok(past.found)
    }

    /// The other repositories this one uses at a commit.
    pub fn submodules(&self, at: Id) -> Result<Vec<Submodule>> {
        let objects = self.objects();
        let Some((_, id)) = objects.at(at, &RepoPath::from_git(b".gitmodules"))? else {
            return Ok(Vec::new());
        };
        let run = self
            .run("config")
            .accepts(&[0, 1])
            .arg(joined("--blob=", id.to_string()));
        let out = run
            .args(["-z", "--get-regexp", "^submodule\\..*\\.(path|url)$"])
            .output()?;
        let mut all: BTreeMap<Vec<u8>, Submodule> = BTreeMap::new();
        for piece in Pieces::of(&out) {
            let (key, value) = piece.split_once_str("\n").unwrap_or((piece, b""));
            let (name, what) = key.rsplit_once_str(".").unwrap_or((key, b""));
            let module = all.entry(name.to_vec()).or_insert_with(|| Submodule {
                path: RepoPath::top(),
                from: String::new(),
            });
            match what {
                b"path" => module.path = RepoPath::from_git(value),
                _ => module.from = value.to_str_lossy().into_owned(),
            }
        }
        Ok(all.into_values().filter(|m| !m.path.is_top()).collect())
    }
}

/// Folders first, then everything else, by name.
fn sorted(mut all: Vec<gix_object::tree::Entry>) -> Vec<gix_object::tree::Entry> {
    all.sort_by(|a, b| {
        let first = b.mode.is_tree().cmp(&a.mode.is_tree());
        first.then_with(|| a.filename.cmp(&b.filename))
    });
    all
}

/// What was in a folder: a mode and an ID for each name.
type Names = BTreeMap<BString, (u16, Id)>;

/// One folder through time.
struct Past<'a> {
    objects: &'a Objects,
    folder: &'a RepoPath,
    commits: HashMap<Id, Rc<Then>>,
    folders: HashMap<Id, Rc<Names>>,
    found: BTreeMap<String, Id>,
}

struct Then {
    parents: Vec<Id>,
    time: i64,
    /// `None` if the folder did not exist.
    folder: Option<Id>,
}

impl Past<'_> {
    /// Every name is with one commit at a time. It moves on to the first parent
    /// that had the same, and if none had, this commit is the answer.
    fn pass(&mut self, id: Id, parents: &[Id], mut names: Names) -> Result<Vec<(Id, Names)>> {
        let mut passed = Vec::new();
        let now = self.commit(id)?.folder;
        for parent in parents {
            let before = self.commit(*parent)?.folder;
            let same: Names = if before == now {
                std::mem::take(&mut names)
            } else {
                let there = self.entries(before)?;
                names
                    .extract_if(.., |name, what| there.get(name) == Some(what))
                    .collect()
            };
            if !same.is_empty() {
                passed.push((*parent, same));
            }
        }
        for name in names.into_keys() {
            self.found.insert(RepoPath::from_git(&name).to_string(), id);
        }
        Ok(passed)
    }

    /// Commit by commit. Nearly every commit changes something in the top
    /// folder, so there is nothing to skip.
    fn walk(&mut self, at: Id, names: Names, within: Duration) -> Result<()> {
        let over = Instant::now() + within;
        let mut open = HashMap::from([(at, names)]);
        let mut queue = BinaryHeap::from([(self.commit(at)?.time, at)]);
        while let Some((_, id)) = queue.pop() {
            let Some(names) = open.remove(&id) else {
                continue;
            };
            if Instant::now() > over {
                break;
            }
            let parents = self.commit(id)?.parents.clone();
            for (parent, same) in self.pass(id, &parents, names)? {
                open.entry(parent).or_default().extend(same);
                queue.push((self.commit(parent)?.time, parent));
            }
        }
        Ok(())
    }

    /// With a list from Git of the commits that touched this folder, each with
    /// the ones before it on that same list. Git has an index for that, and
    /// skips the rest.
    fn walk_with(&mut self, stream: Stream, names: Names) -> Result<()> {
        let mut lines = BufReader::new(stream);
        let (mut open, mut start) = (HashMap::new(), Some(names));
        let (mut seen, mut line) = (HashMap::new(), String::new());
        while matches!(lines.read_line(&mut line), Ok(1..)) && line.ends_with('\n') {
            let ids = line
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<Vec<Id>>>()?;
            line.clear();
            let Some((id, parents)) = ids.split_first() else {
                continue;
            };
            // Up to the first one on the list, nothing in here changed.
            open.extend(start.take().map(|names| (*id, names)));
            seen.insert(*id, parents.to_vec());
            // With clocks that were wrong, a parent can come before its child.
            let mut ready = vec![*id];
            while let Some(id) = ready.pop() {
                // One that was not on the list yet waits for its turn.
                let Some(parents) = seen.get(&id) else {
                    continue;
                };
                let Some(names) = open.remove(&id) else {
                    continue;
                };
                for (parent, same) in self.pass(id, parents, names)? {
                    open.entry(parent).or_insert_with(Names::new).extend(same);
                    ready.push(parent);
                }
            }
            if open.is_empty() {
                // Dropping it stops the search.
                return Ok(());
            }
        }
        match lines.into_inner().finish() {
            Err(Error::TookTooLong { .. }) => Ok(()),
            over => over.map(drop),
        }
    }

    fn commit(&mut self, id: Id) -> Result<Rc<Then>> {
        if let Some(known) = self.commits.get(&id) {
            return Ok(Rc::clone(known));
        }
        let commit = self.objects.commit(id)?;
        let folder = match self.objects.at(commit.folder, self.folder)? {
            Some((EntryKind::Folder, folder)) => Some(folder),
            _ => None,
        };
        let then = Rc::new(Then {
            parents: commit.parents,
            time: commit.committer.time,
            folder,
        });
        self.commits.insert(id, Rc::clone(&then));
        Ok(then)
    }

    fn entries(&mut self, folder: Option<Id>) -> Result<Rc<Names>> {
        let Some(id) = folder else {
            return Ok(Rc::default());
        };
        if let Some(known) = self.folders.get(&id) {
            return Ok(Rc::clone(known));
        }
        let entries = self.objects.entries(id)?.into_iter();
        let names = entries.map(|e| (e.filename, (e.mode.value(), Id(e.oid))));
        let names = Rc::new(names.collect());
        // Neighbours in history are compared, so old ones are not needed again.
        if self.folders.len() >= 16 {
            self.folders.clear();
        }
        self.folders.insert(id, Rc::clone(&names));
        Ok(names)
    }
}
