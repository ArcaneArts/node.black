//! What is in a backup and where, on this computer, so that not everything has to
//! be looked up there. It can be thrown away at any time: the packs say the same.

use crate::sealed::{Kind, Name};
use crate::stream::Stream;
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

/// Goes up when the tables change. An older file is made again.
const VERSION: u32 = 2;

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
    /// Something in it is damaged. Whatever was in it is copied again, as far as it
    /// is still there. The pieces that are left can still be read, for states that
    /// have nothing else.
    pub broken: bool,
    /// How long it is. Zero if nobody knows.
    pub bytes: u64,
    /// Since when nothing needs what is in it. Nothing new may rely on it, because it
    /// goes soon.
    pub unneeded: Option<i64>,
}

impl Cache {
    /// Opens the file, or makes it again if it is damaged or from another version.
    pub fn open(file: &Path) -> Result<Self> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| Error::io(folder, &e))?;
        }
        let try_it = || {
            let conn = Connection::open(file)?;
            // Not a log beside it, whose index is a mapped file. If the disk went
            // away, that would end the whole program. One transaction for each
            // pack does not need to be faster.
            conn.pragma_update(None, "journal_mode", "truncate")?;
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
                                     broken INTEGER NOT NULL,
                                     bytes INTEGER NOT NULL,
                                     -- Since when nothing needs it any more.
                                     unneeded INTEGER) STRICT;
                 CREATE TABLE pieces (name BLOB NOT NULL, pack INTEGER NOT NULL,
                                      kind INTEGER NOT NULL, start INTEGER NOT NULL,
                                      bytes INTEGER NOT NULL,
                                      PRIMARY KEY (name, pack)) STRICT, WITHOUT ROWID;
                 CREATE INDEX pieces_by_pack ON pieces (pack, name);
                 -- Files as they were in the last state, to tell which ones changed.
                 CREATE TABLE files (path TEXT PRIMARY KEY, mark TEXT NOT NULL,
                                     stream TEXT NOT NULL) STRICT, WITHOUT ROWID;
                 -- States that were written from here, in case a list leaves one out.
                 CREATE TABLE states (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
            return Ok(Some(Self(conn)));
        }
        Ok((version == VERSION).then_some(Self(conn)))
    }

    /// The names of all packs.
    pub fn packs(&self) -> Result<Vec<Pack>> {
        let mut find = self
            .0
            .prepare("SELECT number, name, broken, bytes, unneeded FROM packs")?;
        let found = find.query_map([], |r| {
            Ok(Pack {
                number: r.get(0)?,
                name: r.get(1)?,
                broken: r.get(2)?,
                bytes: r.get::<_, i64>(3)? as u64,
                unneeded: r.get(4)?,
            })
        })?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    /// Remembers that something in a pack is damaged.
    pub fn set_broken(&self, pack: &str) -> Result<()> {
        let sql = "INSERT INTO packs (name, broken, bytes) VALUES (?1, 1, 0)
                   ON CONFLICT DO UPDATE SET broken = 1";
        self.0.execute(sql, [pack])?;
        Ok(())
    }

    pub fn add(&mut self, pack: &str, bytes: u64, entries: &[Entry]) -> Result<()> {
        let all = self.0.transaction()?;
        let sql = "INSERT INTO packs (name, broken, bytes) VALUES (?1, 0, ?2)";
        all.execute(sql, params![pack, bytes as i64])?;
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

    /// Remembers since when nothing needs a pack, or that something does.
    pub fn set_unneeded(&self, pack: i64, since: Option<i64>) -> Result<()> {
        let sql = "UPDATE packs SET unneeded = ?2 WHERE number = ?1";
        self.0.execute(sql, params![pack, since])?;
        Ok(())
    }

    /// The states that were written from here.
    pub fn states(&self) -> Result<Vec<String>> {
        let mut find = self.0.prepare("SELECT name FROM states")?;
        let found = find.query_map([], |r| r.get(0))?;
        Ok(found.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_state(&self, name: &str) -> Result<()> {
        let sql = "INSERT INTO states VALUES (?1) ON CONFLICT DO NOTHING";
        self.0.execute(sql, [name])?;
        Ok(())
    }

    pub fn forget_state(&self, name: &str) -> Result<()> {
        self.0
            .execute("DELETE FROM states WHERE name = ?1", [name])?;
        Ok(())
    }

    pub fn forget(&mut self, pack: &str) -> Result<()> {
        let all = self.0.transaction()?;
        let sql = "DELETE FROM pieces WHERE pack = (SELECT number FROM packs WHERE name = ?1)";
        all.execute(sql, [pack])?;
        all.execute("DELETE FROM packs WHERE name = ?1", [pack])?;
        Ok(all.commit()?)
    }

    /// Whether a piece is in a pack that is good and stays.
    pub fn has(&self, name: Name) -> Result<bool> {
        let sql = "SELECT 1 FROM pieces JOIN packs ON number = pack
                   WHERE pieces.name = ?1 AND broken = 0 AND unneeded IS NULL";
        Ok(self.0.prepare_cached(sql)?.exists([name.0])?)
    }

    /// Everywhere a piece is, good packs first.
    pub fn places(&self, name: Name) -> Result<Vec<Place>> {
        let sql = "SELECT kind, packs.name, start, pieces.bytes FROM pieces
                   JOIN packs ON number = pack WHERE pieces.name = ?1
                   ORDER BY broken, unneeded IS NOT NULL";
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
        let sql = "SELECT pieces.name, kind, packs.name, start, pieces.bytes FROM pieces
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
}
