//! The folder of the demo: how it is recognized, and how it is cleared.
//!
//! Clearing removes everything in a folder, so it only ever happens to one that
//! was empty when the demo took it, and that has our mark in it.

use crate::nas::Nas;
use crate::post::Post;
use crate::when::When;
use crate::{Clock, Error, Filled, HashOf, Large, Result, Servers, Size, fill_with};
use jiff::tz::TimeZone;
use nbk_core::{Accounts, WayIn};
use nbk_store::Store;
use nbk_tree::Tree;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The file that says a folder is ours.
const MARK: &str = "demo.json";
/// The file a running store holds on to.
const LOCK: &str = "lock";

/// Which demo this makes. A higher number whenever one from before cannot be used any
/// more: 1 has nobody who could sign in without a password, and 2 has only avatars.
const MADE: u32 = 2;

/// What the mark says.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Mark {
    /// For whoever finds the folder.
    about: String,
    /// [`MADE`], when it was made. Nothing in the first ones.
    #[serde(default)]
    made: u32,
    size: Size,
    #[serde(default)]
    large: Vec<Large>,
    /// The ports of the mail server, which every inbox remembers.
    #[serde(default)]
    mail: Option<(u16, u16)>,
    /// The port of the disk in the boathouse.
    #[serde(default)]
    nas: Option<u16>,
    /// Null until it was filled to the end.
    filled: Option<Filled>,
}

/// The demo, in its folder.
pub struct Demo {
    /// They run for as long as this is here.
    servers: Servers,
    folder: PathBuf,
    mark: Mark,
    clock: Clock,
}

fn io(at: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    |why| Error::Io {
        at: at.to_owned(),
        why,
    }
}

/// Reads the mark. `None` if there is none, or if it is not one of ours.
fn mark(folder: &Path) -> Result<Option<Mark>> {
    let at = folder.join(MARK);
    match fs::read(&at) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(&at)(e)),
    }
}

