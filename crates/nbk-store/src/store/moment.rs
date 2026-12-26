//! Everything in the store as it is at one moment, for a backup. People go on
//! working meanwhile.
//!
//! Several files cannot be read at the same moment. So `org.db` comes first, and
//! every other file is as new as that or newer. The store can deal with a node
//! file that is newer, as long as it still has every note since. So while somebody
//! looks:
//! - node files keep the notes that were heard,
//! - files and folders of nodes that are deleted stay until later,
//! - no blobs are cleaned up.

use super::Store;
use crate::blobs::Hash;
use crate::db::Still;
use crate::{Error, Result, hold};
use std::cell::RefCell;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

/// Who looks at everything, and what has to wait for them.
#[derive(Default)]
pub(super) struct Looks {
    state: Mutex<State>,
    changed: Condvar,
    /// How many look right now, for node files.
    pub count: Arc<AtomicUsize>,
}

#[derive(Default)]
struct State {
    cleaning: bool,
    /// Nodes that were deleted, with something on disk that has to go.
    gone: Vec<String>,
}

/// While this is there, blobs are being cleaned up and nobody looks.
pub(super) struct Cleaning<'a>(&'a Looks);

/// A database of the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Database {
    /// Its path in the folder of the store, such as `nodes/n4k2.db`.
    pub name: String,
    /// Changes whenever the file does. Nothing if it was changed so recently that
    /// nobody can tell.
    pub mark: Option<String>,
    /// Whether the file is there.
    pub there: bool,
    /// Whether it has to be. If it is not there, what was in it is lost. Otherwise
    /// somebody may only have been about to make it, and nobody was told that
    /// anything is in it.
    pub expected: bool,
}

/// The store at one moment. Drop it as soon as everything was read.
pub struct Moment<'a> {
    store: &'a Store,
    central: RefCell<Option<Still>>,
    /// With whether each has to have a file.
    nodes: Vec<(String, bool)>,
    folders: Vec<String>,
    last: i64,
    /// Let go of last.
    _look: Look<'a>,
}

struct Look<'a>(&'a Store);

impl Drop for Look<'_> {
    fn drop(&mut self) {
        let looks = &self.0.looks;
        let mut state = hold(&looks.state);
        let gone = match looks.count.fetch_sub(1, Ordering::SeqCst) {
            1 => std::mem::take(&mut state.gone),
            _ => Vec::new(),
        };
        drop(state);
        looks.changed.notify_all();
        for node in gone {
            // If this does not work, the mark has it done at the next start.
            let _ = self.0.remove_gone(&node);
        }
    }
}

impl Drop for Cleaning<'_> {
    fn drop(&mut self) {
        hold(&self.0.state).cleaning = false;
        self.0.changed.notify_all();
    }
}

impl Looks {
    /// Waits until nobody looks, and keeps others from beginning.
    pub fn clean(&self) -> Cleaning<'_> {
        let mut state = hold(&self.state);
        while state.cleaning || self.count.load(Ordering::SeqCst) > 0 {
            state = self.wait(state);
        }
        state.cleaning = true;
        Cleaning(self)
    }

    fn wait<'a>(
        &self,
        state: std::sync::MutexGuard<'a, State>,
    ) -> std::sync::MutexGuard<'a, State> {
        let waited = self.changed.wait(state);
        waited.unwrap_or_else(|broken| broken.into_inner())
    }

    /// Whether what a deleted node left on disk may go now. If not, it goes when
    /// nobody looks any more.
    pub fn may_go(&self, node: &str) -> bool {
        let mut state = hold(&self.state);
        let nobody = self.count.load(Ordering::SeqCst) == 0;
        if !nobody {
            state.gone.push(node.to_owned());
        }
        nobody
    }
}

