//! A file as a tree of pieces: the pieces it is made of, lists of their names, and
//! lists of those. If a little changes, only a few pieces are new.

use crate::backup::Backup;
use crate::sealed::{Kind, Name};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

/// A list ends after a name that begins with a zero, which is one in 256. So one
/// more name in the middle changes that list, and not every list after it.
const LONGEST_LIST: usize = 1024;

/// What a file is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stream {
    /// How long the file is.
    pub bytes: u64,
    /// How many times the names below are names of lists of names.
    pub depth: u8,
    pub pieces: Vec<Name>,
}

/// A file on its way into a backup.
pub(crate) struct Writing {
    longest: usize,
    buffer: Vec<u8>,
    levels: Vec<Vec<Name>>,
    bytes: u64,
}

impl Writing {
    /// `longest` is how long a piece may be. In a database the same page is always
    /// in the same place, so small pieces of a fixed length are right.
    pub fn new(longest: usize) -> Self {
        Self {
            longest,
            buffer: Vec::with_capacity(longest),
            levels: vec![Vec::new()],
            bytes: 0,
        }
    }

    pub fn write(&mut self, to: &mut Backup, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            let room = self.longest - self.buffer.len();
            let (now, later) = bytes.split_at(room.min(bytes.len()));
            self.buffer.extend_from_slice(now);
            bytes = later;
            if self.buffer.len() == self.longest {
                self.cut(to)?;
            }
        }
        Ok(())
    }

    /// Ends the piece here. For lists, where one more line must not move all others.
    pub fn cut(&mut self, to: &mut Backup) -> Result<()> {
        if !self.buffer.is_empty() {
            let name = to.keep(Kind::Part, &self.buffer)?;
            self.bytes += self.buffer.len() as u64;
            self.buffer.clear();
            self.add(to, 0, name)?;
        }
        Ok(())
    }

    fn add(&mut self, to: &mut Backup, level: usize, name: Name) -> Result<()> {
        if self.levels.len() == level {
            self.levels.push(Vec::new());
        }
        self.levels[level].push(name);
        let long = self.levels[level].len();
        if (name.0[0] == 0 && long > 1) || long >= LONGEST_LIST {
            self.close(to, level)?;
        }
        Ok(())
    }

    fn close(&mut self, to: &mut Backup, level: usize) -> Result<()> {
        let names = std::mem::take(&mut self.levels[level]);
        let list: Vec<u8> = names.iter().flat_map(|name| name.0).collect();
        let name = to.keep(Kind::Names, &list)?;
        self.add(to, level + 1, name)
    }

    pub fn finish(mut self, to: &mut Backup) -> Result<Stream> {
        self.cut(to)?;
        let mut level = 0;
        while level + 1 < self.levels.len() {
            if !self.levels[level].is_empty() {
                self.close(to, level)?;
            }
            level += 1;
        }
        Ok(Stream {
            bytes: self.bytes,
            depth: level as u8,
            pieces: self.levels.pop().unwrap_or_default(),
        })
    }
}

impl Stream {
    /// Hands over the file, piece by piece.
    pub fn read(
        &self,
        from: &Backup,
        each: &mut dyn FnMut(&[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut bytes = 0;
        self.walk(from, &mut |name, list| {
            if !list {
                let part = from.piece(name, Kind::Part)?;
                bytes += part.len() as u64;
                each(&part)?;
            }
            Ok(true)
        })?;
        match bytes == self.bytes {
            true => Ok(()),
            false => Err(Error::damaged("a file", "it has another length")),
        }
    }

    pub fn read_all(&self, from: &Backup) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.read(from, &mut |part| {
            out.extend_from_slice(part);
            Ok(())
        })?;
        Ok(out)
    }

    /// Goes through the names of all pieces in order. `each` also hears whether it
    /// is the name of a list, and says whether to go into that.
    pub fn walk(
        &self,
        from: &Backup,
        each: &mut dyn FnMut(Name, bool) -> Result<bool>,
    ) -> Result<()> {
        walk(from, &self.pieces, self.depth, each)
    }
}

fn walk(
    from: &Backup,
    names: &[Name],
    depth: u8,
    each: &mut dyn FnMut(Name, bool) -> Result<bool>,
) -> Result<()> {
    for name in names {
        if each(*name, depth > 0)? && depth > 0 {
            let list = from.piece(*name, Kind::Names)?;
            let names = list.chunks(32).map(|name| name.try_into().map(Name));
            let names: std::result::Result<Vec<_>, _> = names.collect();
            let names = names.map_err(|_| Error::damaged("a list", "a name is cut off"))?;
            walk(from, &names, depth - 1, each)?;
        }
    }
    Ok(())
}
