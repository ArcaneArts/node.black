//! Every kind of server, behind one face.

use crate::world::World;
use nbk_driver::{Value, json};
use nbk_elsewhere::stand_in::*;
use nbk_reach::Roots;

/// What is behind a server.
#[derive(Clone)]
pub enum Shelf {
    Bucket(Bucket),
    Disk(Disk),
}

/// A server, and how to connect to it.
pub struct Sea {
    pub name: &'static str,
    pub shelf: Shelf,
    pub settings: Value,
    pub roots: Roots,
    _running: Running,
}

/// Every protocol there is, as a server of today speaks it and as an old one does.
pub const ALL: [&str; 9] = [
    "s3",
    "old s3",
    "webdav",
    "old webdav",
    "sftp",
    "old sftp",
    "ftps",
    "ftp",
    "old ftp",
];

impl Sea {
    pub async fn new(name: &'static str, files: &[(&str, &str)]) -> Self {
        let is_old = name.starts_with("old ");
        let way = name.trim_start_matches("old ");
        let mut settings = json!({ "way": way, "user": USER, "password": PASSWORD });
        let mut roots = Roots::System;
        if way == "s3" {
            let bucket = Bucket::new(files);
            bucket.now().is_old = is_old;
            bucket.now().page = 7;
            let running = s3(bucket.clone()).await.unwrap();
            settings["server"] = format!("http://{}", running.address()).into();
            settings["folder"] = NAME.into();
            return Self {
                name,
                shelf: Shelf::Bucket(bucket),
                settings,
                roots,
                _running: running,
            };
        }
        let disk = Disk::new(files);
        disk.now().is_old = is_old;
        let running = match way {
            "webdav" => dav(disk.clone()).await.unwrap(),
            "sftp" => sftp(disk.clone(), None).await.unwrap().0,
            "ftp" => ftp(disk.clone(), None).await.unwrap(),
            _ => {
                let certificate = Certificate::new().unwrap();
                roots = Roots::These(vec![certificate.root.clone()]);
                ftp(disk.clone(), Some(&certificate)).await.unwrap()
            }
        };
        settings["server"] = match way {
            "webdav" => format!("http://{}/{BASE}/", running.address()).into(),
            _ => running.address().into(),
        };
        Self {
            name,
            shelf: Shelf::Disk(disk),
            settings,
            roots,
            _running: running,
        }
    }

    /// An organization that has it as `/far`.
    pub async fn world(&self) -> World {
        let world = World::new(self.roots.clone()).await;
        let made = world.connect(self.settings.clone()).await;
        made.unwrap_or_else(|e| panic!("{}: {e}", self.name));
        world
    }

    pub fn is(&self, way: &str) -> bool {
        self.name.ends_with(way)
    }

    /// Writes a file, as somebody else would.
    pub fn put(&self, at: &str, text: &str) {
        match &self.shelf {
            Shelf::Bucket(bucket) => bucket.put(at, text),
            Shelf::Disk(disk) => disk.put(at, text),
        }
    }

    pub fn remove(&self, at: &str) {
        match &self.shelf {
            Shelf::Bucket(bucket) => bucket.remove(at),
            Shelf::Disk(disk) => disk.remove(at),
        }
    }

    /// Every file on it. Folders are left out, since a bucket has none.
    pub fn files(&self) -> Vec<String> {
        let mut all = match &self.shelf {
            Shelf::Bucket(bucket) => bucket.all(),
            Shelf::Disk(disk) => disk.all(),
        };
        all.retain(|line| !line.ends_with('/'));
        all
    }
}
