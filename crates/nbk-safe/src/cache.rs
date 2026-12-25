//! What is in a backup and where, on this computer, so that not everything has to
//! be looked up there. It can be thrown away at any time: the packs say the same.

use crate::sealed::{Kind, Name};
use crate::stream::Stream;
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
#[cfg(test)]
use std::collections::HashSet;
use std::path::Path;

/// Goes up when the tables change. An older file is made again.
const VERSION: u32 = 1;

pub(crate) struct Cache(Connection);

/// Where a piece is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub kind: Kind,
    pub pack: String,
    pub start: u64,
    pub bytes: usize,
}

/// A piece in a pack, as the pack lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    pub name: Name,
    pub kind: Kind,
    pub start: u32,
    pub bytes: u32,
}

/// A pack, and how much of it is what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pack {
    pub number: i64,
    pub name: String,
    /// It cannot be read. Whatever was in it was copied again, as far as it was
    /// still there.
    pub broken: bool,
}

impl Cache {
    /// Opens the file, or makes it again if it is damaged or from another version.
    pub fn open(file: &Path) -> Result<Self> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, &e))?;
        }
        let try_it = || {
            let conn = Connection::open(file)?;
            conn.pragma_update(None, "journal_mode", "wal")?;
            Self::set_up(conn)
        };
        match try_it() {
            Ok(Some(cache)) => Ok(cache),
            _ => {
                for ending in ["", "-wal", "-shm"] {
                    let mut name = file.to_owned().into_os_string();
                    name.push(ending);
                    let _ = std::fs::remove_file(name);
                }
                let wrong = || Error::Refused("the list of what is in the backup is new".into());
                try_it()?.ok_or_else(wrong)
            }
        }
    }

    pub fn in_memory() -> Result<Self> {
        let made = Self::set_up(Connection::open_in_memory()?)?;
        made.ok_or_else(|| Error::Refused("this list is new".into()))
    }

    fn set_up(conn: Connection) -> rusqlite::Result<Option<Self>> {
        let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))?;
        if version == 0 {
            conn.execute_batch(
                "BEGIN;
                 CREATE TABLE packs (number INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE,
                                     broken INTEGER NOT NULL) STRICT;
                 CREATE TABLE pieces (name BLOB NOT NULL, pack INTEGER NOT NULL,
                                      kind INTEGER NOT NULL, start INTEGER NOT NULL,
                                      bytes INTEGER NOT NULL,
                                      PRIMARY KEY (name, pack)) STRICT, WITHOUT ROWID;
                 CREATE INDEX pieces_by_pack ON pieces (pack, name);
                 -- Files as they were in the last state, to tell which ones changed.
                 CREATE TABLE files (path TEXT PRIMARY KEY, mark TEXT NOT NULL,
                                     stream TEXT NOT NULL) STRICT, WITHOUT ROWID;
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
            return Ok(Some(Self(conn)));
        }
        Ok((version == VERSION).then_some(Self(conn)))
    }

    /// The names of all packs.
    pub fn packs(&self) -> Result<Vec<Pack>> {
        let mut find = self.0.prepare("SELECT number, name, broken FROM packs")?;
        let found = find.query_map([], |r| {
            Ok(Pack {
                number: r.get(0)?,
                name: r.get(1)?,
                broken: r.get(2)?,
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// Remembers a pack that cannot be read.
    pub fn add_broken(&self, pack: &str) -> Result<()> {
        let sql = "INSERT INTO packs (name, broken) VALUES (?1, 1) ON CONFLICT DO NOTHING";
        self.0.execute(sql, [pack])?;
        Ok(())
    }

    pub fn add(&mut self, pack: &str, entries: &[Entry]) -> Result<()> {
        let all = self.0.transaction()?;
        all.execute("INSERT INTO packs (name, broken) VALUES (?1, 0)", [pack])?;
        let number = all.last_insert_rowid();
        {
            let sql = "INSERT INTO pieces VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING";
            let mut add = all.prepare_cached(sql)?;
            for it in entries {
                let kind = it.kind as u8;
                add.execute(params![it.name.0, number, kind, it.start, it.bytes])?;
            }
        }
        Ok(all.commit()?)
    }

    pub fn forget(&mut self, pack: &str) -> Result<()> {
        let all = self.0.transaction()?;
        let sql = "DELETE FROM pieces WHERE pack = (SELECT number FROM packs WHERE name = ?1)";
        all.execute(sql, [pack])?;
        all.execute("DELETE FROM packs WHERE name = ?1", [pack])?;
        Ok(all.commit()?)
    }

    pub fn has(&self, name: Name) -> Result<bool> {
        let sql = "SELECT 1 FROM pieces WHERE name = ?1";
        Ok(self.0.prepare_cached(sql)?.exists([name.0])?)
    }

    /// Everywhere a piece is. It can be in two packs.
    pub fn places(&self, name: Name) -> Result<Vec<Place>> {
        let sql = "SELECT kind, packs.name, start, bytes FROM pieces
                   JOIN packs ON number = pack WHERE pieces.name = ?1";
        let mut find = self.0.prepare_cached(sql)?;
        let found = find.query_map([name.0], |r| {
            let kind = Kind::from_number(r.get(0)?);
            let (pack, start, bytes) = (r.get(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?);
            Ok(kind.map(|kind| Place {
                kind,
                pack,
                start: start as u64,
                bytes: bytes as usize,
            }))
        })?;
        let found = found.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(found.into_iter().flatten().collect())
    }

    /// The pieces of one pack, and how long each is.
    pub fn inside(&self, pack: i64) -> Result<Vec<(Name, Place)>> {
        let sql = "SELECT pieces.name, kind, packs.name, start, bytes FROM pieces
                   JOIN packs ON number = pack WHERE pack = ?1 ORDER BY start";
        let mut find = self.0.prepare_cached(sql)?;
        let found = find.query_map([pack], |r| {
            let (kind, pack) = (Kind::from_number(r.get(1)?), r.get(2)?);
            let (start, bytes) = (r.get::<_, i64>(3)?, r.get::<_, i64>(4)?);
            let place = kind.map(|kind| Place {
                kind,
                pack,
                start: start as u64,
                bytes: bytes as usize,
            });
            Ok(place.map(|place| (r.get(0).map(Name), place)))
        })?;
        let mut out = Vec::new();
        for one in found {
            if let Some((name, place)) = one? {
                out.push((name?, place));
            }
        }
        Ok(out)
    }

    /// What a file was made of, if it still has this mark.
    pub fn unchanged(&self, path: &str, mark: &str) -> Result<Option<Stream>> {
        let sql = "SELECT stream FROM files WHERE path = ?1 AND mark = ?2";
        let mut find = self.0.prepare_cached(sql)?;
        let found = find.query_row([path, mark], |r| r.get::<_, String>(0));
        let found = found.optional()?;
        Ok(found.and_then(|text| serde_json::from_str(&text).ok()))
    }

    /// Remembers the files of a new state, in place of the ones before.
    pub fn set_files(&mut self, files: &[(String, String, Stream)]) -> Result<()> {
        let all = self.0.transaction()?;
        all.execute("DELETE FROM files", [])?;
        {
            let mut add = all.prepare("INSERT OR REPLACE INTO files VALUES (?1, ?2, ?3)")?;
            for (path, mark, stream) in files {
                let stream = serde_json::to_string(stream).unwrap_or_default();
                add.execute([path, mark, &stream])?;
            }
        }
        Ok(all.commit()?)
    }

    /// The names of all pieces in all packs that are not in this set.
    #[cfg(test)]
    pub fn others(&self, than: &HashSet<Name>) -> Vec<Name> {
        let mut find = self.0.prepare("SELECT DISTINCT name FROM pieces").unwrap();
        let found = find.query_map([], |r| r.get(0).map(Name)).unwrap();
        let found = found.map(rusqlite::Result::unwrap);
        found.filter(|name| !than.contains(name)).collect()
    }
}
