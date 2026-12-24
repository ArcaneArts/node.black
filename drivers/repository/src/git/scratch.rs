//! A place for new objects until we know we want them.
//!
//! Trying a merge makes objects, and most tries are only to see whether it
//! would work. So they are made in a folder of their own, on the same disk as
//! the repository, that can read everything in it. Then they are either flushed
//! and moved in, or thrown away.

use super::objects::{self, Objects};
use super::run::Run;
use super::{Error, Id, Repo, Result, disk};
use gix_object::{Kind, Write};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use tempfile::TempDir;

/// Git throws away old folders that start like this when it cleans up, so one
/// that a crash leaves behind does not stay.
pub(super) const PREFIX: &str = "tmp_objdir-";

pub(super) struct Scratch<'a> {
    repo: &'a Repo,
    folder: TempDir,
    all: Arc<gix_odb::Store>,
    own: gix_odb::loose::Store,
}

impl Repo {
    pub(super) fn scratch(&self) -> Result<Scratch<'_>> {
        let top = self.folder.join("objects");
        let named = tempfile::Builder::new().prefix(PREFIX).tempdir_in(&top);
        let folder = named.map_err(|e| Error::disk(&top, &e))?;
        let info = folder.path().join("info");
        disk::make_folder(&info)?;
        let file = info.join("alternates");
        // From where this folder is, one up.
        std::fs::write(&file, "..\n").map_err(|e| Error::disk(&file, &e))?;
        let all = objects::store(folder.path()).map_err(|e| Error::disk(folder.path(), &e))?;
        let own = gix_odb::loose::Store::at(folder.path(), gix_hash::Kind::Sha1);
        Ok(Scratch {
            repo: self,
            folder,
            all,
            own,
        })
    }
}

impl Scratch<'_> {
    /// Reads what is in the repository and what is in here.
    pub fn objects(&self) -> Objects {
        Objects::of(&self.all)
    }

    /// Runs Git so that whatever it makes ends up here.
    pub fn run(&self, name: &str) -> Run {
        self.repo
            .run(name)
            .env("GIT_OBJECT_DIRECTORY", self.folder.path())
    }

    pub fn write(&self, kind: Kind, data: &[u8]) -> Result<Id> {
        self.own
            .write_buf(kind, data)
            .map(Id)
            .map_err(Error::damaged)
    }

    pub fn write_folder(&self, folder: &gix_object::Tree) -> Result<gix_hash::ObjectId> {
        self.own.write(folder).map_err(Error::damaged)
    }

    /// Moves everything into the repository. When this returns it is on disk,
    /// so a branch may point to it.
    pub fn keep(self) -> Result<()> {
        let top = self.repo.folder.join("objects");
        let mut touched = BTreeSet::new();
        for (from, to) in self.files(&top)? {
            disk::flush(&from)?;
            if let Some(folder) = to.parent() {
                disk::make_folder(folder)?;
                touched.insert(folder.to_owned());
            }
            disk::place(&from, &to)?;
        }
        for folder in &touched {
            disk::flush(folder)?;
        }
        disk::flush(&top)
    }

    /// Every object in here, and its place in the repository.
    fn files(&self, top: &std::path::Path) -> Result<Vec<(PathBuf, PathBuf)>> {
        let list = |folder: &std::path::Path| -> Result<Vec<PathBuf>> {
            let entries = std::fs::read_dir(folder).map_err(|e| Error::disk(folder, &e))?;
            let paths = entries.map(|e| e.map(|e| e.path()));
            paths
                .collect::<std::io::Result<_>>()
                .map_err(|e| Error::disk(folder, &e))
        };
        let mut files = Vec::new();
        for folder in list(self.folder.path())? {
            let name = folder.file_name().unwrap_or_default().to_owned();
            if name == "info" || !folder.is_dir() {
                continue;
            }
            for file in list(&folder)? {
                let to = top.join(&name).join(file.file_name().unwrap_or_default());
                files.push((file, to));
            }
        }
        // Git leaves `pack` empty here. If it ever did not, an index would have
        // to come after its pack, and `.pack` sorts after `.idx`.
        files.sort_by(|(a, _), (b, _)| b.cmp(a));
        Ok(files)
    }
}
