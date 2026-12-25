//! One file: grouped writes, refusals, versions, and dying at every step.

use super::faults;
use super::faults::QUICK;
use super::kill::{
    Journal, die_at, finish, journal, kill_after_a_while, places, side_by_side, start,
};
use super::settings;
use crate::db::{Db, IfMissing, Layout, Step};
use crate::disk::Flush;
use crate::{Error, Result};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::mpsc;

/// Every change is two halves, so a half-saved one can be seen.
const FIRST: Layout = Layout {
    steps: &[Step::Sql(
        "CREATE TABLE halves (who INTEGER, n INTEGER, half INTEGER, bytes BLOB,
        PRIMARY KEY (who, n, half)) STRICT",
    )],
};
/// Two versions later, with something to work out from what was there.
const THIRD: Layout = Layout {
    steps: &[
        FIRST.steps[0],
        Step::Sql(
            "ALTER TABLE halves ADD COLUMN size INTEGER;
         UPDATE halves SET size = length(bytes)",
        ),
        Step::Sql(
            "CREATE TABLE total (size INTEGER) STRICT;
         INSERT INTO total SELECT coalesce(sum(size), 0) FROM halves",
        ),
    ],
};

fn open(folder: &Path, layout: Layout) -> Result<Db> {
    Db::open(
        &folder.join("one.db"),
        layout,
        IfMissing::Make,
        2,
        Flush::Always,
    )
}

/// The same bytes every time, and different for every change.
fn bytes(who: i64, n: i64, half: i64) -> Vec<u8> {
    let long = 10 + (n * 977 + who * 31) % 6000;
    (0..long).map(|i| (i * 7 + n + who + half) as u8).collect()
}

fn add(conn: &Connection, who: i64, n: i64, layout: Layout) -> Result<()> {
    for half in 0..2 {
        let bytes = bytes(who, n, half);
        let size = bytes.len() as i64;
        if layout.steps.len() == 1 {
            let sql = "INSERT INTO halves (who, n, half, bytes) VALUES (?1, ?2, ?3, ?4)";
            conn.execute(sql, params![who, n, half, bytes])?;
        } else {
            let sql = "INSERT INTO halves VALUES (?1, ?2, ?3, ?4, ?5)";
            conn.execute(sql, params![who, n, half, bytes, size])?;
            conn.execute("UPDATE total SET size = size + ?1", [size])?;
        }
    }
    Ok(())
}

/// In the child: some changes, an upgrade, and some more.
pub fn scenario(folder: &Path) {
    let journal = Journal::open(&folder.join("journal"));
    for (layout, numbers) in [(FIRST, 0..3), (THIRD, 3..6)] {
        let db = open(folder, layout).unwrap();
        for n in numbers {
            let change = json!([0, n]);
            journal.trying(&change);
            db.write(move |conn| add(conn, 0, n, layout)).unwrap();
            journal.confirmed(&change);
        }
    }
}

/// In the child: several writers, until somebody ends it.
pub fn many_writers(folder: &Path) {
    let path = folder.join("journal");
    let before = super::kill::journal(&path);
    let journal = Journal::open(&path);
    let db = open(folder, THIRD).unwrap();
    std::thread::scope(|scope| {
        for who in 0..6 {
            let next = before.iter().filter(|(c, _)| c[0] == who).count() as i64;
            let (db, journal) = (&db, &journal);
            scope.spawn(move || {
                for n in next.. {
                    let change = json!([who, n]);
                    journal.trying(&change);
                    db.write(move |conn| add(conn, who, n, THIRD)).unwrap();
                    journal.confirmed(&change);
                }
            });
        }
    });
}

