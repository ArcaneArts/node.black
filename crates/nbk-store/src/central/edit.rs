//! Changing a node's place, settings, access or account, or putting it in the
//! trash.

use super::common::{
    Counted, Happened, answer, changed_by, first_answer, first_answers, list, read_json, row, say,
    set_usage, word, write_json,
};
use super::node::{exists, free};
use super::point::{Found, point};
use super::read::node_mentions;
use super::tell::{blobs_are_known, tell};
use super::total::{carry, keep_up, throw};
use crate::seal::{Seal, Secret};
use crate::types::{Account, By, Edit, Rev, Saved, Share, To, Usage};
use crate::{Error, Held, Result};
use nbk_core::name_key;
use nbk_driver::{Time, Undo, Value, json};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, HashMap};

pub(crate) fn edit(conn: &Connection, edit: Edit, seal: &Seal) -> Result<Saved> {
    if let Some(before) = first_answer(conn, &edit.by)? {
        return Ok(before);
    }
    let current = row(conn, &edit.node)?.rev;
    if current != edit.base {
        return Err(stale(&edit.node, current));
    }
    let by = edit.by.clone();
    let (node, rev, change) = one(conn, edit, current, seal)?;
    answer(conn, &by, &node, (rev, change), Value::Null)
}

/// Makes several edits in one step, one after the other. If one is refused, none
/// is made.
pub(crate) fn edit_all(conn: &Connection, edits: Vec<Edit>, seal: &Seal) -> Result<Vec<Saved>> {
    let Some(first) = edits.first() else {
        return Ok(Vec::new());
    };
    if let Some(before) = first_answers(conn, &first.by)? {
        return Ok(before);
    }
    let request = first.by.request.clone();
    // Where each node was before any of this.
    let mut start: HashMap<String, Rev> = HashMap::new();
    let mut done = Vec::new();
    for mut edit in edits {
        let current = row(conn, &edit.node)?.rev;
        let start = *start.entry(edit.node.clone()).or_insert(current);
        if edit.base != start {
            return Err(stale(&edit.node, start));
        }
        edit.by.request = request.clone();
        done.push(one(conn, edit, current, seal)?);
    }
    if let Some(request) = request {
        let sql = "INSERT INTO requests VALUES (?1, ?2, ?3, 'null', ?4)";
        let (node, rev, _) = &done[0];
        conn.prepare_cached(sql)?
            .execute(params![request, node, rev, write_json(&done)?])?;
    }
    let saved = done.into_iter().map(|(node, rev, change)| Saved {
        node,
        rev,
        change,
        reply: Value::Null,
        repeated: false,
        shown: true,
    });
    Ok(saved.collect())
}

fn stale(node: &str, current: Rev) -> Error {
    let what = format!("node {node}");
    Error::Stale { what, current }
}

/// One edit, once it is clear that it may be made.
fn one(conn: &Connection, edit: Edit, rev: Rev, seal: &Seal) -> Result<(String, Rev, Option<i64>)> {
    let (node, by) = (edit.node, &edit.by);
    let mut now = rev;
    let mut change = None;
    if let Some((what, was)) = apply(conn, &node, by, edit.to, seal)? {
        now += 1;
        conn.prepare_cached("UPDATE nodes SET rev = ?2 WHERE id = ?1")?
            .execute(params![node, now])?;
        changed_by(conn, &node, by)?;
        let happened = Happened {
            node: &node,
            by,
            what,
            revs: (rev, now),
            was: &was,
            only_for: None,
            undo: Undo::Automatic,
            needs: None,
        };
        change = Some(list(conn, &happened)?);
    }
    say(conn, &node, by, edit.said)?;
    blobs_are_known(&edit.tell, &[], |hash| node_mentions(conn, &node, hash))?;
    tell(conn, &node, by, &edit.tell)?;
    Ok((node, now, change))
}

/// Changes one thing about a node. Returns what kind of change it was and what
/// it replaced, or nothing if it was like that already.
pub(super) fn apply(
    conn: &Connection,
    node: &str,
    by: &By,
    to: To,
    seal: &Seal,
) -> Result<Option<(&'static str, Value)>> {
    let (what, was) = match to {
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
        To::Trashed(new) => ("trashed", trash(conn, node, new.then_some(by.at))?),
        To::Limited(new) => {
            let sql = "UPDATE nodes SET limited = ?2 WHERE id = ?1 AND limited <> ?2";
            let changed = conn.prepare_cached(sql)?.execute(params![node, new])? > 0;
            ("limited", changed.then(|| json!({ "limited": !new })))
        }
        To::Link(new) => {
            let sql = "SELECT link FROM nodes WHERE id = ?1";
            let was: Option<String> = conn.query_row(sql, [node], |r| r.get(0))?;
            let sql = "UPDATE nodes SET link = ?2 WHERE id = ?1";
            conn.prepare_cached(sql)?.execute(params![node, new])?;
            let to: Vec<String> = new.iter().cloned().collect();
            point(conn, &format!("node:{node}"), Found::Link, &to)?;
            ("link", (was != new).then(|| json!({ "link": was })))
        }
        To::Look {
            look: new,
            picture,
            held,
        } => {
            let was = look(conn, node, &new, picture.as_deref(), held.as_ref())?;
            ("look", (was != new).then(|| json!({ "look": was })))
        }
        To::Secret { name, secret: new } => {
            let had = secret(conn, node, &name, new.as_ref(), seal)?;
            // Not what it was. Only that there was one.
            let changed = had || new.is_some();
            let was = changed.then(|| json!({ "secret": name, "had": had }));
            ("secret", was)
        }
    };
    Ok(was.map(|was| (what, was)))
}

