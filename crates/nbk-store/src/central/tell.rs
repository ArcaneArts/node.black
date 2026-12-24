//! What people are told, and when runners are asked to run.

use super::common::{read_json, write_json};
use crate::note::Wakes;
use crate::types::{By, Due, Notice, Tell, Which};
use crate::{Error, Result};
use nbk_driver::{Outcome, Time};
use rusqlite::{Connection, OptionalExtension, params};

/// A driver says who to tell in words that only the core can turn into people.
pub(crate) fn nobody_is_forgotten(outcome: &Outcome) -> Result<()> {
    match outcome.notices.first() {
        Some(notice) => Err(Error::refused(format!(
            "nobody said who gets the notice {}",
            notice.id
        ))),
        None => Ok(()),
    }
}

/// Keeps what people are told until they have seen it.
pub(crate) fn tell(conn: &Connection, node: &str, by: &By, all: &[Tell]) -> Result<()> {
    let sql = "DELETE FROM notices WHERE seen IS NULL AND user = ?1 AND node = ?2 AND grouped = ?3
               RETURNING times";
    let mut find = conn.prepare_cached(sql)?;
    let sql = "INSERT INTO notices (user, node, grouped, times, value, because)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6)";
    let mut add = conn.prepare_cached(sql)?;
    for tell in all {
        let before = find
            .query_row(params![tell.user, node, tell.group], |r| r.get::<_, i64>(0))
            .optional()?;
        // With a new number, so it is at the top of the list again.
        add.execute(params![
            tell.user,
            node,
            tell.group,
            before.unwrap_or(0) + 1,
            write_json(&tell.value)?,
            write_json(by)?
        ])?;
    }
    Ok(())
}

/// What a user was told, newest first.
pub(crate) fn notices(
    conn: &Connection,
    user: &str,
    unseen: bool,
    before: Option<i64>,
    limit: usize,
) -> Result<Vec<Notice>> {
    let only = if unseen { "AND seen IS NULL" } else { "" };
    let sql = format!(
        "SELECT number, node, grouped, times, value, because, seen FROM notices
         WHERE user = ?1 AND number < ?2 {only} ORDER BY number DESC LIMIT ?3"
    );
    let mut find = conn.prepare_cached(&sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut found = find.query(params![user, before.unwrap_or(i64::MAX), limit])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        out.push(Notice {
            number: r.get(0)?,
            node: r.get(1)?,
            group: r.get(2)?,
            times: r.get::<_, i64>(3)? as u64,
            value: read_json(&r.get::<_, String>(4)?)?,
            by: read_json(&r.get::<_, String>(5)?)?,
            seen: r.get(6)?,
        });
    }
    Ok(out)
}

/// How many notices a user has not seen.
pub(crate) fn count_unseen(conn: &Connection, user: &str) -> Result<u64> {
    let sql = "SELECT count(*) FROM notices WHERE user = ?1 AND seen IS NULL";
    let count: i64 = conn.prepare_cached(sql)?.query_row([user], |r| r.get(0))?;
    Ok(count as u64)
}

/// Remembers what a user has seen. The first time counts.
pub(crate) fn see(conn: &Connection, user: &str, which: &Which, at: Time) -> Result<()> {
    let start = "UPDATE notices SET seen = ?2 WHERE user = ?1 AND seen IS NULL";
    match which {
        Which::All => drop(conn.prepare_cached(start)?.execute(params![user, at])?),
        Which::Node(node) => {
            let mut see = conn.prepare_cached(&format!("{start} AND node = ?3"))?;
            see.execute(params![user, at, node])?;
        }
        Which::These(numbers) => {
            let mut see = conn.prepare_cached(&format!("{start} AND number = ?3"))?;
            for number in numbers {
                see.execute(params![user, at, number])?;
            }
        }
    }
    Ok(())
}

/// Forgets everything about a node that is gone, and what it was told if it was
/// a user.
pub(super) fn forget(conn: &Connection, node: &str) -> Result<()> {
    for sql in [
        "DELETE FROM notices WHERE node = ?1",
        "DELETE FROM notices WHERE user = ?1",
        "DELETE FROM wakes WHERE node = ?1",
    ] {
        conn.prepare_cached(sql)?.execute([node])?;
    }
    Ok(())
}

/// Uses up the wake that a run was for, and adds what is asked for now.
///
/// Wakes are told apart by number and not by time. So one that is asked for
/// while the runner is working is kept, even if the clock was set back.
pub(super) fn wake(conn: &Connection, node: &str, at: Time, wakes: &Wakes) -> Result<()> {
    if let Some((runner, number)) = &wakes.ran {
        let sql = "DELETE FROM wakes WHERE node = ?1 AND runner = ?2 AND number <= ?3";
        conn.prepare_cached(sql)?
            .execute(params![node, runner, number])?;
    }
    for wake in &wakes.asked {
        // Whoever will run sooner asks again if there is more to do. That is
        // not so for one that is due by now, because it may be running already.
        let sql = "SELECT 1 FROM wakes WHERE node = ?1 AND runner = ?2 AND at > ?3 AND at <= ?4";
        let sooner = conn
            .prepare_cached(sql)?
            .exists(params![node, wake.runner, at, wake.at])?;
        if !sooner {
            // This one takes the place of any that would run later.
            let sql = "DELETE FROM wakes WHERE node = ?1 AND runner = ?2 AND at > max(?3, ?4)";
            conn.prepare_cached(sql)?
                .execute(params![node, wake.runner, at, wake.at])?;
            let sql = "INSERT INTO wakes (node, runner, at) VALUES (?1, ?2, ?3)";
            conn.prepare_cached(sql)?
                .execute(params![node, wake.runner, wake.at])?;
        }
    }
    Ok(())
}

/// Runners that were asked to run by this time, longest waiting first. One run
/// is enough for everything a runner was asked for by then.
pub(crate) fn due(conn: &Connection, by: Time, limit: usize) -> Result<Vec<Due>> {
    let sql = "SELECT node, runner, min(at), max(number) FROM wakes WHERE at <= ?1
               GROUP BY node, runner ORDER BY min(at), max(number) LIMIT ?2";
    let mut find = conn.prepare_cached(sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let found = find.query_map([by, limit], |r| {
        Ok(Due {
            node: r.get(0)?,
            runner: r.get(1)?,
            at: r.get(2)?,
            number: r.get(3)?,
        })
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}

/// The next time any runner was asked to run.
pub(crate) fn next_wake(conn: &Connection) -> Result<Option<Time>> {
    let found = conn.query_row("SELECT min(at) FROM wakes", [], |r| r.get(0));
    Ok(found.optional()?.flatten())
}
