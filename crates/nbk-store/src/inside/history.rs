//! What happened to records.

use super::revision;
use crate::central::read_json;
use crate::types::{By, Did, Rev, Seen, Was};
use crate::{Error, Result};
use nbk_driver::Moved;
use rusqlite::{Connection, Row, params};

const CHANGES: &str = "SELECT rev, did, before, at, user, through, really, kind, id
                       FROM changes JOIN saves USING (rev)";

pub(super) fn did_name(did: Did) -> &'static str {
    match did {
        Did::Added => "added",
        Did::Changed => "changed",
        Did::Removed => "removed",
    }
}

fn read(r: &Row<'_>) -> Result<Was> {
    let did = match r.get::<_, String>(1)?.as_str() {
        "added" => Did::Added,
        "changed" => Did::Changed,
        "removed" => Did::Removed,
        other => {
            let (file, why) = (String::new(), format!("a change says {other}"));
            return Err(Error::Damaged { file, why });
        }
    };
    Ok(Was {
        rev: r.get(0)?,
        by: By {
            at: r.get(3)?,
            user: r.get(4)?,
            through: r.get(5)?,
            really: r.get(6)?,
            request: None,
            way: None,
        },
        did,
        before: read_json(&r.get::<_, String>(2)?)?,
    })
}

/// Everything that happened to one record, newest first.
pub(super) fn history(conn: &Connection, kind: &str, id: &str) -> Result<Vec<Was>> {
    let sql = format!("{CHANGES} WHERE kind = ?1 AND id = ?2 ORDER BY rev DESC");
    let mut find = conn.prepare_cached(&sql)?;
    let mut found = find.query([kind, id])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        out.push(read(r)?);
    }
    Ok(out)
}

/// Everything that one revision did, as the kind and ID of each record and what
/// happened to it.
pub(super) fn changed_in(conn: &Connection, rev: Rev) -> Result<Vec<(String, String, Was)>> {
    let sql = format!("{CHANGES} WHERE rev = ?1 ORDER BY kind, id");
    let mut find = conn.prepare_cached(&sql)?;
    let mut found = find.query([rev])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        out.push((r.get(7)?, r.get(8)?, read(r)?));
    }
    Ok(out)
}

/// Records of one type that changed since a revision: each one once, with its
/// last change, the earliest first.
///
/// Never ends in the middle of a revision, so the next question can start after
/// the last one in the answer. That can make it longer than `limit`.
pub(super) fn changed(
    conn: &Connection,
    kind: &str,
    after: Rev,
    limit: usize,
) -> Result<Seen<Vec<Moved>>> {
    let sql = "SELECT id, rev, did FROM changes AS this
               WHERE kind = ?1 AND rev > ?2 AND NOT EXISTS (
                 SELECT 1 FROM changes AS later
                 WHERE later.kind = ?1 AND later.id = this.id AND later.rev > this.rev)
               ORDER BY rev, id";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query(params![kind, after])?;
    let mut it: Vec<Moved> = Vec::new();
    while let Some(r) = found.next()? {
        let rev = r.get(1)?;
        if it.len() >= limit && it.last().is_none_or(|last| last.rev != rev) {
            break;
        }
        it.push(Moved {
            id: r.get(0)?,
            rev,
            removed: r.get::<_, String>(2)? == did_name(Did::Removed),
        });
    }
    let rev = revision(conn)?;
    Ok(Seen { rev, it })
}