impl Store {
    /// Everything as it is now. Nobody has to wait for whoever reads it, but
    /// nothing is removed from the disk until they are done.
    pub fn moment(&self) -> Result<Moment<'_>> {
        let mut state = hold(&self.looks.state);
        while state.cleaning {
            state = self.looks.wait(state);
        }
        // From here on nothing goes, and only then comes the moment.
        self.looks.count.fetch_add(1, Ordering::SeqCst);
        drop(state);
        let look = Look(self);
        let central = Still::open(&self.folder.join("org.db"))?;
        let on_disk = self.folders_on_disk()?;
        let (nodes, folders, last) = central.read(|conn| {
            // Also one whose file was only just made. Its first note may not have
            // been heard, and still somebody was told that it is saved.
            let sql = "SELECT id, 1 FROM nodes WHERE own_file = 1
                       UNION ALL SELECT id, 0 FROM marks JOIN nodes ON id = node
                       WHERE own_file = 0 ORDER BY 1";
            let mut find = conn.prepare(sql)?;
            let nodes = find.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let nodes = nodes.collect::<rusqlite::Result<Vec<(String, bool)>>>()?;
            let mut there = conn.prepare("SELECT 1 FROM nodes WHERE id = ?1")?;
            let mut folders = Vec::new();
            for node in on_disk {
                if there.exists([&node])? {
                    folders.push(node);
                }
            }
            Ok((nodes, folders, crate::central::last_number(conn)?))
        })?;
        Ok(Moment {
            store: self,
            central: RefCell::new(Some(central)),
            nodes,
            folders,
            last,
            _look: look,
        })
    }

    /// What a blob belongs to: the names of each node from the top down. For whoever
    /// runs the organization, when a file turns out to be damaged.
    pub fn who_has(&self, blob: &str) -> Result<Vec<String>> {
        let hash = crate::central::named(blob)?;
        self.central
            .read(|conn| crate::central::who_has(conn, hash))
    }

    /// What a node is called, and everything above it, from the top down.
    pub fn whereabouts(&self, node: &str) -> Result<String> {
        self.central
            .read(|conn| crate::central::whereabouts(conn, node))
    }

    fn folders_on_disk(&self) -> Result<Vec<String>> {
        let about = |e| Error::io(&self.folders, &e);
        let mut all = Vec::new();
        for one in std::fs::read_dir(&self.folders).map_err(about)? {
            all.extend(one.map_err(about)?.file_name().into_string());
        }
        all.sort_unstable();
        Ok(all)
    }

    /// Removes what a deleted node left on disk.
    fn remove_gone(&self, node: &str) -> Result<()> {
        let mut alone = self.files.alone(node);
        let mark = self
            .central
            .read(|conn| crate::central::mark_of(conn, node))?;
        if mark != Some(crate::central::Mark::Gone) {
            return Ok(()); // There is a new one with this ID.
        }
        alone.remove()?;
        self.remove_folder(node)
    }
}

