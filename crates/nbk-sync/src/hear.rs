//! What the server tells us about nodes.

use crate::Result;
use crate::clash::{self, Here};
use crate::db::Tx;
use crate::nodes::{self, Keep, Node, find, parent_of, rebase};
use crate::older;
use crate::waiting::{self, What};
use nbk_core::{Entry, NodeId};
use rusqlite::Connection;

/// Whose doing a change is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum From {
    /// The answer to something this device sent.
    Us,
    /// Something we came across, whoever did it.
    Others,
    /// Something we look at for the first time, so it is no news.
    FirstLook,
}

/// Whether the device follows a node: it knows it, or everything in the folder
/// that it is in.
pub(crate) fn follows(conn: &Connection, entry: &Entry) -> Result<bool> {
    if find(conn, &entry.r#ref.node)?.is_some() {
        return Ok(true);
    }
    Ok(match parent_of(entry) {
        Some(parent) => find(conn, parent)?.is_some_and(|folder| folder.listed),
        None => false,
    })
}

/// Takes in what a node is on the server now.
pub(crate) fn tell(tx: &Tx<'_>, here: &Here, mut entry: Entry, from: From) -> Result<()> {
    let id = entry.r#ref.node.clone();
    if let Some(mark) = nodes::mark_of(&entry).cloned() {
        // From here on it is like any other hash: the same as long as the contents
        // are, and another one after that.
        entry.hash = Some(nodes::behind_mark(tx, &mark)?.unwrap_or(mark));
    }
    let old = find(tx, &id)?;
    // What we know of it is from before the server was put back.
    let unsure = old.as_ref().is_some_and(|node| node.before);
    if let Some(told) = old.as_ref().and_then(|node| node.told.as_ref())
        && *told == entry
        && !unsure
    {
        return Ok(());
    }
    // It exists, so it is not another one after all.
    let sql = "DELETE FROM alias WHERE id = ?1";
    crate::db::run(tx, sql, &[&id.as_str()])?;
    let known = old.is_some();
    let closed = entry.level.is_none();
    if closed && old.as_ref().is_some_and(|node| !node.is_closed()) {
        // Nobody can say what is in it by now, so it does not go with a folder that we
        // threw away.
        clash::spare_closed(tx, here, &id)?;
        clash::let_go(tx, here, &id)?;
    }
    let trashed = entry.trashed.is_some();
    let old = find(tx, &id)?;
    if old.is_none() && trashed && nodes::told_children(tx, &id)?.is_empty() {
        return Ok(());
    }
    let mut node = old.unwrap_or_else(|| {
        let parent = parent_of(&entry).cloned();
        Node::new(id.clone(), parent, "", "", entry.holds_nodes)
    });
    let before = node.told.take();
    let entry_is_here = node.parent.as_ref() == parent_of(&entry);
    if let Some(before) = &before {
        if before.rev > entry.rev && !closed && !unsure {
            // An answer that took longer than a newer one.
            return Ok(());
        }
        if !unsure {
            entry.inside = entry.inside.max(before.inside);
        }
    }
    node.before = false;
    node.told_at = tx.tick()?;
    let (mut ours, mut made) = (None, None);
    if unsure {
        if let Some(had) = &before {
            let bytes = had.bytes.unwrap_or_default();
            ours = had.hash.clone().map(|hash| (hash, bytes));
        } else {
            ours = older::made_there(tx, here, &id)?;
            made = ours.clone();
            if from == From::Us {
                // That can be the answer from a while ago, once more. Whatever became of
                // it since is in no list of changes that we get.
                nodes::todo(tx, "check", &id)?;
            }
        }
        if entry.holds_nodes {
            // No list of changes says what others put in it since.
            nodes::todo(tx, "look", &id)?;
            // If we threw it away, we never saw that. So it is news even if nobody ever
            // opened the folder here, and stays.
            let thrown = known && !nodes::is_live(tx, &id)?;
            node.listed |= thrown && !broken!("throws away what it does not know any more");
        }
        if older::has_records(tx, &id)? {
            nodes::todo(tx, "records", &id)?;
        }
    } else if known && before.is_none() {
        // We made it, and the answer got lost.
        made = older::made_there(tx, here, &id)?;
    }
    let waits = waiting::of_node(tx, &id)?;
    // If it is not what we made, somebody has changed it since.
    let changed = match (&before, made) {
        (Some(told), _) => told.hash != entry.hash,
        (None, Some((hash, _))) => entry.hash.as_ref() != Some(&hash),
        (None, None) => false,
    };
    // If the answer to our own change got lost, this is how we hear of it.
    let mut contents = waits.iter().filter_map(|wait| wait.contents());
    let waiting = contents.any(|(hash, _)| entry.hash.as_deref() == Some(hash));
    // An answer to something we did can also have what somebody else did a moment
    // before. Ours is what it already looked like here.
    let answered = from == From::Us && node.hash == entry.hash;
    let news = match known {
        true => changed && !waiting && !answered,
        false => from == From::Others,
    };
    // If we threw it away as well, it does not matter who was first.
    let by_us = from == From::Us || waits.iter().any(|w| matches!(w.what, What::Trash { .. }));
    if let Some(hash) = &entry.hash {
        crate::folder::put::note_version(tx, hash)?;
    }
    if before.as_ref().is_none_or(|_| changed) {
        node.since = entry.rev.unwrap_or(0);
    }
    if news {
        node.news = tx.tick()?;
    }
    // Something we were about to make is there, and in another folder than ours.
    let elsewhere = known && before.is_none() && from == From::Others && !entry_is_here;
    let was_in = before.as_ref().map(parent_of);
    let by_us_too = from == From::Us && node.parent.as_ref() == parent_of(&entry);
    let moved = was_in.is_some_and(|was| was != parent_of(&entry)) && !by_us_too || elsewhere;
    let was_trashed = before.as_ref().is_some_and(|told| told.trashed.is_some());
    node.told = Some(entry);
    if !rebase(tx, &mut node)? {
        return Ok(());
    }
    break_circle(tx, here, &id)?;
    if closed {
        // The server never says that something we can open is in there. Whatever we take to
        // be, we know from an answer that is older than this.
        for child in nodes::told_children(tx, &id)? {
            nodes::todo(tx, "check", &child)?;
        }
    }
    if trashed && !was_trashed && older::has_records(tx, &id)? {
        older::keep_records(tx, here, &id)?;
    }
    if unsure && trashed {
        // The same goes for everything in it.
        for child in nodes::told_children(tx, &id)? {
            nodes::todo(tx, "check", &child)?;
        }
    }
    if trashed && !was_trashed {
        if !by_us {
            clash::thrown_away(tx, here, &id)?;
        } else {
            thrown_away_by_us(tx, here, &id)?;
        }
    } else if (news || moved) && !trashed && !broken!("throws away what somebody else changed") {
        clash::spare(tx, here, &id, news)?;
    }
    // Not before, because what we threw away may stay after all.
    if let Some(ours) = ours.filter(|_| !closed && !was_trashed) {
        older::keep_ours(tx, here, &id, &ours)?;
    }
    if let Some(node) = find(tx, &id)?
        && let (Some(parent), Some(told)) = (node.told_parent(), &node.told)
        && !trashed
    {
        clash::make_way(tx, here, parent, &told.name)?;
        if find(tx, parent)?.is_none() {
            // It was moved to a folder we did not know. If that is thrown away one
            // day, this goes with it.
            nodes::todo(tx, "check", parent)?;
        }
    }
    nodes::settle(tx, &id)
}

