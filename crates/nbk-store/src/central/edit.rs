//! Changing a node's place, settings, access or account.

use super::common::{answer, first_answer, list, read_json, row, say, write_json};
use super::node::free;
use super::tell::tell;
use crate::seal::{Seal, Secret};
use crate::types::{Account, Edit, Saved, Share, To};
use crate::{Error, Result};
use nbk_driver::{Level, Value, json};
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) fn edit(conn: &Connection, edit: Edit, seal: &Seal) -> Result<Saved> {
    if let Some(before) = first_answer(conn, &edit.by)? {
        return Ok(before);
    }
    let (node, by) = (&edit.node, &edit.by);
    let current = row(conn, node)?.rev;
    if current != edit.base {
        let what = format!("node {node}");
        return Err(Error::Stale { what, current });
    }
    // Changing something into what it was already is not a change.
    let (what, was) = match edit.to {
        To::Place { parent, name } => ("place", place(conn, node, &parent, &name)?),
        To::Settings(new) => {
            let was = settings(conn, node, &new)?;
            let was = (was != new).then(|| json!({ "settings": was }));
            ("settings", was)
        }
        To::Share { user, share: new } => {
            let was = share(conn, node, &user, new)?;
            let was = (was != new).then(|| json!({ "user": user, "share": was }));
            ("share", was)
        }
        To::Account(new) => {
            let was = account(conn, node, new)?;
            ("account", (was != new).then(|| json!({ "account": was })))
        }
        To::Secret { name, secret: new } => {
            let had = secret(conn, node, &name, new.as_ref(), seal)?;
            // Not what it was. Only that there was one.
            let changed = had || new.is_some();
            let was = changed.then(|| json!({ "secret": name, "had": had }));
            ("secret", was)
        }
    };
    let mut rev = current;
    if let Some(was) = was {
        rev += 1;
        let sql = "UPDATE nodes SET rev = ?2, changed_at = ?3 WHERE id = ?1";
        conn.prepare_cached(sql)?
            .execute(params![node, rev, by.at])?;
        list(conn, node, by, what, (current, rev), &was)?;
    }
    say(conn, node, by, edit.said)?;
    tell(conn, node, by, &edit.tell)?;
    answer(conn, by, node, rev, Value::Null)
}

/// Moves a node. Returns where it was, if that is somewhere else.
fn place(conn: &Connection, node: &str, parent: &str, name: &str) -> Result<Option<Value>> {
    let sql = "SELECT parent, name FROM nodes WHERE id = ?1";
    let (old_parent, old_name): (Option<String>, String) =
        conn.query_row(sql, [node], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let Some(old_parent) = old_parent else {
        return Err(Error::refused("the top of the tree cannot be moved"));
    };
    if old_parent == parent && old_name == name {
        return Ok(None);
    }
    free(conn, parent, name)?;
    // In the same write as the move, so two moves cannot make a circle.
    let sql = "WITH RECURSIVE above (id) AS (
                 SELECT ?1 UNION SELECT parent FROM nodes JOIN above USING (id)
               ) SELECT 1 FROM above WHERE id = ?2";
    if conn.prepare_cached(sql)?.exists([parent, node])? {
        let why = format!("node {node} cannot be moved into itself");
        return Err(Error::refused(why));
    }
    let sql = "UPDATE nodes SET parent = ?2, name = ?3 WHERE id = ?1";
    conn.prepare_cached(sql)?.execute([node, parent, name])?;
    Ok(Some(json!({ "parent": old_parent, "name": old_name })))
}

fn settings(conn: &Connection, node: &str, new: &Value) -> Result<Value> {
    let was = super::settings(conn, node)?;
    let sql = "INSERT INTO settings VALUES (?1, ?2)
               ON CONFLICT DO UPDATE SET value = excluded.value";
    conn.prepare_cached(sql)?
        .execute(params![node, write_json(new)?])?;
    Ok(was)
}

fn share(conn: &Connection, node: &str, user: &str, new: Option<Share>) -> Result<Option<Share>> {
    let was = super::shares(conn, node)?.remove(user);
    match new {
        None => {
            let sql = "DELETE FROM access WHERE node = ?1 AND user = ?2";
            conn.prepare_cached(sql)?.execute([node, user])?;
        }
        Some(share) => {
            let sql = "SELECT 1 FROM users WHERE node = ?1";
            if !conn.prepare_cached(sql)?.exists([user])? {
                return Err(Error::not_found(format!("user {user}")));
            }
            let sql = "INSERT INTO access VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE SET
                       level = excluded.level, only_here = excluded.only_here,
                       until = excluded.until";
            let level = level_name(share.level);
            conn.prepare_cached(sql)?.execute(params![
                node,
                user,
                level,
                share.only_here,
                share.until
            ])?;
        }
    }
    Ok(was)
}

fn account(conn: &Connection, node: &str, new: Option<Account>) -> Result<Option<Account>> {
    let sql = "SELECT avatar, disabled FROM users WHERE node = ?1";
    let was = conn
        .query_row(sql, [node], super::read::account)
        .optional()?;
    match new {
        // What they were given stays, so taking this back gives it back too.
        None => {
            conn.execute("DELETE FROM users WHERE node = ?1", [node])?;
        }
        Some(account) => {
            let sql = "INSERT INTO users VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET
                       avatar = excluded.avatar, disabled = excluded.disabled";
            conn.execute(sql, params![node, account.avatar, account.disabled])?;
        }
    }
    Ok(was)
}

/// Keeps a secret, sealed, or forgets it. Returns whether there was one.
fn secret(
    conn: &Connection,
    node: &str,
    name: &str,
    new: Option<&Secret>,
    seal: &Seal,
) -> Result<bool> {
    let sql = "DELETE FROM secrets WHERE node = ?1 AND name = ?2";
    let had = conn.prepare_cached(sql)?.execute([node, name])? > 0;
    if let Some(new) = new {
        let others = had || conn.prepare("SELECT 1 FROM secrets")?.exists([])?;
        let sealed = seal.close(node, name, new, others)?;
        let sql = "INSERT INTO secrets VALUES (?1, ?2, ?3)";
        conn.prepare_cached(sql)?
            .execute(params![node, name, sealed])?;
    }
    Ok(had)
}

/// Levels are kept as the words people see.
fn level_name(level: Level) -> String {
    let name = serde_json::to_value(level).unwrap_or_default();
    name.as_str().unwrap_or_default().to_owned()
}

pub(super) fn level(name: &str) -> Result<Level> {
    read_json(&Value::from(name).to_string())
}