fn is_empty(folder: &Path) -> Result<bool> {
    match fs::read_dir(folder) {
        Ok(mut inside) => Ok(inside.next().is_none()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(true),
        Err(e) => Err(io(folder)(e)),
    }
}

impl Demo {
    /// Opens the demo in a folder, or takes the folder for a new one if there is
    /// nothing in it. One that was interrupted while it was filled is started
    /// over.
    pub fn open(folder: &Path, size: Size, large: &[Large]) -> Result<Self> {
        let folder = std::path::absolute(folder).map_err(io(folder))?;
        let found = mark(&folder)?;
        if found.is_none() && !is_empty(&folder)? {
            return Err(Error::NotOurs { at: folder });
        }
        let good = found.filter(|mark| mark.filled.is_some());
        if good.as_ref().is_some_and(|mark| mark.made < MADE) {
            return Err(Error::Old { at: folder });
        }
        let mark = match good {
            Some(mark) => mark,
            None => {
                Self::reset(&folder)?;
                Mark {
                    about: "A made-up organization for trying node.black. `nbk demo --reset` \
                            removes everything in this folder."
                        .into(),
                    made: MADE,
                    size,
                    large: large.to_vec(),
                    mail: None,
                    nas: None,
                    filled: None,
                }
            }
        };
        let demo = Self {
            servers: Servers::default(),
            folder,
            mark,
            clock: Clock::new(),
        };
        fs::create_dir_all(&demo.folder).map_err(io(&demo.folder))?;
        demo.write()?;
        Ok(demo)
    }

    /// Removes everything the demo has in a folder. Without our mark in it,
    /// nothing is touched, and it is an error if there is anything at all.
    pub fn reset(folder: &Path) -> Result<()> {
        if mark(folder)?.is_none() {
            return match is_empty(folder)? {
                true => Ok(()),
                false => Err(Error::NotOurs {
                    at: folder.to_owned(),
                }),
            };
        }
        let _alone = alone(folder)?;
        let inside = fs::read_dir(folder).map_err(io(folder))?;
        for one in inside {
            let one = one.map_err(io(folder))?;
            // The mark goes last. If this is interrupted, the rest is still
            // known to be ours.
            if one.file_name() == MARK {
                continue;
            }
            let at = one.path();
            // A link is removed and never followed.
            let gone = match one.file_type().map_err(io(&at))?.is_dir() {
                true => fs::remove_dir_all(&at),
                false => fs::remove_file(&at),
            };
            gone.map_err(io(&at))?;
        }
        let at = folder.join(MARK);
        fs::remove_file(&at).map_err(io(&at))
    }

    fn write(&self) -> Result<()> {
        let at = self.folder.join(MARK);
        let text = serde_json::to_vec_pretty(&self.mark);
        let text = text.map_err(|e| Error::Script(e.to_string()))?;
        // Under another name first, so a mark is never cut in half.
        let half = self.folder.join("demo.json.new");
        fs::write(&half, text).map_err(io(&half))?;
        fs::rename(&half, &at).map_err(io(&at))
    }

    /// Where it is.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The clock its tree has to be opened with.
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// What was made, once it was.
    pub fn filled(&self) -> Option<&Filled> {
        self.mark.filled.as_ref()
    }

    /// Starts the mail server, with everything that was in it before. Call this
    /// before filling, or there will be no inboxes. A demo that was made without
    /// mail stays without.
    pub async fn open_mail(&mut self) -> Result<()> {
        if self.mark.filled.is_some() && self.mark.mail.is_none() {
            return Ok(());
        }
        let post = Post::open(&self.folder.join("mail"), self.mark.mail).await?;
        self.mark.mail = Some(post.ports());
        self.servers.post = Some(post);
        self.write()
    }

    /// Starts the disk in the boathouse, with the files that are in its folder. The
    /// same as with [`open_mail`](Self::open_mail): before filling, or never.
    pub async fn open_disk(&mut self) -> Result<()> {
        if self.mark.filled.is_some() && self.mark.nas.is_none() {
            return Ok(());
        }
        let folder = self.folder.join("boathouse disk");
        if self.mark.filled.is_none() {
            Nas::gather(&folder, &When::new(self.clock.now(), TimeZone::system()))?;
        }
        let nas = Nas::open(&folder, self.mark.nas).await?;
        self.mark.nas = Some(nas.port());
        self.servers.nas = Some(nas);
        self.write()
    }

    /// The folder of that disk, if it runs.
    pub fn disk(&self) -> Option<PathBuf> {
        let there = self.servers.nas.is_some();
        there.then(|| self.folder.join("boathouse disk"))
    }

    /// The ports of the mail server, if there is one: for reading and for sending.
    pub fn mail_ports(&self) -> Option<(u16, u16)> {
        self.servers.post.as_ref().map(Post::ports)
    }

    /// Makes the organization in this folder, unless that was done before. After
    /// that the store can be opened like any other.
    ///
    /// `grow` opens a tree over the store it is given, with this
    /// [`clock`](Self::clock).
    ///
    /// One that was interrupted is made again anyway, so nothing waits for the
    /// disk on the way. All of it is flushed at the end.
    pub async fn fill(
        &mut self,
        grow: impl FnOnce(Arc<Store>) -> nbk_core::Result<Tree>,
        hash: HashOf,
    ) -> Result<&Filled> {
        if self.mark.filled.is_none() {
            let (store, filling) = Store::open_to_fill(&self.folder)?;
            let store = Arc::new(store);
            let tree = grow(store.clone())?;
            let Mark { size, large, .. } = &self.mark;
            let servers = &self.servers;
            let filled = fill_with(&tree, &self.clock, *size, large, servers, hash).await?;
            drop(tree);
            close(store).await;
            filling.finish()?;
            // Only now, because this says that all of it is there.
            self.mark.filled = Some(filled);
            self.write()?;
        }
        Ok(self.mark.filled.get_or_insert_default())
    }

    /// Makes sure that everybody's code still opens the door, whatever somebody did
    /// to their account while trying it.
    pub async fn keep_codes(&self, tree: &Tree, hash: HashOf) -> Result<()> {
        let codes = self.mark.filled.iter().flat_map(|filled| &filled.codes);
        for (who, code) in codes {
            // Somebody may have removed them, or given them another name.
            let Ok(user) = tree.account(who).await else {
                continue;
            };
            let hash = hash(code);
            // Whoever moved to another avatar took it along.
            if tree.with_code(&hash).await.is_ok() {
                continue;
            }
            if !tree.way_in(&user.id).await?.codes.contains(&hash) {
                let add = Box::new(move |way: &mut WayIn| {
                    way.codes.push(hash);
                    Ok(())
                });
                tree.change_way_in(&user.id, add).await?;
            }
        }
        Ok(())
    }
}

/// Closes a store once nobody else has it. What a tree was still doing when it
/// was dropped ends by itself, within moments. If it does not, the store is still
/// in use, and finishing it says so.
async fn close(store: Arc<Store>) {
    for _ in 0..6_000 {
        if Arc::strong_count(&store) == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Makes sure that nobody is using the folder, for as long as the answer is
/// kept.
fn alone(folder: &Path) -> Result<Option<File>> {
    let at = folder.join(LOCK);
    let file = match File::options().read(true).write(true).open(&at) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(&at)(e)),
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Err(Error::Running {
            at: folder.to_owned(),
        }),
        Err(TryLockError::Error(e)) => Err(io(&at)(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let all = fs::read_dir(folder).unwrap();
        let mut all: Vec<_> = all
            .map(|one| one.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[test]
    fn a_folder_with_something_in_it_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let letter = folder.path().join("letter.txt");
        fs::write(&letter, "mine").unwrap();
        let taken = Demo::open(folder.path(), Size::Tiny, &[]);
        assert!(matches!(taken, Err(Error::NotOurs { .. })));
        let cleared = Demo::reset(folder.path());
        assert!(matches!(cleared, Err(Error::NotOurs { .. })));
        assert_eq!(names(folder.path()), ["letter.txt"]);
        assert_eq!(fs::read_to_string(&letter).unwrap(), "mine");
        // Not even with a file that only has the right name.
        fs::write(folder.path().join(MARK), "{}").unwrap();
        assert!(matches!(
            Demo::reset(folder.path()),
            Err(Error::NotOurs { .. })
        ));
        assert_eq!(names(folder.path()), [MARK, "letter.txt"]);
    }

    #[test]
    fn a_demo_that_was_not_finished_is_made_again() {
        let above = tempfile::tempdir().unwrap();
        let folder = above.path().join("demo");
        let mut demo = Demo::open(&folder, Size::Tiny, &[]).unwrap();
        fs::create_dir(folder.join("nodes")).unwrap();
        fs::write(folder.join("nodes/half.db"), "half").unwrap();
        assert!(demo.filled().is_none());
        // It is opened again without having been filled.
        let again = Demo::open(&folder, Size::Tiny, &[]).unwrap();
        assert!(again.filled().is_none());
        assert_eq!(names(&folder), [MARK]);
        // One from before there were only avatars is not opened, and not removed either.
        demo.mark.filled = Some(Filled::default());
        demo.mark.made = 1;
        demo.write().unwrap();
        let old = Demo::open(&folder, Size::Normal, &[]);
        assert!(matches!(old, Err(Error::Old { .. })));
        assert_eq!(names(&folder), [MARK]);
        // One from now stays once it is filled.
        demo.mark.made = MADE;
        demo.write().unwrap();
        fs::write(folder.join("org.db"), "everything").unwrap();
        let again = Demo::open(&folder, Size::Normal, &[]).unwrap();
        assert!(again.filled().is_some());
        assert_eq!(names(&folder), [MARK, "org.db"]);
        Demo::reset(&folder).unwrap();
        assert_eq!(names(&folder), [""; 0]);
    }

    #[test]
    fn a_running_demo_is_not_cleared() {
        let folder = tempfile::tempdir().unwrap();
        Demo::open(folder.path(), Size::Tiny, &[]).unwrap();
        let lock = File::create(folder.path().join(LOCK)).unwrap();
        lock.lock().unwrap();
        let cleared = Demo::reset(folder.path());
        assert!(matches!(cleared, Err(Error::Running { .. })));
        assert_eq!(names(folder.path()), [MARK, LOCK]);
        lock.unlock().unwrap();
        Demo::reset(folder.path()).unwrap();
        assert_eq!(names(folder.path()), [""; 0]);
    }

    #[cfg(unix)]
    #[test]
    fn what_a_link_leads_to_is_not_removed() {
        let folder = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("letter.txt"), "mine").unwrap();
        Demo::open(folder.path(), Size::Tiny, &[]).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), folder.path().join("blobs")).unwrap();
        Demo::reset(folder.path()).unwrap();
        assert_eq!(names(folder.path()), [""; 0]);
        assert_eq!(names(elsewhere.path()), ["letter.txt"]);
    }
}