/// Our own trash went through. Whatever was in there and could not be sent
/// before is set aside.
fn thrown_away_by_us(tx: &Tx<'_>, here: &Here, node: &NodeId) -> Result<()> {
    clash::skip_all(tx, here, node)?;
    for id in nodes::below(tx, node)? {
        for wait in waiting::of_node(tx, &id)? {
            clash::set_aside(tx, here, &wait)?;
        }
    }
    Ok(())
}

/// Whether folders ended up inside each other, because two people moved one into
/// the other from two sides.
fn goes_in_circles(conn: &Connection, node: &NodeId) -> Result<bool> {
    let way = nodes::way_up(conn, node)?;
    let top = way.last().and_then(|top| top.parent.as_ref());
    Ok(top.is_some_and(|parent| way.iter().any(|node| node.id == *parent)))
}

/// Makes sure that no folder ends up inside itself. This can happen whenever something
/// is in another place than before, and that is also the case after a move of ours was
/// taken back.
pub(crate) fn break_circle(tx: &Tx<'_>, here: &Here, node: &NodeId) -> Result<()> {
    if goes_in_circles(tx, node)? {
        believe_the_way(tx, here, node)?;
        undo_circle(tx, here, node)?;
    }
    Ok(())
}

/// Two folders changed places on the server, and we have only heard of one yet. What the
/// server said with it about the folders around it is newer than what we knew of them.
fn believe_the_way(tx: &Tx<'_>, here: &Here, node: &NodeId) -> Result<()> {
    let told = find(tx, node)?.and_then(|node| node.told);
    let way = told.map(|told| told.above).unwrap_or_default();
    for (at, crumb) in way.iter().enumerate() {
        let above = &crumb.r#ref.node;
        let Some(mut node) = find(tx, above)? else {
            continue;
        };
        let now = way[..at].last().map(|above| &above.r#ref.node);
        let Some(told) = node.told.as_mut().filter(|told| parent_of(told) != now) else {
            continue;
        };
        // Only where it is. Everything else that we know of it is as old as before.
        told.above = way[..at].to_vec();
        let name = told.name.clone();
        rebase(tx, &mut node)?;
        clash::spare(tx, here, above, false)?;
        if let Some(folder) = now {
            clash::make_way(tx, here, folder, &name)?;
        }
        nodes::settle(tx, above)?;
        nodes::todo(tx, "check", above)?;
    }
    Ok(())
}

/// Takes back our own moves on the circle. The server was first, and it would
/// refuse them.
fn undo_circle(tx: &Tx<'_>, here: &Here, node: &NodeId) -> Result<()> {
    for above in nodes::way_up(tx, node)? {
        for wait in waiting::of_node(tx, &above.id)? {
            if matches!(wait.what, What::Move { .. }) && goes_in_circles(tx, node)? {
                let why = format!("{} would be inside itself", above.name);
                clash::refuse(tx, here, &wait, nbk_core::Error::refused(why))?;
            }
        }
    }
    Ok(())
}

/// Forgets what is gone on the server and waits for nothing.
pub(crate) fn sweep(tx: &Tx<'_>) -> Result<()> {
    let sql = "SELECT id FROM nodes WHERE gone = 1
               AND NOT EXISTS (SELECT 1 FROM waiting WHERE waiting.node = nodes.id)";
    for id in crate::db::all(tx, sql, &[], |r| crate::db::id(r, 0))? {
        let ids = nodes::below(tx, &id)?;
        let mut waits = false;
        for id in &ids {
            // It may be only here, see `older`.
            waits |= find(tx, id)?.is_some_and(|node| node.before);
            waits |= older::has_records(tx, id)?;
            waits |= !waiting::of_node(tx, id)?.is_empty() || !waiting::into(tx, id)?.is_empty();
            // Somebody can still put something in it on the disk, and then it comes back.
            waits |= crate::folder::is_on_disk(tx, id)?;
        }
        if waits {
            continue;
        }
        for id in ids {
            // Whatever is told to be elsewhere is not in there.
            let node = find(tx, &id)?;
            if node.is_some_and(|node| node.told.is_some()) {
                nodes::forget(tx, &id)?;
            }
        }
    }
    Ok(())
}

/// Somebody opened a node here, so it is kept from now on.
pub(crate) fn use_node(tx: &Tx<'_>, id: &NodeId) -> Result<()> {
    if let Some(mut node) = find(tx, id)? {
        node.used = tx.tick()?;
        node.store(tx)?;
        if node.keep == Keep::Online {
            nodes::settle(tx, id)?;
        }
    }
    Ok(())
}
