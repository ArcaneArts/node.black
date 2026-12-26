//! What happens when two sides did something different.
//!
//! The rule for files: nothing is lost, and nobody is asked. Contents that were
//! changed on both sides are kept side by side. An edit is worth more than
//! throwing something away.
//!
//! All of this only changes what waits to go out. So it is worked out inside one
//! step, and ends the same if the program dies in the middle.

use crate::db::{Tx, all, run};
use crate::nodes::{self, Node, below, find, is_live, resolve};
use crate::waiting::{self, Unsent, Wait, What};
use crate::{NoPlace, Note, Result};
use nbk_core::{LONGEST_NAME, NodeId, Time, free_name, name_key};
use rusqlite::Connection;
use std::collections::HashSet;

/// What a step needs to know about this device.
#[derive(Debug, Clone)]
pub(crate) struct Here {
    /// What people call this device, such as "Sam's MacBook".
    pub device: String,
    /// The time, by the clock of this device.
    pub now: Time,
}

/// A name for a second version, which says where it is from: `plan.md` becomes
/// `plan (from Sam's MacBook).md`.
pub(crate) fn beside_name(name: &str, device: &str) -> String {
    let device: String = device
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '(' | ')'))
        .take(40)
        .collect();
    name_with(name, &format!("from {}", device.trim()))
}

/// A name with a few words behind it, before the ending.
pub(crate) fn name_with(name: &str, words: &str) -> String {
    let words = format!(" ({words})");
    // A copy of a copy does not say it twice.
    if name.contains(&words) {
        return name.to_owned();
    }
    let dot = name.rfind('.').filter(|at| {
        let ending = &name[at + 1..];
        *at > 0 && !ending.is_empty() && ending.chars().all(char::is_alphanumeric)
    });
    let (stem, ending) = name.split_at(dot.unwrap_or(name.len()));
    // Room for a number too.
    let room = LONGEST_NAME.saturating_sub(words.len() + ending.len() + 8);
    let mut end = stem.len().min(room);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{words}{ending}", &stem[..end])
}

