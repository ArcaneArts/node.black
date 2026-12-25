//! Noticing that an older copy of the central database was put back while
//! everything around it stayed.
//!
//! Next to the central database is a small file with the number of a change that
//! it is known to have had. If it ever has fewer, it is an older copy. Then
//! there may be blobs that only the lost part knew, so nothing is cleaned up
//! until somebody says that this is fine.

use super::Store;
use crate::disk::{Disk, Flush, ThisDisk};
use crate::{Error, Result, central, hold};
use std::io::{ErrorKind, Write};
use std::path::Path;

/// The name of that file.
pub(super) const REACHED: &str = "reached";

impl Store {
    /// Compares the two when the store opens.
    pub(super) fn look_for_older(&self) -> Result<()> {
        let path = self.folder.join(REACHED);
        let reached = match std::fs::read_to_string(&path) {
            Ok(text) => text.trim().parse().unwrap_or(0),
            // The first time, or a backup without it.
            Err(e) if e.kind() == ErrorKind::NotFound => 0,
            Err(e) => return Err(Error::io(&path, &e)),
        };
        *hold(&self.reached) = reached;
        if reached > self.central.read(central::last_number)? {
            self.central
                .write(move |conn| central::found_older(conn, reached))?;
            passed!("an older central database is noticed");
        }
        Ok(())
    }

    /// Writes down how far the central database is, if it went on since.
    pub(super) fn write_reached(&self) -> Result<()> {
        let mut reached = hold(&self.reached);
        let last = self.central.read(central::last_number)?;
        if last > *reached {
            write(&self.folder, last, self.flush)?;
            *reached = last;
        }
        Ok(())
    }

    /// Whether an older copy of the central database was put back while other
    /// files are newer. Then [`Storage::clean_up`](crate::Storage::clean_up)
    /// refuses, because what looks unused may be all that is left of something.
    /// Everything else works.
    pub fn is_older(&self) -> Result<bool> {
        self.central.read(central::is_older)
    }

    /// Says that this is fine, and that files which the older copy does not know
    /// about may be removed. What only they had is gone for good after that.
    pub fn accept_older(&self) -> Result<()> {
        self.central.write(central::accept_older)
    }
}

/// Under another name first, so the file is never half written.
fn write(folder: &Path, last: i64, flush: Flush) -> Result<()> {
    let path = folder.join(REACHED);
    let unfinished = path.with_extension("new");
    let about = |e| Error::io(&path, &e);
    step!("write how far it is");
    let mut file = std::fs::File::create(&unfinished).map_err(about)?;
    file.write_all(last.to_string().as_bytes()).map_err(about)?;
    flush.file(&file).map_err(about)?;
    drop(file);
    ThisDisk.rename(&unfinished, &path).map_err(about)?;
    passed!("how far it is is written");
    flush.folder(folder)
}
