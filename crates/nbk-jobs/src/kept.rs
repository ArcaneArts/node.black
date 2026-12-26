//! What jobs keep here for each other: caches, and files that the jobs of one run hand
//! over.
//!
//! A cache belongs to a branch. A job only reads those of the branches it was given,
//! and only writes to its own. Otherwise whoever opens a pull request could leave
//! something for the main branch to build with.
//!
//! None of it is in the backups. A file that somebody should have is told to the
//! driver at the end of the job, and lives on in its node.

use crate::store::{Job, Store};
use crate::{Inner, Result, hold, wrong};
use nbk_core::{NodeId, Time};
use nbk_driver::{Blob, JobLeft};
use rusqlite::{OptionalExtension, Row, params};
use std::path::PathBuf;

pub(crate) const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS kept (
      number  INTEGER PRIMARY KEY AUTOINCREMENT,
      node    TEXT NOT NULL,
      job     TEXT NOT NULL,
      sort    TEXT NOT NULL,     -- cache or file
      place   TEXT NOT NULL,     -- the branch of a cache, the run of a file
      name    TEXT NOT NULL,
      version TEXT NOT NULL,
      bytes   INTEGER NOT NULL,
      made    INTEGER NOT NULL,
      used    INTEGER NOT NULL,
      whole   INTEGER NOT NULL,  -- 1 once all of it is here
      days    INTEGER
    ) STRICT;
    CREATE INDEX IF NOT EXISTS kept_by_place ON kept (node, sort, place, name);
    CREATE INDEX IF NOT EXISTS kept_by_job ON kept (job);";

/// How large all caches of one node can be together. The one that was not used for the
/// longest time goes first.
pub(crate) const CACHES: u64 = 10 << 30;
/// How long a cache is kept that nobody uses.
const UNUSED: Time = 7 * 24 * 3600 * 1000;
/// How long a file is kept for later jobs of its run. The node has its own by then.
const HANDED_OVER: Time = 7 * 24 * 3600 * 1000;
/// How long something may take to arrive.
const ARRIVING: Time = 24 * 3600 * 1000;

/// What sort of thing it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Sort {
    Cache,
    File,
}

impl Sort {
    fn name(self) -> &'static str {
        match self {
            Self::Cache => "cache",
            Self::File => "file",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kept {
    pub number: i64,
    pub job: String,
    pub name: String,
    pub bytes: u64,
    pub made: Time,
    pub whole: bool,
    pub days: Option<u32>,
}

const COLUMNS: &str = "number, job, name, bytes, made, whole, days";

fn kept(r: &Row<'_>) -> rusqlite::Result<Kept> {
    Ok(Kept {
        number: r.get(0)?,
        job: r.get(1)?,
        name: r.get(2)?,
        bytes: r.get::<_, i64>(3)?.max(0) as u64,
        made: r.get(4)?,
        whole: r.get(5)?,
        days: r.get(6)?,
    })
}

/// Something new.
pub(crate) struct New<'a> {
    pub sort: Sort,
    pub place: &'a str,
    pub name: &'a str,
    pub version: &'a str,
    pub days: Option<u32>,
}

impl Store {
    /// Where the bytes of one are. Before it is whole, next to it is a folder with its
    /// parts.
    pub fn kept_at(&self, number: i64) -> PathBuf {
        self.folder.join("kept").join(number.to_string())
    }

    pub fn kept_parts(&self, number: i64) -> PathBuf {
        self.folder.join("kept").join(format!("{number}.parts"))
    }

    /// Makes room for one. `None` if there is one with that name.
    pub fn keep_new(&self, job: &Job, new: &New<'_>, now: Time) -> Result<Option<i64>> {
        let node = job.node.as_str();
        let conn = hold(&self.conn);
        let there = "SELECT 1 FROM kept WHERE node = ?1 AND sort = ?2 AND place = ?3 AND name = ?4
                     AND version = ?5 AND whole = 1";
        let with = params![node, new.sort.name(), new.place, new.name, new.version];
        let there = conn.query_row(there, with, |_| Ok(())).optional();
        if there.map_err(wrong)?.is_some() {
            return Ok(None);
        }
        let sql = "INSERT INTO kept (node, job, sort, place, name, version, bytes, made, used, whole, days)
                   VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7, 0, ?8)";
        let with = params![
            node,
            job.id,
            new.sort.name(),
            new.place,
            new.name,
            new.version,
            now,
            new.days
        ];
        conn.execute(sql, with).map_err(wrong)?;
        Ok(Some(conn.last_insert_rowid()))
    }

