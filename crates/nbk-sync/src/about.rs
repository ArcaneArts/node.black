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

/// What stands for that change.
pub(crate) fn mark(conn: &Connection) -> Result<Option<String>> {
    field(conn, "mark")
}

pub(crate) fn set_last(tx: &Tx<'_>, last: i64, mark: &str) -> Result<()> {
    let sql = "UPDATE about SET mark = iif(?1 >= ifnull(last, 0), ?2, mark),
                 last = max(ifnull(last, 0), ?1)";
    run(tx, sql, &[&last, &mark])?;
    Ok(())
}

/// The numbers of the server mean something else from here on.
pub(crate) fn set_past(tx: &Tx<'_>, last: i64, mark: &str) -> Result<()> {
    run(tx, "UPDATE about SET last = ?1, mark = ?2", &[&last, &mark])?;
    Ok(())
}

/// After this change somebody else may have lost access to something here.
pub(crate) fn set_closed(tx: &Tx<'_>, number: i64, mark: &str) -> Result<()> {
    let sql = "UPDATE about SET closed = ?1, closed_mark = ?2";
    run(tx, sql, &[&number, &mark])?;
    Ok(())
}

/// See [`set_closed`].
pub(crate) fn closed(conn: &Connection) -> Result<Option<(i64, String)>> {
    let number = field(conn, "closed")?;
    Ok(number.zip(field(conn, "closed_mark")?))
}

/// Whether what is from before the server was put back has to stay here, until
/// somebody looked at who can open what.
pub(crate) fn held(conn: &Connection) -> Result<bool> {
    Ok(field::<bool>(conn, "held")? == Some(true))
}

pub(crate) fn set_held(tx: &Tx<'_>, held: bool) -> Result<()> {
    run(tx, "UPDATE about SET held = ?1", &[&held])?;
    Ok(())
}

/// The number of the last thing that happened on this device.
pub(crate) fn tick(conn: &Connection) -> Result<i64> {
    Ok(field(conn, "tick")?.unwrap_or_default())
}

/// What the server called its last start.
pub(crate) fn started(conn: &Connection) -> Result<Option<String>> {
    field(conn, "started")
}

pub(crate) fn set_started(tx: &Tx<'_>, started: &str) -> Result<()> {
    run(tx, "UPDATE about SET started = ?1", &[&started])?;
    Ok(())
}

/// Everything the server told us up to a tick is in `last` now.
pub(crate) fn set_sure(tx: &Tx<'_>, tick: i64) -> Result<()> {
    run(tx, "UPDATE about SET sure = ?1", &[&tick])?;
    Ok(())
}

/// The server confirmed a change of ours just now, or said that something is closed to us or
/// in the trash. If it is put back to before that, no list of changes says so.
pub(crate) fn set_sent(tx: &Tx<'_>) -> Result<()> {
    let tick = tx.tick()?;
    run(tx, "UPDATE about SET sent = ?1", &[&tick])?;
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
    Resting,
    /// Somebody cut us off, so only what was never sent is still here.
    Cut,
}

pub(crate) fn out(conn: &Connection) -> Result<Out> {
    Ok(match field(conn, "out")? {
        None | Some(0) => Out::No,
        Some(1) => Out::Resting,
        Some(_) => Out::Cut,
    })
}

pub(crate) fn set_out(tx: &Tx<'_>, out: Out) -> Result<()> {
    run(tx, "UPDATE about SET out = ?1", &[&(out as i64)])?;
    Ok(())
}

/// Forgets how far we are, so that everything is looked at from the start. Not who may
/// have lost access, because the server can be another one by the time we are back.
pub(crate) fn start_over(tx: &Tx<'_>) -> Result<()> {
    let sql = "UPDATE about SET last = NULL, mark = NULL, started = NULL, again = 1";
    run(tx, sql, &[])?;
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