/// Everything wrong with what a child left behind.
fn look(folder: &Path) -> Vec<String> {
    let mut wrong = Vec::new();
    let db = open(folder, THIRD).unwrap();
    let (rows, total, whole) = db
        .read(|conn| {
            let sql = "SELECT who, n, half, bytes FROM halves ORDER BY who, n, half";
            let mut rows = conn.prepare(sql)?;
            let rows = rows
                .query_map([], |r| {
                    Ok((
                        [r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?],
                        r.get::<_, Vec<u8>>(3)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let total: i64 = conn.query_row("SELECT size FROM total", [], |r| r.get(0))?;
            let whole: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            Ok((rows, total, whole))
        })
        .unwrap();
    if whole != "ok" {
        wrong.push(format!("the file is damaged: {whole}"));
    }
    let size: usize = rows.iter().map(|(_, b)| b.len()).sum();
    if total != size as i64 {
        wrong.push(format!("the total says {total} and it is {size}"));
    }
    let tried = journal(&folder.join("journal"));
    let mut found = Vec::new();
    for pair in rows.chunks(2) {
        let [who, n, _] = pair[0].0;
        let expected: Vec<_> = (0..2).map(|h| ([who, n, h], bytes(who, n, h))).collect();
        if pair != expected {
            wrong.push(format!("change {who} {n} is half there or different"));
            break;
        }
        found.push(json!([who, n]));
    }
    for (change, confirmed) in &tried {
        if *confirmed && !found.contains(change) {
            wrong.push(format!("change {change} was confirmed and is gone"));
        }
    }
    let known: Vec<&Value> = tried.iter().map(|(c, _)| c).collect();
    for change in found.iter().filter(|c| !known.contains(c)) {
        wrong.push(format!("change {change} is there and nobody tried it"));
    }
    wrong
}

#[test]
fn dying_at_any_step_loses_nothing() {
    let home = tempfile::tempdir().unwrap();
    let whole = home.path().join("whole");
    std::fs::create_dir(&whole).unwrap();
    let places = places("db", &whole, &[]);
    assert_eq!(look(&whole), Vec::<String>::new());
    assert!(places.len() > 30, "{places:?}");

    side_by_side(&places, |place| {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        die_at(place, "db", folder.path(), &[QUICK]);
        assert_eq!(look(folder.path()), Vec::<String>::new(), "at {place}");
    });
}

#[test]
fn dying_at_random_moments_loses_nothing() {
    side_by_side(&[1, 2, 3, 4], |_| {
        let folder = tempfile::tempdir().unwrap();
        for round in 0..12 {
            let child = start("db many", folder.path(), &[]);
            kill_after_a_while(child, &folder.path().join("journal"));
            assert_eq!(look(folder.path()), Vec::<String>::new(), "round {round}");
        }
        let done = journal(&folder.path().join("journal"));
        let confirmed = done.iter().filter(|(_, c)| *c).count();
        assert!(confirmed > 50, "only {confirmed} changes were confirmed");
    });
}

#[test]
fn the_kill_test_notices_a_confirmation_that_came_too_early() {
    let folder = tempfile::tempdir().unwrap();
    let early = [(faults::BROKEN, "confirms before saving")];
    finish(start("db", folder.path(), &early));
    let wrong = look(folder.path()).join("\n");
    assert!(wrong.contains("was confirmed and is gone"), "{wrong}");
}

#[test]
fn whatever_is_waiting_shares_one_flush() {
    let folder = tempfile::tempdir().unwrap();
    let db = open(folder.path(), THIRD).unwrap();
    let (started, wait_for_start) = mpsc::channel();
    let (go, wait_for_go) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let db = &db;
        scope.spawn(move || {
            db.write(move |_| {
                started.send(()).unwrap();
                wait_for_go.recv().unwrap();
                Ok(())
            })
        });
        wait_for_start.recv().unwrap();
        let waiting: Vec<_> = (0..20)
            .map(|n| {
                scope.spawn(move || {
                    db.write(move |conn| {
                        add(conn, 0, n, THIRD)?;
                        Ok(std::thread::current().id())
                    })
                })
            })
            .collect();
        while db.waiting() < 20 {
            std::thread::yield_now();
        }
        go.send(()).unwrap();
        let mut savers: Vec<_> = waiting
            .into_iter()
            .map(|t| t.join().unwrap().unwrap())
            .collect();
        // A thread saves one group at most, so one thread means one group.
        savers.dedup();
        assert_eq!(savers.len(), 1);
    });
}

#[test]
fn a_refusal_takes_nothing_else_down() {
    let folder = tempfile::tempdir().unwrap();
    let db = open(folder.path(), THIRD).unwrap();
    db.write(|conn| add(conn, 0, 0, THIRD)).unwrap();
    let refused = db.write(|conn| {
        add(conn, 0, 1, THIRD)?;
        Err::<(), _>(Error::Interrupted)
    });
    assert_eq!(refused, Err(Error::Interrupted));
    db.write(|conn| add(conn, 0, 2, THIRD)).unwrap();
    let found: Vec<i64> = db
        .read(|conn| {
            let mut found = conn.prepare("SELECT DISTINCT n FROM halves ORDER BY n")?;
            let found = found.query_map([], |r| r.get(0))?;
            Ok(found.collect::<rusqlite::Result<_>>()?)
        })
        .unwrap();
    assert_eq!(found, [0, 2]);
}

#[test]
fn a_panic_does_not_stop_the_next_write() {
    let folder = tempfile::tempdir().unwrap();
    let db = open(folder.path(), THIRD).unwrap();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        db.write(|conn| -> Result<()> {
            add(conn, 0, 1, THIRD)?;
            std::panic::resume_unwind(Box::new("a bug"))
        })
    }));
    assert!(panicked.is_err());
    db.write(|conn| add(conn, 0, 2, THIRD)).unwrap();
    let found: i64 = db
        .read(|conn| Ok(conn.query_row("SELECT min(n) FROM halves", [], |r| r.get(0))?))
        .unwrap();
    assert_eq!(found, 2);
}

