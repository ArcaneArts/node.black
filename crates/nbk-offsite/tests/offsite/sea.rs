//! Other servers, and an organization to keep there.

use crate::org::{everything, make, same};
use nbk_mount::stand_in::{Bucket, Disk, NAME, PASSWORD, Running, USER, s3_at, sftp_at};
use nbk_offsite::Offsite;
use nbk_safe::{Backup, Doors, Error, Listed, Result, Target, Way, restore};
use nbk_store::{Key, Secret, Store};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;
use tokio::runtime::Runtime;

pub static GO: AtomicBool = AtomicBool::new(false);
pub const NOW: i64 = 1_798_000_000_000;
pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 24 * HOUR;

pub enum Shelf {
    Bucket(Bucket),
    Disk(Disk),
}

pub struct Sea {
    runtime: Runtime,
    running: Option<Running>,
    port: u16,
    pub shelf: Shelf,
    pub way: Way,
    pub stop: Arc<AtomicBool>,
    pub home: tempfile::TempDir,
    pub store: Store,
    pub key: Key,
}

fn texts(all: &[(&str, &str)]) -> BTreeMap<String, String> {
    let all = all.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned()));
    all.collect()
}

impl Sea {
    pub fn both() -> [Self; 2] {
        [Self::s3(), Self::sftp()]
    }

    pub fn s3() -> Self {
        let bucket = Bucket::new(&[("something else.txt", "of theirs")]);
        let mut sea = Self::new("s3", Shelf::Bucket(bucket));
        let folder = format!("{NAME}/backup");
        sea.way.settings.insert("folder".into(), folder);
        sea
    }

    pub fn sftp() -> Self {
        let disk = Disk::new(&[("srv/something else.txt", "of theirs")]);
        let mut sea = Self::new("sftp", Shelf::Disk(disk));
        let folder = "/srv/copies/backup".into();
        sea.way.settings.insert("folder".into(), folder);
        sea
    }

    fn new(way: &str, shelf: Shelf) -> Self {
        let home = tempfile::tempdir().unwrap();
        let store = make(&home.path().join("org"));
        let key = Key::read(&home.path().join("org/key")).unwrap();
        let threads = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build();
        let mut sea = Self {
            runtime: threads.unwrap(),
            running: None,
            port: 0,
            shelf,
            way: Way {
                settings: texts(&[("way", way), ("user", USER)]),
                secrets: BTreeMap::from([("password".into(), Secret::new(PASSWORD))]),
            },
            stop: Arc::default(),
            home,
            store,
            key,
        };
        sea.start();
        let server = match way {
            "s3" => format!("http://127.0.0.1:{}", sea.port),
            _ => format!("127.0.0.1:{}", sea.port),
        };
        sea.way.settings.insert("server".into(), server);
        sea
    }

    /// Starts the server, on the same port as before.
    pub fn start(&mut self) {
        let running = match &self.shelf {
            Shelf::Bucket(bucket) => self.runtime.block_on(s3_at(bucket.clone(), self.port)),
            Shelf::Disk(disk) => {
                let it = sftp_at(disk.clone(), None, self.port);
                self.runtime.block_on(it).map(|(running, _)| running)
            }
        };
        let running = running.unwrap();
        self.port = running.at.port();
        self.running = Some(running);
    }

    /// Pulls its plug.
    pub fn end(&mut self) {
        self.running = None;
        std::thread::sleep(Duration::from_millis(100));
    }

    pub fn bucket(&self) -> &Bucket {
        match &self.shelf {
            Shelf::Bucket(bucket) => bucket,
            Shelf::Disk(_) => panic!("not a bucket"),
        }
    }

    pub fn doors(&self) -> Arc<Offsite> {
        let doors = Offsite::new(self.stop.clone());
        Arc::new(doors.hurried(Duration::from_millis(5), Duration::from_secs(8)))
    }

    /// Signs in for the first time. The way there is complete from then on.
    pub fn meet(&mut self) -> Box<dyn Target> {
        let (settings, target) = self.doors().meet(&self.way).unwrap();
        self.way.settings = settings;
        target
    }

    pub fn target(&self) -> Box<dyn Target> {
        self.doors().open(&self.way).unwrap()
    }

    pub fn remember(&self) -> PathBuf {
        self.home.path().join("org/backup")
    }

    /// Begins a backup, or goes on with it on the computer that made it.
    pub fn open(&mut self) -> Backup {
        let target = self.meet();
        Backup::begin(target, &self.key, &self.remember()).unwrap()
    }

    /// From a computer that has nothing but the key and the way there.
    pub fn open_elsewhere(&self) -> Backup {
        Backup::open(self.target(), &self.key, None).unwrap()
    }

    /// Restores a state on another computer, and compares everything.
    #[track_caller]
    pub fn comes_back(&self, state: Option<&str>, expected: &[String]) {
        let into = tempfile::tempdir().unwrap();
        let into = into.path().join("new");
        let came = restore(&self.open_elsewhere(), &self.key, state, &into, NOW).unwrap();
        assert_eq!(came.troubles, Vec::<String>::new());
        same(&everything(&Store::open(&into).unwrap()), expected);
    }

    /// Everything on that server, as one text.
    pub fn all_there(&self) -> String {
        match &self.shelf {
            Shelf::Bucket(bucket) => bucket.all().join("\n"),
            Shelf::Disk(disk) => disk.all().join("\n"),
        }
    }
}

/// Fails from one question on, as if the program had died there or the line was cut.
#[derive(Clone)]
pub struct Cut {
    of: Arc<dyn Target>,
    left: Arc<AtomicI64>,
    /// Whether the last thing still happens, and only nobody hears of it.
    happens: bool,
}

impl Cut {
    pub fn new(of: Box<dyn Target>, after: i64, happens: bool) -> Self {
        Self {
            of: of.into(),
            left: Arc::new(AtomicI64::new(after)),
            happens,
        }
    }

    /// How many questions there were, for one that began with none left.
    pub fn asked(&self) -> i64 {
        -self.left.load(Ordering::Relaxed)
    }

    fn act<T>(&self, act: impl FnOnce() -> Result<T>) -> Result<T> {
        let left = self.left.fetch_sub(1, Ordering::Relaxed);
        let cut = || Error::Server {
            place: "the backup".into(),
            why: "the line was cut".into(),
        };
        match left {
            2.. => act(),
            1 if self.happens => act().and(Err(cut())),
            _ => Err(cut()),
        }
    }
}

impl Target for Cut {
    fn put(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.act(|| self.of.put(name, bytes))
    }
    fn put_new(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.act(|| self.of.put_new(name, bytes))
    }
    fn get(&self, name: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        self.act(|| self.of.get(name, from, bytes))
    }
    fn list(&self, folder: &str) -> Result<Vec<Listed>> {
        self.act(|| self.of.list(folder))
    }
    fn remove(&self, name: &str) -> Result<()> {
        self.act(|| self.of.remove(name))
    }
    fn place(&self) -> String {
        self.of.place()
    }
    fn is_far(&self) -> bool {
        self.of.is_far()
    }
}
