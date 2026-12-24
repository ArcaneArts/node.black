//! Folders for nodes that sync in their own way, such as with Git.
//!
//! What is in one is up to the driver and the programs it runs. The store makes
//! it, measures it and removes it with its node, and promises nothing about
//! what others write there.

use super::{Store, check_id};
use crate::disk::{Disk, ThisDisk, flush_folder};
use crate::{Error, Result, Storage, central};
use std::io::ErrorKind;
use std::path::PathBuf;

impl Store {
    pub(super) fn make_folder(&self, node: &str) -> Result<PathBuf> {
        if check_id(node).is_err() {
            // It would be the path of something else.
            return Err(Error::not_found(format!("node {node}")));
        }
        let folder = self.folders.join(node);
        if !folder.is_dir() {
            // While nobody can remove the node.
            let _alone = self.files.alone(node);
            self.entry(node)?;
            step!("make the folder of a node");
            let made = ThisDisk.make_folder(&folder);
            made.map_err(|e| Error::io(&folder, &e))?;
            flush_folder(&self.folders)?;
            passed!("a node has a folder");
        }
        Ok(folder)
    }

    pub(super) fn remove_folder(&self, node: &str) -> Result<()> {
        let folder = self.folders.join(node);
        step!("remove the folder of a node");
        match std::fs::remove_dir_all(&folder) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(Error::io(&folder, &e)),
            Err(_) => Ok(()),
            Ok(()) => flush_folder(&self.folders),
        }
    }

    /// Adds up the files in a folder, and remembers it for the totals.
    pub(super) fn measure_folder(&self, node: &str) -> Result<u64> {
        self.entry(node)?;
        let mut bytes = 0;
        let mut folders = vec![self.folders.join(node)];
        while let Some(folder) = folders.pop() {
            let files = match std::fs::read_dir(&folder) {
                Ok(files) => files,
                // Other programs may be tidying in here at the same time.
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(Error::io(&folder, &e)),
            };
            for file in files {
                let file = file.map_err(|e| Error::io(&folder, &e))?;
                // A link counts as itself and is not followed.
                match file.metadata() {
                    Ok(about) if about.is_dir() => folders.push(file.path()),
                    Ok(about) => bytes += about.len(),
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(Error::io(&file.path(), &e)),
                }
            }
        }
        let node = node.to_owned();
        self.central
            .write(move |conn| central::measured(conn, &node, bytes))?;
        Ok(bytes)
    }
}