/// A name in a folder that nothing here has, and nothing on the server. Something that
/// was renamed here has two until that is sent.
pub(crate) fn free_in(
    conn: &Connection,
    folder: &NodeId,
    name: &str,
    but: Option<&NodeId>,
) -> Result<String> {
    let sql = "SELECT name, id FROM nodes WHERE parent = ?1 AND gone = 0
               UNION SELECT json_extract(told, '$.name'), id FROM nodes
                 WHERE told_parent = ?1 AND json_extract(told, '$.trashed') IS NULL";
    let taken: HashSet<String> = all(conn, sql, &[&folder.as_str()], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?
    .into_iter()
    .filter(|(_, id)| but.is_none_or(|but| but.as_str() != id))
    .map(|(name, _)| name_key(&name))
    .collect();
    Ok(free_name(name, |key| taken.contains(key)))
}

/// Two things here ended up with the same name in the same folder, because one
/// was made or moved elsewhere. What the server has keeps the name. What waits
/// gives way: it becomes the same thing if it is the same, and gets another name
/// if it is not.
pub(crate) fn make_way(tx: &Tx<'_>, here: &Here, folder: &NodeId, name: &str) -> Result<()> {
    let same = nodes::named(tx, folder, name)?;
    if same.len() < 2 || !is_live(tx, folder)? {
        return Ok(());
    }
    // The server is right about what it has there. Otherwise the first stays.
    let is_told = |node: &Node| {
        let told = node.told.as_ref();
        node.told_parent() == Some(folder)
            && told.is_some_and(|told| name_key(&told.name) == name_key(name))
    };
    let Some(stays) = same.iter().find(|node| is_told(node)) else {
        for one in same.iter().skip(1) {
            step_aside(tx, here, one, folder)?;
        }
        return Ok(());
    };
    for one in &same {
        if one.id == stays.id || is_told(one) {
            continue;
        }
        let alike = one.told.is_none() && one.kind == stays.kind && !stays.is_closed();
        let both_folders = alike && one.holds && stays.holds;
        // Not if there are earlier versions of it on their way.
        let alone = waiting::of_node(tx, &one.id)?.len() == 1;
        let same_file = alike && alone && one.hash.is_some() && one.hash == stays.hash;
        if both_folders || same_file {
            adopt(tx, here, one, stays)?;
        } else {
            step_aside(tx, here, one, folder)?;
        }
    }
    Ok(())
}

/// A folder is back that was thrown away here. As long as it was gone, nobody cared
/// whether two things in it had the same name.
pub(crate) fn is_back(tx: &Tx<'_>, here: &Here, folder: &NodeId) -> Result<()> {
    for (id, name) in nodes::twice_in(tx, folder)? {
        make_way(tx, here, &id, &name)?;
    }
    Ok(())
}

/// Gives something that waits another name.
fn step_aside(tx: &Tx<'_>, here: &Here, node: &Node, folder: &NodeId) -> Result<()> {
    let waits = waiting::of_node(tx, &node.id)?;
    let last = waits
        .into_iter()
        .rfind(|w| matches!(w.what, What::Make { .. } | What::Move { .. }));
    // Two things that the server told us about. The next news puts it right.
    let Some(mut wait) = last else { return Ok(()) };
    let fresh = match &mut wait.what {
        What::Make { name, .. } => {
            let beside = beside_name(name, &here.device);
            *name = free_in(tx, folder, &beside, Some(&node.id))?;
            name.clone()
        }
        What::Move { name, .. } => {
            let free = free_in(tx, folder, &node.name, Some(&node.id))?;
            *name = Some(free.clone());
            free
        }
        _ => return Ok(()),
    };
    waiting::store(tx, &wait)?;
    nodes::refresh(tx, &node.id)?;
    if !node.holds {
        let (node, name) = (node.id.clone(), node.name.clone());
        let what = Note::BothKept { node, name, fresh };
        note(tx, here, &what)?;
    }
    Ok(())
}

/// Something was moved into a folder that is only here, because the server does
/// not take that folder. The rest of the world still sees it where it was, so it
/// goes back there. And something that was made in such a folder and is somewhere
/// else by now does not wait for it any more.
pub(crate) fn come_back(tx: &Tx<'_>, here: &Here) -> Result<()> {
    for wait in waiting::everything(tx)? {
        let (Some(id), Some(into)) = (&wait.node, &wait.into) else {
            continue;
        };
        let Some(node) = find(tx, id)? else {
            continue;
        };
        let told = node.told.is_some();
        // Made in there and moved out again, so it never has to go in there.
        let left =
            !told && matches!(wait.what, What::Make { .. }) && node.parent.as_ref() != Some(into);
        let went_in = told && matches!(wait.what, What::Move { .. });
        if !left && !went_in {
            continue;
        }
        let mut stuck = None;
        for above in nodes::way_up(tx, into)? {
            if above.told.is_some() {
                break;
            }
            let waits = waiting::of_node(tx, &above.id)?;
            stuck = stuck.or(waits.into_iter().find_map(|wait| wait.stuck));
        }
        match stuck {
            Some(_) if left => {
                make_it_where_it_can_be(tx, here, id)?;
            }
            Some(why) if !matches!(why, nbk_core::Error::Full { .. }) => {
                refuse(tx, here, &wait, why)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The name a change wants is taken on the server, although nothing here has it
/// any more: it was made or moved on after that. So it passes by under another
/// name, and gets the one it should have with the next step.
pub(crate) fn pass_by(tx: &Tx<'_>, here: &Here, seq: i64, folder: &NodeId) -> Result<()> {
    let Some(mut wait) = waiting::find(tx, seq)? else {
        return Ok(());
    };
    let Some(id) = wait.node.clone() else {
        return Ok(());
    };
    let wanted = match &mut wait.what {
        What::Make { name, .. } => name,
        What::Move { name, was } => match (name, was) {
            (Some(name), _) => name,
            (name, Some((_, old))) => name.insert(old.clone()),
            (None, None) => return Ok(()),
        },
        _ => return Ok(()),
    };
    let fresh = free_in(tx, folder, &beside_name(wanted, &here.device), None)?;
    let wanted = std::mem::replace(wanted, fresh);
    waiting::store(tx, &wait)?;
    for mut later in waiting::of_node(tx, &id)? {
        if later.seq > seq
            && let What::Move { name, .. } = &mut later.what
        {
            if name.is_none() {
                *name = Some(wanted);
                waiting::store(tx, &later)?;
            }
            break;
        }
    }
    nodes::refresh(tx, &id)
}

/// Something that was made here turned out to be there already. From now on it is
/// that one.
fn adopt(tx: &Tx<'_>, here: &Here, ours: &Node, theirs: &Node) -> Result<()> {
    for wait in waiting::of_node(tx, &ours.id)? {
        if matches!(wait.what, What::Make { .. } | What::Move { .. }) {
            waiting::remove(tx, wait.seq)?;
        }
    }
    // Only if the server was put back, see `older`.
    nodes::check_inside(tx, &ours.id)?;
    let (old, new) = (ours.id.as_str(), theirs.id.as_str());
    let sql = "INSERT OR REPLACE INTO alias (id, now) VALUES (?1, ?2)";
    run(tx, sql, &[&old, &new])?;
    run(
        tx,
        "UPDATE waiting SET node = ?2 WHERE node = ?1",
        &[&old, &new],
    )?;
    let sql = "UPDATE waiting SET into_ = ?2 WHERE into_ = ?1";
    run(tx, sql, &[&old, &new])?;
    let sql = "UPDATE waiting_records SET node = ?2 WHERE node = ?1";
    run(tx, sql, &[&old, &new])?;
    let sql = "SELECT name FROM nodes WHERE parent = ?1 AND gone = 0";
    let names = all(tx, sql, &[&old], |r| Ok(r.get::<_, String>(0)?))?;
    run(
        tx,
        "UPDATE nodes SET parent = ?2 WHERE parent = ?1",
        &[&old, &new],
    )?;
    crate::folder::adopt(tx, &ours.id, &theirs.id)?;
    nodes::forget(tx, &ours.id)?;
    let mut now = nodes::get(tx, &theirs.id)?;
    now.chosen |= ours.chosen;
    now.used = now.used.max(ours.used);
    now.store(tx)?;
    nodes::refresh(tx, &theirs.id)?;
    // The same can be true one floor down.
    for name in names {
        make_way(tx, here, &theirs.id, &name)?;
    }
    Ok(())
}

/// Contents were changed on both sides. The server's stay where they are, and
/// ours go beside them, together with everything we wrote after that.
pub(crate) fn keep_both(tx: &Tx<'_>, here: &Here, write: &Wait) -> Result<()> {
    let (Some(id), What::Write { hash, bytes, .. }) = (&write.node, &write.what) else {
        return Ok(());
    };
    // Perhaps we threw away a folder with this in it, and only ever saw our own
    // version. Theirs stays, and ours goes as it was meant to.
    let mut thrown = false;
    for above in nodes::way_up(tx, id)? {
        let waits = waiting::of_node(tx, &above.id)?;
        let trash = |w: &Wait| matches!(w.what, What::Trash { .. });
        thrown |= above.id != *id && waits.iter().any(trash);
    }
    if thrown {
        spare(tx, here, id, true)?;
    }
    let node = nodes::get(tx, id)?;
    let folder = match &node.parent {
        Some(parent) if !is_limited(&node) => live_folder(tx, here, parent)?,
        _ => None,
    };
    let Some(folder) = folder else {
        // It was shared alone, so there is no folder to put a second one in. Or it
        // is closed to people who can open the folder.
        return set_aside(tx, here, write);
    };
    let name = free_in(tx, &folder, &beside_name(&node.name, &here.device), None)?;
    let copy = nodes::new_id(tx)?;
    let make = What::Make {
        name: name.clone(),
        kind: node.kind.clone(),
        say_kind: true,
        input: Default::default(),
        holds: false,
        hash: Some(hash.clone()),
        bytes: Some(*bytes),
        unsent: Unsent::default(),
    };
    replace_with_copy(tx, write, &copy, &folder, make)?;
    let note_ = Note::BothKept {
        node: id.clone(),
        name: node.name.clone(),
        fresh: name.clone(),
    };
    note(tx, here, &note_)?;
    nodes::refresh(tx, id)?;
    make_way(tx, here, &folder, &name)?;
    // If we threw ours away after that, theirs is in sight again, perhaps with another
    // name that something of ours has by now.
    has_its_name(tx, here, id)?;
    if thrown {
        let ours = nodes::get(tx, &copy)?;
        crate::door::throw_away(tx, here, &ours, None)?;
    }
    Ok(())
}

/// Whether not everybody who can open the folder around something can open it. A
/// copy next to it would show them what is in it, so there is none.
fn is_limited(node: &Node) -> bool {
    let limited = node.told.as_ref().is_some_and(|told| told.limited);
    limited && !broken!("puts a copy of something closed where others can open it")
}

/// Turns a change of contents into a new node, and lets everything that was done
/// to those contents later follow.
fn replace_with_copy(
    tx: &Tx<'_>,
    write: &Wait,
    copy: &NodeId,
    folder: &NodeId,
    make: What,
) -> Result<()> {
    let Some(id) = &write.node else { return Ok(()) };
    for mut later in waiting::of_node(tx, id)? {
        let follows = matches!(later.what, What::Write { .. } | What::Trash { .. });
        if later.seq <= write.seq || !follows {
            continue;
        }
        if let What::Trash { was, .. } = &mut later.what {
            *was = None;
        }
        later.node = Some(copy.clone());
        waiting::store(tx, &later)?;
    }
    let mut first = write.clone();
    first.node = Some(copy.clone());
    first.into = Some(folder.clone());
    first.what = make;
    first.stuck = None;
    // It may have been sent as what it was, and the server would answer to that.
    first.request = nodes::random_id(tx)?;
    waiting::store(tx, &first)?;
    let mut new = Node::new(copy.clone(), Some(folder.clone()), "", "", false);
    new.used = tx.tick()?;
    nodes::rebase(tx, &mut new)?;
    nodes::settle(tx, copy)
}

/// A folder that is there, for something that has to go into this one. If
/// somebody threw it away, there is a new one with the same name where it was. Not
/// if it was closed to others, because the new one would be open to them.
pub(crate) fn live_folder(tx: &Tx<'_>, here: &Here, folder: &NodeId) -> Result<Option<NodeId>> {
    if is_live(tx, folder)? {
        return Ok(Some(folder.clone()));
    }
    let Some(old) = find(tx, folder)?.filter(|old| !is_limited(old)) else {
        return Ok(None);
    };
    let Some(parent) = &old.parent else {
        return Ok(None);
    };
    let Some(above) = live_folder(tx, here, parent)? else {
        return Ok(None);
    };
    let there = nodes::named(tx, &above, &old.name)?;
    if let Some(same) = there.iter().find(|n| n.holds && n.kind == old.kind) {
        return Ok(Some(same.id.clone()));
    }
    let name = free_in(tx, &above, &old.name, None)?;
    let id = nodes::new_id(tx)?;
    let make = What::Make {
        name,
        kind: old.kind.clone(),
        say_kind: true,
        input: Default::default(),
        holds: true,
        hash: None,
        bytes: None,
        unsent: Unsent::default(),
    };
    let seq = waiting::add(tx, None, Some(&id), Some(&above), &make, here.now)?;
    crate::older::carries(tx, seq)?;
    let mut new = Node::new(id.clone(), Some(above), "", "", true);
    new.listed = true;
    nodes::rebase(tx, &mut new)?;
    nodes::settle(tx, &id)?;
    Ok(Some(id))
}

/// Somebody else threw a node away. Whatever we changed in it since is worth
/// more, and gets a place again. The rest goes.
pub(crate) fn thrown_away(tx: &Tx<'_>, here: &Here, node: &NodeId) -> Result<()> {
    if broken!("forgets what was changed in something thrown away") {
        for id in below(tx, node)? {
            for wait in waiting::of_node(tx, &id)? {
                waiting::remove(tx, wait.seq)?;
            }
            nodes::refresh(tx, &id)?;
        }
        return Ok(());
    }
    let mut waits = Vec::new();
    for id in below(tx, node)? {
        waits.extend(waiting::of_node(tx, &id)?);
    }
    waits.sort_by_key(|wait| wait.seq);
    skip_all(tx, here, node)?;
    for wait in waits {
        // Something before it may have changed this one too.
        let Some(wait) = waiting::find(tx, wait.seq)? else {
            continue;
        };
        rescue(tx, here, &wait)?;
    }
    // What we had moved out of it before we heard. It went with the rest on the
    // server, so our copy becomes a new one.
    for id in nodes::told_below(tx, node)? {
        if id != *node && was_moved(tx, &id)? && is_live(tx, &id)? {
            copy_out(tx, here, &id)?;
        }
    }
    Ok(())
}

/// Whatever was put in a folder that is gone now, and taken out again later,
/// never goes there.
pub(crate) fn skip_all(tx: &Tx<'_>, here: &Here, gone: &NodeId) -> Result<()> {
    for id in below(tx, gone)? {
        for wait in waiting::into(tx, &id)? {
            skip_over(tx, here, &wait)?;
        }
    }
    Ok(())
}

/// Takes back a move, or something else that changed where a node is.
fn take_back(tx: &Tx<'_>, here: &Here, wait: &Wait, node: &NodeId) -> Result<()> {
    let was = find(tx, node)?.and_then(|node| node.parent);
    waiting::remove(tx, wait.seq)?;
    nodes::refresh(tx, node)?;
    is_where_it_was(tx, node)?;
    lands(tx, here, node, was.as_ref())
}

/// A change of ours is off the list, because it was sent or taken back, and the node is
/// where the server has it. `was` is the folder that it was in here until now.
///
/// The folder that it is in now can be inside something that we moved into it. It can also
/// be on its way to the trash, because we threw it away without this in it. Then it stays,
/// because nobody wanted this to go. And something else can have its name there by now.
pub(crate) fn lands(tx: &Tx<'_>, here: &Here, node: &NodeId, was: Option<&NodeId>) -> Result<()> {
    crate::hear::break_circle(tx, here, node)?;
    if let Some(now) = find(tx, node)?
        && now.parent.as_ref() != was
        && !is_live(tx, node)?
        && !broken!("throws away what could not be moved out")
    {
        spare(tx, here, node, false)?;
    }
    has_its_name(tx, here, node)
}

/// A move is over, so something is in the folder again that the server has it in. If that
/// is forgotten by now, somebody threw it away, and this went along or is somewhere else.
fn is_where_it_was(tx: &Tx<'_>, node: &NodeId) -> Result<()> {
    if let Some(node) = find(tx, node)?
        && let Some(folder) = node.told_parent()
        && find(tx, folder)?.is_none()
    {
        nodes::todo(tx, "check", &node.id)?;
    }
    Ok(())
}

/// Something is where it was before, or can be seen again. Something new may have its
/// name by now.
pub(crate) fn has_its_name(tx: &Tx<'_>, here: &Here, node: &NodeId) -> Result<()> {
    if let Some(node) = find(tx, node)?
        && let Some(folder) = &node.parent
        && !node.gone
    {
        make_way(tx, here, folder, &node.name)?;
    }
    Ok(())
}

fn skip_over(tx: &Tx<'_>, here: &Here, wait: &Wait) -> Result<()> {
    let Some(id) = &wait.node else { return Ok(()) };
    let place = find(tx, id)?.and_then(|node| node.parent);
    if !place.is_some_and(|place| is_live(tx, &place) == Ok(true)) {
        return Ok(());
    }
    if !matches!(wait.what, What::Make { .. }) {
        return take_back(tx, here, wait, id);
    }
    make_it_there(tx, id)?;
    Ok(())
}

/// Something that the server has not heard of was moved since. So it is made in
/// the place it is in now, and never in the first one. Says whether there was
/// anything to do.
pub(crate) fn make_it_there(tx: &Tx<'_>, id: &NodeId) -> Result<bool> {
    let node = nodes::get(tx, id)?;
    let waits = waiting::of_node(tx, id)?;
    let make = waits.iter().find(|w| matches!(w.what, What::Make { .. }));
    let (None, Some(make)) = (&node.told, make) else {
        return Ok(false);
    };
    let mut moved = false;
    for later in &waits {
        if matches!(later.what, What::Move { .. }) {
            waiting::remove(tx, later.seq)?;
            moved = true;
        }
    }
    if moved {
        let mut make = make.clone();
        make.into = node.parent;
        make.stuck = None;
        if let What::Make { name, say_kind, .. } = &mut make.what {
            // The server would go by the new name, and make something else.
            *say_kind |= *name != node.name;
            *name = node.name;
        }
        waiting::store(tx, &make)?;
        nodes::refresh(tx, id)?;
    }
    Ok(moved)
}

/// The same. If somebody threw away the place it is in now, it gets another one, like
/// everything that was changed in there.
pub(crate) fn make_it_where_it_can_be(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<bool> {
    let moved = make_it_there(tx, id)?;
    if moved && !is_live(tx, id)? && !broken!("makes something in a folder that is gone") {
        for wait in waiting::of_node(tx, id)? {
            if matches!(wait.what, What::Make { .. }) {
                rescue(tx, here, &wait)?;
            }
        }
    }
    Ok(moved)
}

/// Whether somebody here moved this very node, and not only a folder it is in.
fn was_moved(tx: &Tx<'_>, node: &NodeId) -> Result<bool> {
    let waits = waiting::of_node(tx, node)?;
    Ok(waits.iter().any(|w| matches!(w.what, What::Move { .. })))
}

/// One change to something in a folder that was thrown away.
fn rescue(tx: &Tx<'_>, here: &Here, wait: &Wait) -> Result<()> {
    let Some(id) = &wait.node else { return Ok(()) };
    let Some(node) = find(tx, id)? else {
        return set_aside(tx, here, wait);
    };
    match &wait.what {
        What::Make { .. } => {
            // Something new is in a folder that we know, all the way up. If that is missing,
            // it was set aside a moment ago.
            let way = nodes::way_up(tx, id)?;
            let has_place = way.last().is_none_or(|top| top.parent.is_none());
            if has_place && is_live(tx, id)? {
                return Ok(());
            }
            if node.gone {
                // Thrown away here as well, before it ever got to the server.
                return never_got_away(tx, here, id);
            }
            let folder = match &wait.into {
                Some(into) => live_folder(tx, here, into)?,
                None => None,
            };
            let mut moved = wait.clone();
            match folder {
                Some(folder) => {
                    moved.into = Some(folder.clone());
                    waiting::store(tx, &moved)?;
                    nodes::refresh(tx, id)?;
                    let name = nodes::get(tx, id)?.name;
                    make_way(tx, here, &folder, &name)?;
                }
                None => set_aside(tx, here, wait)?,
            }
        }
        // What it was written to is new, and has a place by now. So this is the next
        // version of that. Or it was only moved into what is gone, and is back where the
        // server has it.
        What::Write { .. } if node.told.is_none() || is_live(tx, id)? => {}
        What::Write { hash, bytes, .. } => {
            let folder = match &node.parent {
                Some(parent) if !is_limited(&node) => live_folder(tx, here, parent)?,
                _ => None,
            };
            let Some(folder) = folder else {
                return set_aside(tx, here, wait);
            };
            let name = free_in(tx, &folder, &node.name, Some(id))?;
            let make = What::Make {
                name: name.clone(),
                kind: node.kind.clone(),
                say_kind: true,
                input: Default::default(),
                holds: false,
                hash: Some(hash.clone()),
                bytes: Some(*bytes),
                unsent: Unsent::default(),
            };
            let copy = nodes::new_id(tx)?;
            replace_with_copy(tx, wait, &copy, &folder, make)?;
            nodes::refresh(tx, id)?;
            make_way(tx, here, &folder, &name)?;
        }
        What::Move { .. } | What::Trash { .. } if node.told.is_some() => {
            let moved_out = matches!(wait.what, What::Move { .. }) && is_live(tx, id)?;
            if !moved_out {
                take_back(tx, here, wait, id)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Makes a new node from what we hold of one that is gone, in the place we had
/// moved it to. With everything in it, if it is a folder.
fn copy_out(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    let mut left = vec![(id.clone(), None::<NodeId>)];
    while let Some((id, into)) = left.pop() {
        let node = nodes::get(tx, &id)?;
        if is_limited(&node) {
            // The new one would be open to more people. What we wrote stays here, and
            // the rest is in the trash on the server.
            for within in below(tx, &id)? {
                for wait in waiting::of_node(tx, &within)? {
                    set_aside(tx, here, &wait)?;
                }
            }
            nodes::refresh(tx, &id)?;
            continue;
        }
        let Some(folder) = into.or(node.parent.clone()) else {
            continue;
        };
        let inside = nodes::children(tx, &id)?;
        let mut make = What::Make {
            name: node.name.clone(),
            kind: node.kind.clone(),
            say_kind: true,
            input: Default::default(),
            holds: node.holds,
            hash: node.hash.clone(),
            bytes: node.bytes,
            unsent: Unsent::default(),
        };
        let copy = nodes::new_id(tx)?;
        let mut waits = waiting::of_node(tx, &id)?;
        waits.retain(|w| !matches!(w.what, What::Merge { .. } | What::Ask { .. }));
        for wait in &waits {
            if matches!(wait.what, What::Move { .. }) {
                waiting::remove(tx, wait.seq)?;
            }
        }
        let first = waits.iter().find(|w| w.contents().is_some());
        if let Some(first) = first {
            // Every version we wrote goes along, the first one first.
            if let (What::Make { hash, bytes, .. }, Some((h, b))) = (&mut make, first.contents()) {
                (*hash, *bytes) = (Some(h.into()), Some(b));
            }
            replace_with_copy(tx, first, &copy, &folder, make)?;
        } else if node.holds
            || node
                .hash
                .as_ref()
                .is_some_and(|h| nodes::is_near(tx, h) == Ok(true))
        {
            let seq = waiting::add(tx, None, Some(&copy), Some(&folder), &make, here.now)?;
            crate::older::carries(tx, seq)?;
            let mut new = Node::new(copy.clone(), Some(folder), "", "", node.holds);
            new.used = node.used.max(1);
            new.listed = node.holds;
            nodes::rebase(tx, &mut new)?;
            nodes::settle(tx, &copy)?;
        } else {
            // We never had what is in it. It is in the trash on the server.
            nodes::refresh(tx, &id)?;
            continue;
        }
        // Whatever was made in it here, or moved into it, goes along by itself. Not what was
        // taken out again. This could be in there by now, and each would wait for the other.
        for mut wait in waiting::into(tx, &id)? {
            if let (What::Make { .. }, Some(made)) = (&wait.what, &wait.node)
                && find(tx, made)?.is_some_and(|made| made.parent.as_ref() != Some(&id))
                && make_it_there(tx, made)?
            {
                continue;
            }
            wait.into = Some(copy.clone());
            waiting::store(tx, &wait)?;
            if let Some(moved) = &wait.node {
                nodes::refresh(tx, moved)?;
            }
        }
        nodes::refresh(tx, &id)?;
        for child in inside {
            if child.told_parent() == Some(&id) {
                left.push((child.id, Some(copy.clone())));
            }
        }
    }
    Ok(())
}

/// Something was thrown away here, and in the meantime somebody else changed it,
/// or put something in it. That stays, with the folders on the way to it.
///
/// `itself` is false for something that was only moved. If we threw away the
/// very same thing, then it goes, wherever it is.
pub(crate) fn spare(tx: &Tx<'_>, here: &Here, node: &NodeId, itself: bool) -> Result<()> {
    let mut way = Vec::new();
    let mut at = Some(node.clone());
    while let Some(id) = at {
        if way.contains(&id) {
            break;
        }
        let Some(node) = find(tx, &id)? else { break };
        at = node.parent.clone();
        way.push(id);
    }
    if !itself && nodes::get(tx, node)?.gone {
        return Ok(());
    }
    let mut back = Vec::new();
    for (steps, id) in way.iter().enumerate() {
        let waits = waiting::of_node(tx, id)?;
        let trash = waits
            .into_iter()
            .find(|w| matches!(w.what, What::Trash { .. }));
        let Some(trash) = trash else { continue };
        waiting::remove(tx, trash.seq)?;
        // Everything else in it still goes, one by one.
        for within in &way[1..=steps] {
            for child in nodes::children(tx, within)? {
                if way.contains(&child.id) {
                    continue;
                }
                let what = What::Trash {
                    on: child.hash.clone(),
                    was: Some((within.clone(), child.name.clone())),
                };
                waiting::add(tx, None, Some(&child.id), None, &what, here.now)?;
                nodes::refresh(tx, &child.id)?;
            }
        }
        nodes::refresh(tx, id)?;
        let name = nodes::get(tx, id)?.name;
        let node = id.clone();
        note(tx, here, &Note::Spared { node, name })?;
        back.push(id.clone());
    }
    for id in way {
        nodes::refresh(tx, &id)?;
    }
    for id in back {
        if !broken!("lets two things have one name after sparing one") {
            has_its_name(tx, here, &id)?;
        }
        is_back(tx, here, &id)?;
    }
    Ok(())
}

/// Something in a folder that was thrown away here is closed to us by now. The
/// folder stays with it, unless it was this very thing.
pub(crate) fn spare_closed(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    let Some(node) = find(tx, id)? else {
        return Ok(());
    };
    if node.gone || is_live(tx, id)? {
        return Ok(());
    }
    spare(tx, here, id, true)
}

/// We cannot open something any more, or it is gone for good. The device lets go
/// of it. What we had not sent yet is ours, and is set aside.
pub(crate) fn let_go(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    let Some(node) = find(tx, id)? else {
        return Ok(());
    };
    for wait in waiting::of_node(tx, id)? {
        set_aside(tx, here, &wait)?;
    }
    // What was made in it here, or moved into it.
    for wait in waiting::into(tx, id)? {
        if wait.node.as_ref() == Some(id) {
            continue;
        }
        if let (What::Move { .. }, Some(moved)) = (&wait.what, &wait.node) {
            take_back(tx, here, &wait, moved)?;
        } else if let Some(made) = &wait.node {
            let_go(tx, here, made)?;
        }
    }
    // Something deeper may have been shared with us by itself.
    nodes::check_inside(tx, id)?;
    if node.told.is_some() {
        nodes::forget(tx, id)?;
    }
    Ok(())
}

/// Where something is, for people.
pub(crate) fn path(conn: &Connection, node: &Node) -> Result<String> {
    let above = nodes::entry(conn, node)?.above;
    let above = above.iter().map(|above| format!("{}/", above.name));
    Ok(above.chain([node.name.clone()]).collect())
}

/// Takes back a change that has nowhere to go. Contents and records in it stay on
/// this device, in the list of notes, until somebody does something with them.
pub(crate) fn set_aside(tx: &Tx<'_>, here: &Here, wait: &Wait) -> Result<()> {
    let id = wait.node.clone();
    let mut name = String::new();
    let mut why = NoPlace::Gone;
    if let Some(id) = &id
        && let Some(node) = find(tx, id)?
    {
        let place = wait.into.as_ref().unwrap_or(id);
        if !node.is_closed() && nodes::way_up(tx, place)?.iter().any(is_limited) {
            why = NoPlace::Closed;
        }
        name = path(tx, &node)?;
    }
    waiting::remove(tx, wait.seq)?;
    show_without(tx, wait)?;
    if broken!("throws away what cannot be sent") {
        return id.iter().try_for_each(|id| nodes::refresh(tx, id));
    }
    let kept = match &wait.what {
        What::Make { hash, bytes, .. } => hash.clone().map(|hash| Note::Kept {
            why,
            name,
            hash,
            bytes: bytes.unwrap_or_default(),
            at: wait.at,
        }),
        What::Write { hash, bytes, .. } => Some(Note::Kept {
            why,
            name,
            hash: hash.clone(),
            bytes: *bytes,
            at: wait.at,
        }),
        What::Merge { .. } | What::Ask { .. } => Some(refusal(
            wait,
            name,
            nbk_core::Error::not_found("what this was about"),
        )),
        What::Move { .. } | What::Trash { .. } => None,
    };
    if let Some(kept) = kept {
        note(tx, here, &kept)?;
    }
    let Some(id) = id else { return Ok(()) };
    nodes::refresh(tx, &id)?;
    is_where_it_was(tx, &id)
}

/// Something was thrown away here that the server never had and does not take. What was
/// in it is kept, because there is no trash it could be in. What was moved into it is
/// still where the server has it.
pub(crate) fn never_got_away(tx: &Tx<'_>, here: &Here, id: &NodeId) -> Result<()> {
    for inside in below(tx, id)?.into_iter().rev() {
        let told = find(tx, &inside)?.is_some_and(|node| node.told.is_some());
        for wait in waiting::of_node(tx, &inside)? {
            match (told, &wait.what) {
                (false, _) => set_aside(tx, here, &wait)?,
                (true, What::Move { .. }) => take_back(tx, here, &wait, &inside)?,
                (true, _) => {}
            }
        }
    }
    Ok(())
}

/// A change that does not wait any more is not shown in the records either.
fn show_without(tx: &Tx<'_>, wait: &Wait) -> Result<()> {
    if let (Some(id), What::Merge { changes, .. }) = (&wait.node, &wait.what)
        && find(tx, id)?.is_some()
    {
        for change in changes {
            crate::records::rebase(tx, id, change)?;
        }
    }
    Ok(())
}

/// The server said no to a change. It is taken back here, and people get to know
/// why and what it was.
pub(crate) fn refuse(tx: &Tx<'_>, here: &Here, wait: &Wait, why: nbk_core::Error) -> Result<()> {
    let name = match &wait.node {
        Some(id) => find(tx, id)?.map(|node| node.name),
        None => None,
    };
    waiting::remove(tx, wait.seq)?;
    note(tx, here, &refusal(wait, name.unwrap_or_default(), why))?;
    show_without(tx, wait)?;
    let Some(id) = &wait.node else { return Ok(()) };
    let id = resolve(tx, id)?;
    nodes::refresh(tx, &id)?;
    crate::hear::break_circle(tx, here, &id)?;
    if matches!(wait.what, What::Move { .. })
        && !is_live(tx, &id)?
        && !broken!("throws away what could not be moved out")
    {
        // It was moved out of something before that was thrown away here. It is back
        // in there, and nobody wanted that to go.
        spare(tx, here, &id, true)?;
    }
    // Whatever it was: after it, something may be in sight again.
    if !broken!("lets two things have one name after a refusal") {
        has_its_name(tx, here, &id)?;
    }
    if matches!(wait.what, What::Trash { .. }) {
        is_back(tx, here, &id)?;
    }
    Ok(())
}

/// The contents of a change are nowhere any more. They were only in a file in a real
/// folder, and somebody wrote to it or removed it before they could go out. What is in
/// the file now goes out as well, so this one has nothing to say, and everything after
/// it would wait forever.
pub(crate) fn nothing_to_send(tx: &Tx<'_>, here: &Here, wait: &Wait) -> Result<()> {
    let (Some(id), Some((hash, _))) = (&wait.node, wait.contents()) else {
        return Ok(());
    };
    let is_near = nodes::is_near(tx, hash)?;
    let now = waiting::find(tx, wait.seq)?;
    let Some(mut now) = now.filter(|now| now == wait && !is_near) else {
        return Ok(());
    };
    passed!("a change had nothing to send any more");
    let node = nodes::get(tx, id)?;
    let mut later = waiting::of_node(tx, id)?;
    later.retain(|one| one.seq > wait.seq);
    let next = later
        .iter()
        .find(|one| matches!(one.what, What::Write { .. }))
        .cloned();
    match (&mut now.what, next) {
        // The next version takes its place.
        (What::Make { hash, bytes, .. }, Some(next)) => {
            let contents = next
                .contents()
                .map(|(hash, bytes)| (hash.to_owned(), bytes));
            (*hash, *bytes) = contents.unzip();
            now.request = nodes::random_id(tx)?;
            waiting::store(tx, &now)?;
            waiting::remove(tx, next.seq)?;
        }
        (What::Make { hash, bytes, .. }, None) => {
            let says_more = |one: &Wait| matches!(one.what, What::Merge { .. } | What::Ask { .. });
            if node.holds || later.iter().any(says_more) {
                // There is more to it than its contents.
                (*hash, *bytes) = (None, None);
                now.request = nodes::random_id(tx)?;
                waiting::store(tx, &now)?;
            } else {
                for one in later.iter().chain([&now]) {
                    waiting::remove(tx, one.seq)?;
                }
            }
        }
        (What::Write { on, .. }, next) => {
            if let Some(mut next) = next
                && let What::Write { on: before, .. } = &mut next.what
                && before.as_deref() == Some(hash)
            {
                *before = on.take();
                next.request = nodes::random_id(tx)?;
                waiting::store(tx, &next)?;
            }
            waiting::remove(tx, now.seq)?;
        }
        _ => return Ok(()),
    }
    if !crate::folder::is_version(tx, hash)? {
        // Nobody has this version. Whoever wrote over it knows that, and whoever did
        // not should.
        let why = nbk_core::Error::not_found("what was in it");
        note(tx, here, &refusal(wait, node.name, why))?;
    }
    nodes::refresh(tx, id)
}

fn refusal(wait: &Wait, name: String, why: nbk_core::Error) -> Note {
    Note::Refused {
        node: wait.node.clone(),
        name,
        why,
        did: match &wait.what {
            What::Make { .. } => "create".into(),
            What::Write { .. } => "write".into(),
            What::Move { .. } => "move".into(),
            What::Trash { .. } => "trash".into(),
            What::Merge { .. } => "merge".into(),
            What::Ask { op, .. } => op.clone(),
        },
        was: serde_json::to_value(&wait.what).unwrap_or_default(),
        at: wait.at,
    }
}

/// Writes down something people should know.
pub(crate) fn note(tx: &Tx<'_>, here: &Here, what: &Note) -> Result<()> {
    let sql = "INSERT INTO notes (at, what) VALUES (?1, ?2)";
    run(tx, sql, &[&here.now, &serde_json::to_string(what)?])?;
    Ok(())
}