    /// One that this job is bringing, by its number, or by its name and version.
    pub fn arriving(&self, job: &str, number: i64) -> Result<Option<Kept>> {
        let sql =
            format!("SELECT {COLUMNS} FROM kept WHERE number = ?1 AND job = ?2 AND whole = 0");
        let conn = hold(&self.conn);
        let found = conn.query_row(&sql, params![number, job], kept).optional();
        found.map_err(wrong)
    }

    /// Everything that this job is bringing.
    pub fn all_arriving(&self, job: &str) -> Result<Vec<i64>> {
        let sql = "SELECT number FROM kept WHERE job = ?1 AND whole = 0";
        self.numbers(sql, [job])
    }

    pub fn arriving_called(&self, job: &str, sort: Sort, name: &str) -> Result<Option<Kept>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM kept WHERE job = ?1 AND sort = ?2 AND name = ?3 AND whole = 0
             ORDER BY number DESC LIMIT 1"
        );
        let conn = hold(&self.conn);
        let found = conn.query_row(&sql, params![job, sort.name(), name], kept);
        found.optional().map_err(wrong)
    }

    /// All of it is here.
    pub fn is_whole(&self, number: i64, bytes: u64) -> Result<()> {
        let sql = "UPDATE kept SET whole = 1, bytes = ?2 WHERE number = ?1";
        let done = hold(&self.conn).execute(sql, params![number, bytes as i64]);
        done.map(drop).map_err(wrong)
    }

    /// The cache that fits: the first of these names that there is, or the newest that
    /// begins with one of them. Its own branch first.
    pub fn cache(
        &self,
        node: &NodeId,
        places: &[String],
        names: &[String],
        version: &str,
        now: Time,
    ) -> Result<Option<Kept>> {
        let conn = hold(&self.conn);
        let find = |place: &str, name: &str, exact: bool| {
            // Not LIKE, where some letters mean something else.
            let how = if exact {
                "name = ?3"
            } else {
                "substr(name, 1, length(?3)) = ?3"
            };
            let sql = format!(
                "SELECT {COLUMNS} FROM kept WHERE node = ?1 AND sort = 'cache' AND place = ?2
                 AND {how} AND version = ?4 AND whole = 1 ORDER BY number DESC LIMIT 1"
            );
            let with = params![node.as_str(), place, name, version];
            conn.query_row(&sql, with, kept).optional().map_err(wrong)
        };
        for place in places {
            for name in names {
                for exact in [true, false] {
                    if let Some(found) = find(place, name, exact)? {
                        let sql = "UPDATE kept SET used = ?2 WHERE number = ?1";
                        conn.execute(sql, params![found.number, now])
                            .map_err(wrong)?;
                        return Ok(Some(found));
                    }
                }
            }
        }
        Ok(None)
    }

    /// The files of a run, the newest of each name.
    pub fn handed_over(&self, node: &NodeId, run: &str) -> Result<Vec<Kept>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM kept WHERE node = ?1 AND sort = 'file' AND place = ?2
             AND whole = 1 ORDER BY number"
        );
        self.some_kept(&sql, params![node.as_str(), run])
    }

    fn some_kept(&self, sql: &str, with: impl rusqlite::Params) -> Result<Vec<Kept>> {
        let conn = hold(&self.conn);
        let mut find = conn.prepare_cached(sql).map_err(wrong)?;
        let found = find.query_map(with, kept).map_err(wrong)?;
        found.collect::<rusqlite::Result<_>>().map_err(wrong)
    }

    pub fn left_files(&self, job: &str) -> Result<Vec<Kept>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM kept WHERE job = ?1 AND sort = 'file' AND whole = 1 ORDER BY number"
        );
        self.some_kept(&sql, [job])
    }

    pub fn forget_kept(&self, number: i64) -> Result<()> {
        // First the bytes, so that nothing is left that nobody knows of.
        let _ = std::fs::remove_file(self.kept_at(number));
        let _ = std::fs::remove_dir_all(self.kept_parts(number));
        let done = hold(&self.conn).execute("DELETE FROM kept WHERE number = ?1", [number]);
        done.map(drop).map_err(wrong)
    }

    /// Caches of a node that have to go, so that the others fit.
    fn too_many(&self, node: &NodeId, most: u64) -> Result<Vec<i64>> {
        let sql = "SELECT number FROM (
                     SELECT number, sum(bytes) OVER (ORDER BY used DESC, number DESC) AS all_bytes
                     FROM kept WHERE node = ?1 AND sort = 'cache' AND whole = 1)
                   WHERE all_bytes > ?2";
        self.numbers(sql, params![node.as_str(), most as i64])
    }

    fn numbers(&self, sql: &str, with: impl rusqlite::Params) -> Result<Vec<i64>> {
        let conn = hold(&self.conn);
        let mut find = conn.prepare_cached(sql).map_err(wrong)?;
        let found = find.query_map(with, |r| r.get(0)).map_err(wrong)?;
        found.collect::<rusqlite::Result<_>>().map_err(wrong)
    }

    fn old_kept(&self, now: Time) -> Result<Vec<i64>> {
        let sql = "SELECT number FROM kept
                   WHERE sort = 'cache' AND used < ?1 OR sort = 'file' AND made < ?2
                      OR whole = 0 AND made < ?3";
        self.numbers(
            sql,
            params![now - UNUSED, now - HANDED_OVER, now - ARRIVING],
        )
    }

    fn nodes_with_kept(&self) -> Result<Vec<NodeId>> {
        let conn = hold(&self.conn);
        let mut find = conn
            .prepare_cached("SELECT DISTINCT node FROM kept")
            .map_err(wrong)?;
        let found = find
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(wrong)?;
        let found = found.collect::<rusqlite::Result<Vec<_>>>().map_err(wrong)?;
        Ok(found.into_iter().filter_map(|id| id.parse().ok()).collect())
    }

    fn kept_of(&self, node: &NodeId) -> Result<Vec<i64>> {
        self.numbers("SELECT number FROM kept WHERE node = ?1", [node.as_str()])
    }
}

