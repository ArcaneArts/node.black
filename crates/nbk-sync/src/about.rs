//! The one row about the device itself.

use crate::Result;
use crate::db::{Tx, one, run};
use nbk_core::Me;
use nbk_driver::{Kind, Manifest};
use rusqlite::Connection;

fn field<T: rusqlite::types::FromSql>(conn: &Connection, name: &str) -> Result<Option<T>> {
    let sql = format!("SELECT {name} FROM about");
    Ok(one(conn, &sql, &[], |r| Ok(r.get::<_, Option<T>>(0)?))?.flatten())
}

/// The number of the last change of the server that is in here.
pub(crate) fn last(conn: &Connection) -> Result<Option<i64>> {
    field(conn, "last")
}

pub(crate) fn set_last(tx: &Tx<'_>, last: i64) -> Result<()> {
    run(
        tx,
        "UPDATE about SET last = max(ifnull(last, 0), ?1)",
        &[&last],
    )?;
    Ok(())
}

/// Whether to look at everything again.
pub(crate) fn again(conn: &Connection) -> Result<bool> {
    Ok(field(conn, "again")?.unwrap_or_default())
}

pub(crate) fn set_again(tx: &Tx<'_>, again: bool) -> Result<()> {
    run(tx, "UPDATE about SET again = ?1", &[&again])?;
    Ok(())
}

pub(crate) fn paused(conn: &Connection) -> Result<bool> {
    Ok(field(conn, "paused")?.unwrap_or_default())
}

pub(crate) fn set_paused(tx: &Tx<'_>, paused: bool) -> Result<()> {
    run(tx, "UPDATE about SET paused = ?1", &[&paused])?;
    Ok(())
}

/// Whether somebody is signed in here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Out {
    /// Yes, as far as we know.
    #[default]
    No,
    /// The key does not work any more. Everything is still here.
    SignedOut,
    /// Somebody cut us off, so only what was never sent is still here.
    CutOff,
}

pub(crate) fn out(conn: &Connection) -> Result<Out> {
    Ok(match field(conn, "out")? {
        None | Some(0) => Out::No,
        Some(1) => Out::SignedOut,
        Some(_) => Out::CutOff,
    })
}

pub(crate) fn set_out(tx: &Tx<'_>, out: Out) -> Result<()> {
    run(tx, "UPDATE about SET out = ?1", &[&(out as i64)])?;
    Ok(())
}

/// Forgets how far we are, so that everything is looked at from the start.
pub(crate) fn start_over(tx: &Tx<'_>) -> Result<()> {
    run(tx, "UPDATE about SET last = NULL, again = 1", &[])?;
    Ok(())
}

/// Who we are.
pub(crate) fn me(conn: &Connection) -> Result<Option<Me>> {
    let text: Option<String> = field(conn, "me")?;
    Ok(text.map(|text| serde_json::from_str(&text)).transpose()?)
}

pub(crate) fn set_me(tx: &Tx<'_>, me: &Me) -> Result<()> {
    let text = serde_json::to_string(me)?;
    run(tx, "UPDATE about SET me = ?1", &[&text])?;
    Ok(())
}

/// Every kind of node there is, by driver.
pub(crate) fn kinds(conn: &Connection) -> Result<Vec<Manifest>> {
    let text: Option<String> = field(conn, "kinds")?;
    let kinds = text.map(|text| serde_json::from_str(&text)).transpose()?;
    Ok(kinds.unwrap_or_default())
}

pub(crate) fn set_kinds(tx: &Tx<'_>, kinds: &[Manifest]) -> Result<()> {
    let text = serde_json::to_string(kinds)?;
    run(tx, "UPDATE about SET kinds = ?1", &[&text])?;
    let kinds = kinds.iter().flat_map(|driver| &driver.kinds);
    kinds
        .into_iter()
        .try_for_each(|kind| crate::query::make_fast(tx, kind))
}

/// One kind of node, as its driver describes it.
pub(crate) fn kind(conn: &Connection, id: &str) -> Result<Option<Kind>> {
    let all = kinds(conn)?;
    Ok(all.iter().find_map(|driver| driver.kind(id)).cloned())
}
