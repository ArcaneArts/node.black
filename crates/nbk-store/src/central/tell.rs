//! What people are told, and when runners are asked to run.

use super::common::{read_json, write_json};
use super::save::named;
use crate::note::Wakes;
use crate::types::{By, Due, Notice, Tell, Which};
use crate::{Error, Hash, Held, Result};
use nbk_driver::{Blob, Outcome, Time};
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

/// Checks that the blobs of notices are there, and will be. `has` says whether
/// this node has a blob.
pub(crate) fn blobs_are_known(
    tell: &[Tell],
    held: &[Held],
    has: impl Fn(Hash) -> Result<bool>,
) -> Result<()> {
    for blob in tell.iter().filter_map(|tell| tell.blob.as_ref()) {
        let hash = named(&blob.id)?;
        let comes_along = held.iter().any(|held| held.hash() == hash);
        if !comes_along && !has(hash)? {
            let hash = hash.to_string();
            return Err(Error::NoBlob { hash });
        }
    }
    Ok(())
}

/// Keeps what people are told until they have seen it.
pub(crate) fn tell(conn: &Connection, node: &str, by: &By, all: &[Tell]) -> Result<()> {
    let sql = "DELETE FROM notices WHERE seen IS NULL AND user = ?1 AND node = ?2 AND grouped = ?3
               RETURNING times";
    let mut find = conn.prepare_cached(sql)?;
    let sql = "INSERT INTO notices (user, node, grouped, times, value, because, blob, bytes)
               VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";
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
            write_json(by)?,
            tell.blob.as_ref().map(|b| named(&b.id)).transpose()?,
            tell.blob.as_ref().map(|b| b.bytes as i64)
        ])?;
    }
    Ok(())
}

/// What a user was told, newest first.
pub(crate) fn notices(
    conn: &Connection,
    user: &str,
    unseen: bool,
    kinds: Option<&[String]>,
    before: Option<i64>,
    limit: usize,
) -> Result<Vec<Notice>> {
    let only = if unseen { "AND seen IS NULL" } else { "" };
    let sql = format!(
        "SELECT number, node, grouped, times, value, because, seen, blob, bytes FROM notices
         WHERE user = ?1 AND number < ?2 {only}
           AND (?4 IS NULL OR EXISTS (SELECT 1 FROM nodes WHERE nodes.id = notices.node
                AND nodes.kind IN (SELECT value FROM json_each(?4))))
         ORDER BY number DESC LIMIT ?3"
    );
    let kinds = kinds.map(|kinds| write_json(&kinds)).transpose()?;
    let mut find = conn.prepare_cached(&sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut found = find.query(params![user, before.unwrap_or(i64::MAX), limit, kinds])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        let blob: Option<Hash> = r.get(7)?;
        let bytes: Option<i64> = r.get(8)?;
        out.push(Notice {
            blob: blob.zip(bytes).map(|(hash, bytes)| Blob {
                id: hash.to_string(),
                bytes: bytes as u64,
            }),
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

/// Forgets when to run something in a node that is gone, and what it was told if
/// it was a user. What others were told about it stays, because that may be all
/// they have, such as that something was called off.
pub(super) fn forget(conn: &Connection, node: &str) -> Result<()> {
    for sql in [
        "DELETE FROM notices WHERE user = ?1",
        "DELETE FROM wakes WHERE node = ?1",
        "DELETE FROM wakes WHERE user = ?1",
    ] {
        conn.prepare_cached(sql)?.execute([node])?;
    }
    Ok(())
}

/// Uses up the wake that a run was for, and adds what is asked for now.
///
/// Wakes are told apart by number and not by time. So one that is asked for
/// while the runner is working is kept, whatever the clock says.
pub(super) fn wake(conn: &Connection, node: &str, by: &By, wakes: &Wakes) -> Result<()> {
    if let Some((runner, number)) = &wakes.ran {
        // Of the same person, or of the node. If that wake is gone already,
        // nothing else may go in its place.
        let sql = "SELECT user, through FROM wakes WHERE number = ?1 AND node = ?2 AND runner = ?3";
        let whose: Option<(Option<String>, Option<String>)> = conn
            .prepare_cached(sql)?
            .query_row(params![number, node, runner], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        if let Some((user, through)) = whose {
            let sql = "DELETE FROM wakes WHERE node = ?1 AND runner = ?2 AND user IS ?3
                       AND through IS ?4 AND number <= ?5";
            conn.prepare_cached(sql)?
                .execute(params![node, runner, user, through, number])?;
        }
    }
    for wake in &wakes.asked {
        // Whoever will run sooner sees what is saved here, and asks again if
        // there is more to do. That is not so once a runner may have been
        // started for it, because that one may have looked already.
        let user = by.user.as_ref().filter(|_| wake.mine);
        let through = wakes.way.as_ref().or(by.through.as_ref());
        let through = through.filter(|_| wake.mine);
        let whose = "node = ?1 AND runner = ?2 AND user IS ?3 AND through IS ?4 AND handed = 0";
        let its = params![node, wake.runner, user, through, wake.at];
        let sql = format!("SELECT 1 FROM wakes WHERE {whose} AND at <= ?5");
        let sooner = conn.prepare_cached(&sql)?.exists(its)?;
        if !sooner {
            // This one takes the place of any that would run later.
            let sql = format!("DELETE FROM wakes WHERE {whose} AND at > ?5");
            conn.prepare_cached(&sql)?.execute(its)?;
            let sql = "INSERT INTO wakes (node, runner, user, through, at)
                       VALUES (?1, ?2, ?3, ?4, ?5)";
            conn.prepare_cached(sql)?.execute(its)?;
        }
    }
    Ok(())
}

/// Runners that were asked to run by this time, longest waiting first. One run
/// is enough for everything a runner was asked for by then.
///
/// Remembers that they were handed out, in the same write that finds them. So
/// whatever is saved is either there when the runner looks, or knows that the
/// runner may not have seen it.
pub(crate) fn due(conn: &Connection, by: Time, limit: usize) -> Result<Vec<Due>> {
    let sql = "SELECT node, runner, min(at), max(number), user, through FROM wakes WHERE at <= ?1
               GROUP BY node, runner, user, through ORDER BY min(at), max(number) LIMIT ?2";
    let mut find = conn.prepare_cached(sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let found = find.query_map([by, limit], |r| {
        Ok(Due {
            node: r.get(0)?,
            runner: r.get(1)?,
            at: r.get(2)?,
            number: r.get(3)?,
            user: r.get(4)?,
            through: r.get(5)?,
        })
    })?;
    let due = found.collect::<rusqlite::Result<Vec<Due>>>()?;
    let sql = "UPDATE wakes SET handed = 1 WHERE node = ?1 AND runner = ?2 AND user IS ?3
                 AND through IS ?4 AND number <= ?5 AND handed = 0";
    let mut hand = conn.prepare_cached(sql)?;
    for due in &due {
        let Due { node, runner, .. } = due;
        hand.execute(params![node, runner, due.user, due.through, due.number])?;
    }
    Ok(due)
}

/// The next time any runner was asked to run.
pub(crate) fn next_wake(conn: &Connection) -> Result<Option<Time>> {
    let found = conn.query_row("SELECT min(at) FROM wakes", [], |r| r.get(0));
    Ok(found.optional()?.flatten())
}
