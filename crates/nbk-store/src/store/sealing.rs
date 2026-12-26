//! The key of the organization, and sealing files with it.
//!
//! Every new store seals the files that people put in it. One from before that is
//! switched over while it is in use: from then on new files are sealed, and the
//! older ones one after the other.

use super::Store;
use crate::blobs::{Hash, Seals};
use crate::types::{Sealed, SealedSoFar};
use crate::{Error, Key, Result, central};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const NOTHING: i64 = 0;
/// Some older files are not sealed yet.
const NEW_ONES: i64 = 1;
const EVERYTHING: i64 = 2;

impl Store {
    /// Reads the key when the store opens. It is made only if there never was one:
    /// a new key would hide that the right one is gone.
    pub(super) fn find_the_key(&self, file: &Path) -> Result<()> {
        let known = self.central.read(central::sealing)?;
        let so_far = known.so_far.unwrap_or(EVERYTHING);
        // A store that was just restored had one, and does not know which.
        let new = known.key.is_none() && !known.secrets && matches!(known.so_far, None | Some(0));
        let key = match self.read_key(file, new, known.key.as_deref()) {
            // Without the key the secrets are lost, and nothing else is.
            Err(Error::NoKey { .. } | Error::Damaged { .. }) if so_far == NOTHING => {
                return Ok(());
            }
            key => key?,
        };
        if known.key.is_none() {
            let mark = key.mark();
            self.central
                .write(move |conn| central::sealed_with(conn, so_far, mark))?;
            passed!("the store knows its key");
        }
        self.seal.know(&key)?;
        if so_far != NOTHING {
            self.blobs.seal_with(Seals::new(&key));
        }
        Ok(())
    }

    /// Reads the key, and compares it with the one the store knows.
    fn read_key(&self, file: &Path, make: bool, known: Option<&[u8]>) -> Result<Key> {
        let key = match make {
            true => Key::read_or_make_with(file, self.flush)?,
            false => Key::read_with(file, self.flush).map_err(Error::no_key)?,
        };
        match known {
            Some(known) if *known != key.mark() => {
                let file = file.display().to_string();
                Err(Error::WrongKey { file })
            }
            _ => Ok(key),
        }
    }

    /// Which files are sealed.
    pub fn sealed_so_far(&self) -> Result<SealedSoFar> {
        Ok(match self.central.read(central::sealing)?.so_far {
            Some(EVERYTHING) => SealedSoFar::Everything,
            Some(NEW_ONES) => SealedSoFar::NewOnes,
            _ => SealedSoFar::Nothing,
        })
    }

    /// Seals the files of a store from before that was done.
    ///
    /// People go on working. `go_on` is asked before each file, and `stop` ends it
    /// in the middle of one. If the program ends on the way, new files are sealed all
    /// the same, and this has to be called again for the rest. Files that are damaged
    /// stay as they are.
    pub fn seal_older_files(
        &self,
        go_on: &mut dyn FnMut(&Sealed) -> bool,
        stop: &AtomicBool,
    ) -> Result<Sealed> {
        let known = self.central.read(central::sealing)?;
        if known.so_far == Some(EVERYTHING) {
            return Ok(Sealed::default());
        }
        let key = self.read_key(&self.key, false, known.key.as_deref())?;
        let mark = key.mark();
        if known.so_far != Some(NEW_ONES) {
            // Before the first file is, or nobody would know what that was sealed
            // with.
            self.central
                .write(move |conn| central::sealed_with(conn, NEW_ONES, mark))?;
            passed!("new files are sealed from now on");
        }
        self.blobs.seal_with(Seals::new(&key));
        // One that somebody began to write before that ends up open, and maybe where
        // this has been already. Then it takes another round.
        let last = self.blobs.seals_all();
        let mut done = self.blobs.seal_old(go_on, stop)?;
        done.stopped |= !last;
        if !done.stopped && done.damaged.is_empty() {
            self.central
                .write(move |conn| central::sealed_with(conn, EVERYTHING, mark))?;
        }
        Ok(done)
    }

    /// The file that a blob is in. For whoever looks after the disk: the name of the
    /// file says nothing.
    pub fn file_of(&self, blob: &str) -> Result<PathBuf> {
        self.blobs.file(central::named(blob)?)
    }
}

/// How many files in the folder of a store are not sealed, also while a program has
/// it open. It only looks at their names.
pub fn not_sealed(folder: &Path) -> Result<u64> {
    let folder = folder.join("blobs");
    let mut open = 0;
    let list = |folder: &Path| -> Result<Vec<String>> {
        let about = |e| Error::io(folder, &e);
        let mut names = Vec::new();
        for one in match std::fs::read_dir(folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(names),
            all => all.map_err(about)?,
        } {
            names.extend(one.map_err(about)?.file_name().into_string());
        }
        Ok(names)
    };
    for start in list(&folder)?.iter().filter(|start| start.len() == 2) {
        let names = list(&folder.join(start))?;
        let ours = names.iter().map(|rest| format!("{start}{rest}"));
        open += ours.filter(|name| name.parse::<Hash>().is_ok()).count() as u64;
    }
    Ok(open)
}
