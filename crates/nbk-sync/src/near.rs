//! Contents from other computers in the same network, and for them.
//!
//! The server stays the one who decides: what is in a file, who may have it, and
//! what the hash of each piece is. Another computer only passes bytes. Every piece
//! is checked before it is written down, so one that lies, breaks off or is slow
//! costs a little time and nothing else. What is missing at the end comes from the
//! server, as if none of this was here.
//!
//! How computers find each other and talk is not in here. See `nbk-direct`.

use crate::cache::{hash_of, is_hash};
use crate::device::{Device, Inner};
use crate::folder::disk::Source;
use crate::status::OnItsWay;
use crate::{Error, Result, about};
use nbk_core::Bytes;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Weak};

/// No piece is longer, whatever a server says. All of one is in memory.
const LONGEST: u64 = 64 << 20;

/// Other computers in the same network that may have the contents of one file.
///
/// Everything here may wait, but not for long: as long as it does, nothing comes
/// from the server either. Dropping it says that nobody looks for them any more.
pub trait Near: Send {
    /// How long each piece is. The last one is shorter.
    fn piece(&self) -> u64;
    /// The hash of a piece, as the server says it. `None` if it does not say.
    fn hash(&mut self, piece: u64) -> Option<String>;
    /// The next computer, to read from this byte until the end. `None` once there is
    /// nobody left to ask.
    fn next(&mut self, from: u64) -> Option<Bytes>;
    /// What the last one gave was something else than what the server says.
    fn lied(&mut self);
}

impl Inner {
    /// Takes as much as there is from other computers, and says how much of the file
    /// is here after that.
    pub(crate) fn from_near(
        &self,
        near: &mut dyn Near,
        name: &str,
        (file, path): (&mut File, &Path),
        hasher: &mut Sha256,
        (mut have, size): (u64, u64),
        moving: &OnItsWay<'_>,
    ) -> Result<u64> {
        let long = near.piece();
        if long == 0 || long > LONGEST {
            return Ok(have);
        }
        let mut piece = Vec::new();
        while have < size {
            // A piece can only be checked as a whole. So one that is here in part is
            // read again from its beginning.
            let Some(mut from) = near.next(have / long * long) else {
                break;
            };
            while have < size {
                let number = have / long;
                let start = number * long;
                let Some(hash) = near.hash(number) else {
                    return Ok(have);
                };
                // As much as fits. It is far smaller than what a file can say it is.
                piece.resize(long.min(size - start) as usize, 0);
                if from.read_exact(&mut piece).is_err() {
                    break;
                }
                if hash_of(&piece) != hash && !broken!("believes what another computer says") {
                    near.lied();
                    break;
                }
                let new = &piece[(have - start) as usize..];
                file.write_all(new).map_err(|e| Error::io(path, &e))?;
                hasher.update(new);
                have += new.len() as u64;
                moving.at(have);
                passed!("a piece arrived from another computer");
                if self.live().stop {
                    return Err(Error::Busy { file: name.into() });
                }
            }
        }
        Ok(have)
    }
}

/// What a device can give to other computers. It does not keep the device open.
///
/// Whoever has this has to know that the other computer may have what it asks for,
/// at this moment. The device does not.
#[derive(Clone)]
pub struct Shelf(Weak<Inner>);

/// Contents that are open, to give them away.
pub struct Held {
    file: Box<dyn Source>,
    /// What it was when it was opened, if somebody could change it.
    was: Option<crate::Seen>,
    whole: bool,
}

impl Device {
    /// What this device can give to other computers.
    pub fn shelf(&self) -> Shelf {
        Shelf(Arc::downgrade(&self.it))
    }
}

impl Inner {
    /// Whether nothing goes out at all right now.
    fn rests(&self) -> bool {
        let live = self.live();
        let away = live.stop || !live.sure;
        drop(live);
        let paused = || self.db.read(about::paused).unwrap_or(true);
        away || self.may_show().is_err() || paused()
    }

    fn hold_out(&self, hash: &str) -> Option<Held> {
        if !is_hash(hash) || self.rests() && !broken!("gives while it is signed out") {
            return None;
        }
        if self.cache.has(hash) {
            // Nobody writes to these.
            let (file, _) = self.disk.open(&self.cache.place(hash)).ok()?;
            let (was, whole) = (None, true);
            return Some(Held { file, was, whole });
        }
        if let Some(path) = self.find_contents(hash).ok()? {
            let (file, was) = self.disk.open(&path).ok()?;
            // It is in somebody's folder. What is open has to be the very file that
            // had these contents when we last looked, and not one that just took its
            // place.
            let same = self.find_contents(hash).ok()?.as_ref() == Some(&path);
            let now = self.disk.look(&path).ok()??;
            let fits = same && !was.away && now.untouched(&was);
            return fits.then_some(Held {
                file,
                was: Some(was),
                whole: true,
            });
        }
        // On its way here. More of it comes while somebody reads.
        let (file, _) = self.disk.open(&self.cache.coming(hash)).ok()?;
        let (was, whole) = (None, false);
        Some(Held { file, was, whole })
    }
}

impl Shelf {
    /// Opens contents that are here, or are just arriving. Nothing if they are not, and
    /// nothing while nobody is signed in, or somebody paused everything.
    pub fn open(&self, hash: &str) -> Option<Held> {
        self.0.upgrade()?.hold_out(hash)
    }

    /// Whether it gives nothing right now, whatever anybody asks for. Also once the
    /// device is closed.
    pub fn rests(&self) -> bool {
        self.0.upgrade().is_none_or(|it| it.rests())
    }
}

impl Held {
    /// Whether all of it was here when this was opened.
    pub fn is_whole(&self) -> bool {
        self.whole
    }

    /// How much of it there is by now.
    pub fn bytes(&self) -> io::Result<u64> {
        Ok(self.file.look()?.bytes)
    }

    /// Reads from a place in it. Nothing if there is nothing there, or not yet. An
    /// error if somebody changed the file, and then nothing of the change is given.
    pub fn read(&mut self, at: u64, into: &mut [u8]) -> io::Result<usize> {
        self.file.seek(SeekFrom::Start(at))?;
        let mut read = 0;
        while read < into.len() {
            match self.file.read(&mut into[read..]) {
                Ok(0) => break,
                Ok(more) => read += more,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        // After reading, or somebody could write in between.
        if let Some(was) = &self.was
            && !self.file.look()?.same_contents(was)
            && !broken!("gives a file that somebody is changing")
        {
            into.fill(0);
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(read)
    }
}
