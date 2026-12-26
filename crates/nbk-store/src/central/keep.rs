//! What the core keeps that is in no node, such as invitations and keys.

use super::common::{read_json, write_json};
use super::node::exists;
use crate::types::{By, Keep, Kept};
use crate::{Error, Result};
use nbk_driver::{JobAsk, json};
use rusqlite::{Connection, OptionalExtension, Row, params};

pub(crate) fn keep(conn: &Connection, all: &[Keep]) -> Result<()> {
    for it in all {
        let Some(value) = &it.value else {
            let sql = "DELETE FROM kept WHERE kind = ?1 AND key = ?2";
            conn.prepare_cached(sql)?.execute([&it.kind, &it.key])?;
            continue;
        };
        if let Some(owner) = &it.owner
            && !exists(conn, owner)?
        {
            return Err(Error::not_found(format!("node {owner}")));
        }
        let sql = "INSERT INTO kept VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO UPDATE SET
                   owner = excluded.owner, value = excluded.value";
        conn.prepare_cached(sql)?.execute(params![
            it.kind,
            it.key,
            it.owner,
            write_json(value)?
        ])?;
    }
    Ok(())
}

/// Keeps what is to be run on a computer, until somebody takes it from here. See
/// [`JOBS`](crate::JOBS).
pub(super) fn ask_for_jobs(conn: &Connection, node: &str, by: &By, jobs: &[JobAsk]) -> Result<()> {
    for job in jobs {
        let sql = "INSERT INTO kept VALUES (?1, ?2, NULL, ?3) ON CONFLICT DO NOTHING";
        let value = write_json(&json!({ "node": node, "by": by, "way": by.way, "job": job }))?;
        conn.prepare_cached(sql)?
            .execute([crate::JOBS, &job.id, &value])?;
    }
    Ok(())
}

fn read(r: &Row<'_>) -> Result<Kept> {
    Ok(Kept {
        key: r.get(0)?,
        owner: r.get(1)?,
        value: read_json(&r.get::<_, String>(2)?)?,
    })
}

pub(crate) fn kept(conn: &Connection, kind: &str, key: &str) -> Result<Option<Kept>> {
    let sql = "SELECT key, owner, value FROM kept WHERE kind = ?1 AND key = ?2";
    let mut find = conn.prepare_cached(sql)?;
    let found = find.query_row([kind, key], |r| Ok(read(r))).optional()?;
    found.transpose()
}

pub(crate) fn kept_by(conn: &Connection, kind: &str, owner: Option<&str>) -> Result<Vec<Kept>> {
    let sql = "SELECT key, owner, value FROM kept WHERE kind = ?1 AND owner IS ?2 ORDER BY key";
    let mut find = conn.prepare_cached(sql)?;
    let mut found = find.query(params![kind, owner])?;
    let mut out = Vec::new();
    while let Some(r) = found.next()? {
        out.push(read(r)?);
    }
    Ok(out)
}

/// How it is written down that records have something sealed in them.
const SEALED: (&str, &str) = ("sealed", "records");

/// Whether anything was ever sealed with the key. Then a missing one is a loss,
/// and a new one must not hide that.
pub(crate) fn has_sealed(conn: &Connection) -> Result<bool> {
    let secrets = conn.prepare("SELECT 1 FROM secrets")?.exists([])?;
    Ok(secrets || has_sealed_records(conn)?)
}

pub(crate) fn has_sealed_records(conn: &Connection) -> Result<bool> {
    Ok(kept(conn, SEALED.0, SEALED.1)?.is_some())
}

pub(crate) fn note_sealed(conn: &Connection) -> Result<()> {
    let note = Keep {
        kind: SEALED.0.into(),
        key: SEALED.1.into(),
        owner: None,
        value: Some(true.into()),
    };
    keep(conn, &[note])
}