impl Moment<'_> {
    /// The number of the last change in it.
    pub fn last_change(&self) -> i64 {
        self.last
    }

    /// Every database, in the order to read them: `org.db` first.
    pub fn databases(&self) -> Result<Vec<Database>> {
        let org = std::iter::once(("org.db".to_owned(), true));
        let nodes = self.nodes.iter();
        let nodes = nodes.map(|(node, expected)| (format!("nodes/{node}.db"), *expected));
        let mut all = Vec::new();
        for (name, expected) in org.chain(nodes) {
            let (there, mark) = self.look(&name)?;
            all.push(Database {
                name,
                mark,
                there,
                expected,
            });
        }
        // After `org.db`: a line goes from there to a log, never back.
        let folder = self.store.folder.join("logs");
        let about = |e| Error::io(&folder, &e);
        let mut logs = Vec::new();
        for file in std::fs::read_dir(&folder).map_err(about)? {
            let name = file.map_err(about)?.file_name().into_string();
            logs.extend(name.ok().filter(|name| name.ends_with(".db")));
        }
        logs.sort_unstable();
        for log in logs {
            let name = format!("logs/{log}");
            let (there, mark) = self.look(&name)?;
            // The first line of a new month may just be on its way. Until it is in
            // here, `org.db` has it.
            let expected = false;
            all.push(Database {
                name,
                mark,
                there,
                expected,
            });
        }
        Ok(all)
    }

    /// Looks at a file without opening it.
    fn look(&self, name: &str) -> Result<(bool, Option<String>)> {
        let path = self.store.folder.join(name);
        let file = std::fs::metadata(&path);
        let there = match file {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((false, None)),
            file => file.map_err(|e| Error::io(&path, &e))?,
        };
        let log = std::fs::metadata(log_of(&path)).ok();
        // Some systems only note the time of a change to a few milliseconds.
        let recent = SystemTime::now() - Duration::from_secs(2);
        let mut mark = String::new();
        for file in [Some(&there), log.as_ref()].into_iter().flatten() {
            let Ok(at) = file.modified() else {
                return Ok((true, None));
            };
            if at > recent {
                return Ok((true, None));
            }
            let at = at.duration_since(SystemTime::UNIX_EPOCH);
            mark += &format!("{}/{} ", at.unwrap_or_default().as_nanos(), file.len());
        }
        Ok((true, Some(mark)))
    }

    /// The SHA-256 of every blob that something mentions, sorted. Ask before
    /// reading `org.db`.
    pub fn mentioned(&self) -> Result<Vec<[u8; 32]>> {
        self.central(|central| {
            central.read(|conn| {
                let sql = "SELECT blob FROM contents WHERE away = 0 UNION SELECT blob FROM attached
                           UNION SELECT blob FROM notices WHERE blob IS NOT NULL ORDER BY 1";
                let mut find = conn.prepare(sql)?;
                let found = find.query_map([], |r| r.get::<_, Hash>(0))?;
                let found = found.map(|blob| blob.map(Hash::bytes));
                Ok(found.collect::<rusqlite::Result<_>>()?)
            })
        })
    }

    /// Looks whether a database is damaged. That is an error, which says how.
    pub fn check_database(&self, name: &str) -> Result<()> {
        match name {
            "org.db" => self.central(Still::check),
            name => Still::open(&self.store.folder.join(name))?.check(),
        }
    }

    fn central<T>(&self, look: impl FnOnce(&Still) -> Result<T>) -> Result<T> {
        let again = || Error::refused("org.db was read already, take a new moment");
        look(self.central.borrow().as_ref().ok_or_else(again)?)
    }

    /// Reads one of [`Self::databases`], piece by piece. All pieces together are a
    /// database file that is complete without a log.
    ///
    /// `org.db` can be read once. After that it is let go of, because the log of a
    /// database grows for as long as somebody holds on to a moment.
    pub fn read_database(
        &self,
        name: &str,
        each: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        if name != "org.db" {
            return Still::open(&self.store.folder.join(name))?.pages(each);
        }
        let central = self.central.borrow_mut().take();
        let again = || Error::refused("org.db was read already, take a new moment");
        central.ok_or_else(again)?.pages(each)
    }

    /// The SHA-256 of every blob that begins with this byte, sorted. Read them
    /// after the databases, and everything those mention is among them.
    pub fn blobs(&self, start: u8) -> Result<Vec<[u8; 32]>> {
        let mut all = self.store.blobs.starting_with(start)?;
        all.sort_unstable();
        Ok(all.into_iter().map(Hash::bytes).collect())
    }

    /// Reads one of those. A damaged one gives an error at its end.
    pub fn read_blob(&self, blob: [u8; 32]) -> Result<Box<dyn Read + Send>> {
        self.store.blobs.read(Hash::from_bytes(blob))
    }

    /// The nodes that have a folder on disk, and where it is. Other programs may
    /// write there, so whoever reads one has to see to it that it is still.
    pub fn folders(&self) -> Vec<(String, PathBuf)> {
        let path = |node: &String| (node.clone(), self.store.folders.join(node));
        self.folders.iter().map(path).collect()
    }
}

fn log_of(path: &Path) -> PathBuf {
    let mut name = path.to_owned().into_os_string();
    name.push("-wal");
    name.into()
}
