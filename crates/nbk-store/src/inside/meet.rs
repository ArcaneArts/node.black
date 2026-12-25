//! What to do when this file and the central database do not know the same,
//! because an older copy of one of them was put back.

use super::{about, read};
use crate::central::{Heard, read_json};
use crate::note::{Note, Wakes};
use crate::types::{By, Rev};
use crate::{Hash, Result};
use nbk_driver::Undo;
use rusqlite::{Connection, OptionalExtension};

/// This file is the older one. It counts on from where the other is, or its next
/// notes would look like repeats and be dropped, and nobody could change it
/// based on the revision they were shown.
///
/// Notes that were heard go now and not with the next save. Otherwise there
/// would be a gap after them, see [`untold`].
///
/// If it is at a later revision all the same, it is from another day. Then it
/// needs one more note, which [`untold`] makes, or the two would never agree.
pub(super) fn count_on(conn: &Connection, heard: Heard) -> Result<()> {
    let sql = "UPDATE about SET rev = max(rev, ?1), noted = max(noted, ?2 + (rev > ?1))";
    conn.execute(sql, [heard.inside, heard.told])?;
    conn.execute("DELETE FROM outbox WHERE number <= ?1", [heard.told])?;
    Ok(())
}

pub(super) fn blobs(conn: &Connection) -> Result<Vec<Hash>> {
    let mut find = conn.prepare("SELECT blob FROM blobs")?;
    let blobs = find.query_map([], |r| r.get(0))?;
    Ok(blobs.collect::<rusqlite::Result<_>>()?)
}

/// The central database may be the older one. Notes are thrown away once they
/// were heard, so then some are missing. In their place comes one that says
/// how things are now: the revision, what is in use, and every blob.
///
/// What was said in the missing notes themselves is gone: lines for the logs,
/// notices, and when a runner asked to run again.
pub(super) fn untold(conn: &Connection, heard: Heard) -> Result<Option<Note>> {
    let (rev, noted) = about(conn)?;
    // The waiting ones have no gaps and end with the last note there was,
    // because they are only ever thrown away from the front.
    let sql = "SELECT number, note FROM outbox WHERE number > ?1 ORDER BY number LIMIT 1";
    let first = conn
        .query_row(sql, [heard.told], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .optional()?;
    let (number, after): (i64, Rev) = match first {
        Some((number, note)) => (number - 1, read_json::<Note>(&note)?.before),
        None => (noted, rev),
    };
    if number <= heard.told {
        return Ok(None);
    }
    let sql = "SELECT at, user, through, really FROM saves WHERE rev <= ?1
               ORDER BY rev DESC LIMIT 1";
    let by = conn.query_row(sql, [after], |r| {
        Ok(By {
            at: r.get(0)?,
            user: r.get(1)?,
            through: r.get(2)?,
            really: r.get(3)?,
            ..By::default()
        })
    });
    Ok(Some(Note {
        number,
        by: by.optional()?.unwrap_or_default(),
        request: None,
        only_for: None,
        // Several changes in one, and the driver knows of none of them.
        undo: Some(Undo::Never),
        needs: None,
        before: heard.inside,
        after,
        usage: read::usage(conn)?,
        blobs: blobs(conn)?,
        points: Vec::new(),
        memo: None,
        lines: Vec::new(),
        tell: Vec::new(),
        wakes: Wakes::default(),
        jobs: vec![],
    }))
}
