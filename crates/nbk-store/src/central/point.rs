//! What points at what.

use super::node::exists;
use crate::note::Points;
use crate::types::Pointer;
use crate::{Error, Result};
use nbk_core::Ref;
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

/// Where a pointer was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    /// In a field that holds a node. The store sees those itself.
    Field,
    /// In text. The core looks for those.
    Text,
    /// The node is a link.
    Link,
}

impl Found {
    fn name(self) -> &'static str {
        match self {
            Self::Field => "field",
            Self::Text => "text",
            Self::Link => "link",
        }
    }
}

/// Replaces where something points, as far as it was found this way. What is
/// not a ref to a node points nowhere, and is left out.
pub(crate) fn point(conn: &Connection, source: &str, found: Found, to: &[String]) -> Result<()> {
    let not_a_ref = || Error::refused(format!("{source} is not a ref"));
    let from: Ref = source.parse().map_err(|_| not_a_ref())?;
    let node = from.node.as_str();
    if !exists(conn, node)? {
        return Err(Error::not_found(format!("node {node}")));
    }
    let sql = "DELETE FROM points WHERE node = ?1 AND source = ?2 AND found = ?3";
    conn.prepare_cached(sql)?
        .execute([node, source, found.name()])?;
    let sql = "INSERT INTO points VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING";
    let mut add = conn.prepare_cached(sql)?;
    for target in to {
        if let Ok(leads) = target.parse::<Ref>() {
            add.execute([node, source, found.name(), target, leads.node.as_str()])?;
        }
    }
    Ok(())
}

/// Whether something points at these already, and at nothing else.
pub(crate) fn points_there(
    conn: &Connection,
    source: &str,
    found: Found,
    to: &[String],
) -> Result<bool> {
    let Ok(from) = source.parse::<Ref>() else {
        return Ok(false);
    };
    let sql = "SELECT target FROM points WHERE node = ?1 AND source = ?2 AND found = ?3";
    let mut find = conn.prepare_cached(sql)?;
    let known = find.query_map([from.node.as_str(), source, found.name()], |r| r.get(0))?;
    let known = known.collect::<rusqlite::Result<BTreeSet<String>>>()?;
    let refs = to.iter().filter(|to| to.parse::<Ref>().is_ok());
    let same = refs.collect::<BTreeSet<_>>().iter().copied().eq(&known);
    Ok(same && exists(conn, from.node.as_str())?)
}

/// What a note says about the records it is about. A note is about something that
/// was saved already, so nothing in it may be refused here: the node would be
/// stuck on it.
pub(super) fn note_points(conn: &Connection, node: &str, all: &[Points]) -> Result<()> {
    for points in all {
        match &points.to {
            Some(to) => match point(conn, &points.source, Found::Field, to) {
                Err(e) if e.is_refusal() => {}
                pointed => pointed?,
            },
            // The record is gone, and with it what was found in its text.
            None => {
                let sql = "DELETE FROM points WHERE node = ?1 AND source = ?2";
                conn.prepare_cached(sql)?.execute([node, &points.source])?;
            }
        }
    }
    Ok(())
}

/// Everything that points at a node or something in it.
pub(crate) fn pointing_at(
    conn: &Connection,
    node: &str,
    after: Option<&Pointer>,
    limit: usize,
) -> Result<Vec<Pointer>> {
    let sql = "SELECT DISTINCT source, target FROM points
               WHERE leads = ?1 AND (source, target) > (?2, ?3)
               ORDER BY source, target LIMIT ?4";
    let (source, target) = after.map_or(("", ""), |p| (&p.from, &p.to));
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_map(params![node, source, target, limit], |r| {
        let (from, to) = (r.get(0)?, r.get(1)?);
        Ok(Pointer { from, to })
    })?;
    Ok(found.collect::<rusqlite::Result<_>>()?)
}