impl Inner {
    /// What a job left for its node, and where the bytes are.
    pub fn left_by(&self, job: &str) -> Result<(Vec<JobLeft>, Vec<PathBuf>)> {
        let all = self.store.left_files(job)?;
        let places = all.iter().map(|one| self.store.kept_at(one.number));
        let places = places.collect();
        let left = all.into_iter().map(|one| JobLeft {
            name: one.name,
            // The core puts the real one here once it has the bytes.
            blob: Blob {
                id: String::new(),
                bytes: one.bytes,
            },
            days: one.days,
        });
        Ok((left.collect(), places))
    }

    /// Makes room after a cache came in.
    pub fn fit_caches(&self, node: &NodeId) -> Result<()> {
        let mut all = self.store.too_many(node, CACHES)?.into_iter();
        all.try_for_each(|number| self.store.forget_kept(number))
    }

    pub fn drop_old_files(&self) -> Result<()> {
        let mut all = self.store.old_kept(self.now())?.into_iter();
        all.try_for_each(|number| self.store.forget_kept(number))
    }

    /// The same for everything of nodes that are gone.
    pub async fn drop_files_of_nobody(&self) -> Result<()> {
        for node in self.store.nodes_with_kept()? {
            if self.tree().is_gone(&node).await? {
                for number in self.store.kept_of(&node)? {
                    self.store.forget_kept(number)?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{State, Wanted};
    use nbk_link::words::jobs::Spec;
    use nbk_tree::Asker;

    fn job(id: &str) -> Job {
        Job {
            id: id.into(),
            number: 1,
            node: "boat".parse().unwrap(),
            state: State::Running,
            wanted: Wanted {
                who: Asker {
                    user: "sam".parse().unwrap(),
                    through: None,
                    way: None,
                    really: None,
                    handle: "sam".into(),
                    name: "Sam".into(),
                    person: None,
                },
                title: String::new(),
                spec: Spec::default(),
                tags: vec![],
                computer: None,
                tries: 1,
                wait: 0,
                files: vec![],
                into: None,
                by_hand: false,
                over: None,
                borrowed: Default::default(),
                secrets: vec![],
                door: None,
            },
            asked: 0,
            due: 0,
            ended: None,
            why: None,
            left: vec![],
        }
    }

    struct Shelf(
        Store,
        #[allow(dead_code, reason = "it is there as long as this")] tempfile::TempDir,
    );

    impl Shelf {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let store = Store::open(folder.path()).unwrap();
            std::fs::create_dir_all(folder.path().join("kept")).unwrap();
            Self(store, folder)
        }

        fn put(&self, place: &str, name: &str, bytes: u64, now: Time) -> Option<i64> {
            let new = New {
                sort: Sort::Cache,
                place,
                name,
                version: "v",
                days: None,
            };
            let number = self.0.keep_new(&job("a"), &new, now).unwrap()?;
            std::fs::write(self.0.kept_at(number), "x").unwrap();
            self.0.is_whole(number, bytes).unwrap();
            Some(number)
        }

        fn find(&self, node: &str, places: &[&str], names: &[&str], now: Time) -> Option<String> {
            let own = |all: &[&str]| all.iter().map(|one| (*one).to_owned()).collect::<Vec<_>>();
            let node = node.parse().unwrap();
            let found = self.0.cache(&node, &own(places), &own(names), "v", now);
            found.unwrap().map(|kept| kept.name)
        }
    }

    #[test]
    fn a_cache_is_found_by_its_own_branch_first() {
        let shelf = Shelf::new();
        for (place, name) in [
            ("main", "k-1"),
            ("main", "k-2"),
            ("pull", "k-3"),
            ("main", "other_"),
        ] {
            shelf.put(place, name, 1, 1).unwrap();
        }
        let find = |places: &[&str], names: &[&str]| shelf.find("boat", places, names, 2);
        assert_eq!(find(&["main"], &["k-1"]).as_deref(), Some("k-1"));
        // The newest that begins like that.
        assert_eq!(find(&["main"], &["k-9", "k-"]).as_deref(), Some("k-2"));
        assert_eq!(find(&["pull", "main"], &["k-"]).as_deref(), Some("k-3"));
        assert_eq!(find(&["pull", "main"], &["k-1"]).as_deref(), Some("k-1"));
        // What a pull request left is nothing for the main branch.
        assert_eq!(find(&["main"], &["k-3"]), None);
        // Signs that mean something in a search mean nothing here.
        assert_eq!(find(&["main"], &["%"]), None);
        assert_eq!(find(&["main"], &["othe__"]), None);
        // Another repository has nothing of it.
        assert_eq!(shelf.find("ship", &["main"], &["k-1"], 2), None);
        // One that is there is never replaced.
        assert_eq!(shelf.put("main", "k-1", 1, 3), None);
    }

    #[test]
    fn what_nobody_used_goes_first() {
        let shelf = Shelf::new();
        for (name, at) in [("a", 1), ("b", 2), ("c", 3)] {
            shelf.put("main", name, 4, at).unwrap();
        }
        shelf.find("boat", &["main"], &["a"], 4);
        let node = "boat".parse().unwrap();
        let gone = shelf.0.too_many(&node, 8).unwrap();
        for number in gone {
            let place = shelf.0.kept_at(number);
            assert!(place.exists());
            shelf.0.forget_kept(number).unwrap();
            assert!(!place.exists());
        }
        assert_eq!(shelf.find("boat", &["main"], &["b"], 5), None);
        assert!(shelf.find("boat", &["main"], &["a"], 5).is_some());
        assert!(shelf.find("boat", &["main"], &["c"], 5).is_some());
        // And after a week, all of them.
        assert_eq!(shelf.0.old_kept(5 + UNUSED).unwrap().len(), 0);
        assert_eq!(shelf.0.old_kept(6 + UNUSED).unwrap().len(), 2);
    }
}