#[test]
fn a_file_from_a_newer_version_is_left_alone() {
    let home = tempfile::tempdir().unwrap();
    // Once closed properly, and once with changes still in the log.
    let (closed, killed) = (home.path().join("closed"), home.path().join("killed"));
    std::fs::create_dir_all(&closed).unwrap();
    std::fs::create_dir_all(&killed).unwrap();
    finish(start("db", &closed, &[]));
    die_at("a write is on disk#8", "db", &killed, &[]);
    for folder in [&closed, &killed] {
        let read = |name: &str| std::fs::read(folder.join(name)).unwrap_or_default();
        let before = [read("one.db"), read("one.db-wal")];
        assert_eq!(before[1].is_empty(), folder == &closed);
        let refused = open(folder, FIRST).err();
        assert!(
            matches!(&refused, Some(Error::Newer { version: 3, known: 1, file }) if file.ends_with("one.db")),
            "{refused:?}"
        );
        assert!(before == [read("one.db"), read("one.db-wal")]);
        assert_eq!(look(folder), Vec::<String>::new());
    }
}

#[test]
fn what_is_not_there_or_not_ours_gives_a_clear_error() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("one.db");
    let missing = Db::open(&path, FIRST, IfMissing::Fail, 1, Flush::Always).err();
    assert!(
        matches!(missing, Some(Error::Missing { .. })),
        "{missing:?}"
    );
    assert!(!path.exists());
    std::fs::write(&path, "A letter to a friend. ".repeat(100)).unwrap();
    let damaged = Db::open(&path, FIRST, IfMissing::Make, 1, Flush::Always).err();
    assert!(
        matches!(damaged, Some(Error::Damaged { .. })),
        "{damaged:?}"
    );
}

#[test]
fn every_connection_asks_for_a_full_flush() {
    let folder = tempfile::tempdir().unwrap();
    let db = open(folder.path(), THIRD).unwrap();
    db.write(|conn| add(conn, 0, 1, THIRD)).unwrap();
    db.read(|_| Ok(())).unwrap();
    let writer_and_reader = settings::all_safe(folder.path());
    assert_eq!(writer_and_reader.len(), 2, "{writer_and_reader:?}");
}

#[test]
fn the_folder_is_flushed_before_the_first_write() {
    let folder = tempfile::tempdir().unwrap();
    let places = places("db", folder.path(), &[]);
    let mut flushed = false;
    for place in places {
        match place.split('#').next().unwrap() {
            "a file is open" => flushed = false,
            "flush the folder of a file" => flushed = true,
            "flush a write" => assert!(flushed, "at {place}"),
            _ => {}
        }
    }
    assert!(flushed);
}