/// Puts a node in the trash, or takes it out. Its name has to be free again.
fn trash(conn: &Connection, node: &str, new: Option<Time>) -> Result<Option<Value>> {
    let sql = "SELECT parent, name, trashed FROM nodes WHERE id = ?1";
    let (parent, name, was) = conn.query_row(sql, [node], |r| {
        let was: Option<Time> = r.get(2)?;
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?, was))
    })?;
    if was.is_some() == new.is_some() {
        return Ok(None);
    }
    let Some(parent) = parent else {
        return Err(Error::refused("the top of the tree cannot be removed"));
    };
    if new.is_none() {
        free(conn, &parent, &name, Some(node))?;
    }
    throw(conn, node, &parent, || {
        let sql = "UPDATE nodes SET trashed = ?2 WHERE id = ?1";
        conn.prepare_cached(sql)?.execute(params![node, new])?;
        Ok(())
    })?;
    Ok(Some(json!({ "trashed": was })))
}

/// Moves a node. Returns where it was, if that is somewhere else.
fn place(conn: &Connection, node: &str, parent: &str, name: &str) -> Result<Option<Value>> {
    let sql = "SELECT parent, name, trashed IS NOT NULL FROM nodes WHERE id = ?1";
    let (old_parent, old_name, trashed): (Option<String>, String, bool) =
        conn.query_row(sql, [node], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let Some(old_parent) = old_parent else {
        if !parent.is_empty() {
            return Err(Error::refused("the top of the tree cannot be moved"));
        }
        // It is in nothing, so it can only get another name.
        let sql = "UPDATE nodes SET name = ?2, name_key = ?3 WHERE id = ?1";
        conn.prepare_cached(sql)?
            .execute([node, name, &name_key(name)])?;
        return Ok((old_name != name).then(|| json!({ "parent": null, "name": old_name })));
    };
    if old_parent == parent && old_name == name {
        return Ok(None);
    }
    if !exists(conn, parent)? {
        return Err(Error::not_found(format!("node {parent}")));
    }
    if !trashed {
        free(conn, parent, name, Some(node))?;
    }
    // In the same write as the move, so two moves cannot make a circle.
    let sql = "WITH RECURSIVE above (id) AS (
                 SELECT ?1 UNION SELECT parent FROM nodes JOIN above USING (id)
               ) SELECT 1 FROM above WHERE id = ?2";
    if conn.prepare_cached(sql)?.exists([parent, node])? {
        let why = format!("node {node} cannot be moved into itself");
        return Err(Error::refused(why));
    }
    carry(conn, node, &old_parent, parent)?;
    let sql = "UPDATE nodes SET parent = ?2, name = ?3, name_key = ?4 WHERE id = ?1";
    conn.prepare_cached(sql)?
        .execute([node, parent, name, &name_key(name)])?;
    Ok(Some(json!({ "parent": old_parent, "name": old_name })))
}

/// What the pictures of a node are counted under.
const PICTURE: &str = "picture";

/// Changes how a node looks, and gives what that was.
fn look(
    conn: &Connection,
    node: &str,
    new: &Value,
    picture: Option<&str>,
    held: Option<&Held>,
) -> Result<Value> {
    let sql = "SELECT look FROM nodes WHERE id = ?1";
    let was: Option<String> = conn.prepare_cached(sql)?.query_row([node], |r| r.get(0))?;
    let was = was.map_or(Ok(Value::Null), |text| read_json(&text))?;
    if was == *new {
        return Ok(was);
    }
    let picture = picture.map(super::named).transpose()?;
    if let Some(held) = held {
        let sql = "INSERT INTO pictured VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING";
        conn.prepare_cached(sql)?
            .execute(params![node, held.hash(), held.blob().bytes as i64])?;
    }
    let mut find = conn.prepare_cached("SELECT blob, bytes FROM pictured WHERE node = ?1")?;
    let all = find.query_map([node], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?)))?;
    let all = all.collect::<rusqlite::Result<Vec<(crate::Hash, i64)>>>()?;
    // Never just a name that somebody made up. It could be of another node.
    if let Some(missing) = picture.filter(|hash| !all.iter().any(|(had, _)| had == hash)) {
        let hash = missing.to_string();
        return Err(Error::NoBlob { hash });
    }
    let mut usage = Usage::default();
    for (blob, bytes) in all {
        match Some(blob) == picture {
            true => usage.now += bytes as u64,
            false => usage.old += bytes as u64,
        }
    }
    let usage = BTreeMap::from([(PICTURE.to_owned(), usage)]);
    keep_up(conn, node, || {
        set_usage(conn, node, Counted::Look, &usage)
    })?;
    let text = (!new.is_null()).then(|| write_json(new)).transpose()?;
    let sql = "UPDATE nodes SET look = ?2 WHERE id = ?1";
    conn.prepare_cached(sql)?.execute(params![node, text])?;
    Ok(was)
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
            let level = word(&share.level);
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
    let sql = "SELECT disabled FROM users WHERE node = ?1";
    let was = conn
        .query_row(sql, [node], super::read::account)
        .optional()?;
    match new {
        // What they were given stays, so taking this back gives it back too.
        None => {
            conn.execute("DELETE FROM users WHERE node = ?1", [node])?;
        }
        Some(account) => {
            // There were two kinds once, and the column for that is still there.
            let sql = "INSERT INTO users (node, avatar, disabled) VALUES (?1, 0, ?2)
                       ON CONFLICT DO UPDATE SET disabled = excluded.disabled";
            conn.execute(sql, params![node, account.disabled])?;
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
        let others = had || super::has_sealed(conn)?;
        let sealed = seal.close(node, name, new, others)?;
        let sql = "INSERT INTO secrets VALUES (?1, ?2, ?3)";
        conn.prepare_cached(sql)?
            .execute(params![node, name, sealed])?;
    }
    Ok(had)
}
