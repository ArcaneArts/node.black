//! What happened to records.

use crate::central::read_json;
use crate::types::{By, Did, Rev, Was};
use crate::{Error, Result};
use rusqlite::{Connection, Row};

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
