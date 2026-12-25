//! Nodes with a file of their own: making them, saving inside them and removing
//! them. Each touches two files, in an order that can be picked up from
//! anywhere.

use super::Store;
use crate::central::{self, Begun, Mark};
use crate::inside::NodeFile;
use crate::types::*;
use crate::{Error, Held, Result, Storage, hold};
use nbk_driver::Undo;

impl Store {
    /// Removes what an earlier node with this ID left on disk, if that could not
    /// be done when it was deleted. A new one would take it over.
    ///
    /// Only with a mark to say that it may go. See [`Self::pick_up`].
    pub(super) fn clear_leftovers(&self, node: &str) -> Result<()> {
        let folder = self.folders.join(node);
        let has_folder = folder.try_exists();
        let has_folder = has_folder.map_err(|e| Error::io(&folder, &e))?;
        if !has_folder && !self.files.is_there(node)? {
            return Ok(());
        }
        // Nobody can make or remove the node from here on.
        let mut alone = self.files.alone(node);
        let mark = self.central.read(|conn| central::mark_of(conn, node))?;
        match mark {
            Some(Mark::Used) => return Ok(()), // Whoever makes the node will say so.
            Some(Mark::Making) => self.remove_half_made(&mut alone)?,
            Some(Mark::Gone) if !self.looks.may_go(node) => {
                let why = format!("what the last node {node} left is only removed after a backup");
                return Err(Error::refused(why));
            }
            Some(Mark::Gone) => {
                alone.remove()?;
                self.remove_folder(node)?;
            }
            None => {}
        }
        if alone.is_there()? || folder.is_dir() {
            let why = format!("node {node} has a file or folder already, and nothing says why");
            return Err(Error::refused(why));
        }
        Ok(())
    }

    pub(super) fn create_with_file(&self, create: Create) -> Result<Saved> {
        let mut alone = self.files.alone(&create.id);
        let there = alone.is_there()?;
        let new = create.clone();
        let begun = self
            .central
            .write(move |conn| central::begin(conn, &new, there))?;
        let again = match begun {
            Begun::Before(saved) => return Ok(saved),
            Begun::Marked { again } => again,
        };
        passed!("a new node is marked");
        if again {
            alone.remove()?;
        }
        let file = alone.make()?;
        let first = first_save(&create);
        let notes = file.save(first).and_then(|_| file.notes(0));
        let notes = match notes {
            Ok(notes) => notes,
            Err(e) => {
                // Nothing mentions the file yet. If this fails too, the mark
                // has it removed at the next start.
                let _ = alone.remove();
                return Err(e);
            }
        };
        passed!("a new node's file is filled");
        let last = notes.last().map_or(0, |note| note.number);
        let (id, held) = (create.id.clone(), create.blobs.clone());
        let seal = self.seal.clone();
        let created = self
            .central
            .write(move |conn| central::create(conn, create, Some(notes), &seal));
        match &created {
            Ok(saved) if !saved.repeated => {
                *hold(&alone.open()?.heard) = Some(last);
                hold(&self.met).insert(id.clone());
                hold(&self.marked).insert(id);
            }
            // Someone else made it first, or it cannot be made. Not after an
            // error from the disk: then the node may still turn up after a
            // crash, and it must not be without its file.
            Ok(_) => drop(alone.remove()),
            Err(e) if e.is_refusal() => drop(alone.remove()),
            Err(_) => alone.close(),
        }
        let_go(held, created.as_ref().err());
        created
    }

    pub(super) fn save_inside(&self, save: Save) -> Result<Saved> {
        self.mark(&save.node)?;
        let held = save.blobs.clone();
        let file = match self.file(&save.node) {
            Err(Error::Missing { .. }) if self.entry(&save.node)?.inside.is_none() => {
                return self.save_first(save);
            }
            file => file?,
        };
        let (node, request) = (save.node.clone(), save.by.request.clone());
        match file.save(save) {
            Ok((saved, changed)) => {
                passed!("a change is in its node file");
                self.show(&file, &held, saved, changed, request)
            }
            Err(e) => {
                let_go(held, Some(&e));
                drop(file);
                self.remove_if_unused(&node);
                Err(e)
            }
        }
    }

    /// Passes on the note about a change that is safe in its node file. If that
    /// does not work the change still counts, so it is not an error for whoever
    /// made it.
    fn show(
        &self,
        file: &NodeFile,
        held: &[Held],
        mut saved: Saved,
        changed: bool,
        request: Option<String>,
    ) -> Result<Saved> {
        let passed_on = self.pass_on(file, held);
        saved.shown = passed_on.is_ok();
        let mut in_doubt = hold(&self.in_doubt);
        if in_doubt.contains(&saved.node) {
            passed_on?;
            in_doubt.remove(&saved.node);
        }
        drop(in_doubt);
        let number = self.central.read(|conn| match &request {
            Some(request) => Ok(central::changed_by_request(conn, request)?.pop()),
            None if changed => central::change_of(conn, &saved.node, saved.rev),
            None => Ok(None),
        });
        saved.change = number.unwrap_or_default();
        Ok(saved)
    }

    /// The answer a request got, without doing anything.
    pub(super) fn first_answer(&self, node: &str, request: &str) -> Result<Option<Saved>> {
        let by = By {
            request: Some(request.to_owned()),
            ..By::default()
        };
        if let Some(saved) = self.central.read(|conn| central::first_answer(conn, &by))? {
            return Ok(Some(saved));
        }
        let found = self.inside(node, |file| file.answered(request))?;
        let Some(mut saved) = found else {
            return Ok(None);
        };
        self.central.read(|conn| {
            saved.change = central::changed_by_request(conn, request)?.pop();
            let heard = central::entry(conn, node)?.inside;
            saved.shown = heard.is_some_and(|heard| heard >= saved.rev);
            Ok(Some(saved))
        })
    }

    /// Makes the file of a node that had none, with the first change in it.
    fn save_first(&self, save: Save) -> Result<Saved> {
        let mut alone = self.files.alone(&save.node);
        // Nobody can make or remove it from here on, so ask again.
        let expected = self.entry(&save.node)?.inside.is_some();
        let made = match (expected, alone.is_there()?) {
            (true, _) => Ok(()),
            (false, false) => alone.make().map(drop),
            (false, true) => alone.open_new().map(drop),
        };
        let made = made.and_then(|()| self.meet(alone.open()?));
        if let Err(e) = made {
            drop(alone);
            self.remove_if_unused(&save.node);
            return Err(e);
        }

        let held = save.blobs.clone();
        let (node, request) = (save.node.clone(), save.by.request.clone());
        let saved = alone.open()?.save(save);
        match saved {
            Ok((saved, changed)) => {
                passed!("a first change is in its new file");
                self.show(alone.open()?, &held, saved, changed, request)
            }
            Err(e) => {
                let_go(held, Some(&e));
                drop(alone);
                self.remove_if_unused(&node);
                Err(e)
            }
        }
    }

    /// Removes a node, its file and its folder.
    pub(super) fn delete_all(&self, delete: Delete) -> Result<Saved> {
        let (node, by) = (delete.node.clone(), delete.by.clone());
        let before = || self.central.read(|conn| central::first_answer(conn, &by));
        if let Some(before) = before()? {
            return Ok(before);
        }
        self.entry(&node)?;
        let mut alone = self.files.alone(&node);
        // Again, now that nobody else can be at it. If the same request got here
        // first, whatever is on disk may be of a new node with the same ID.
        if let Some(before) = before()? {
            return Ok(before);
        }
        self.entry(&node)?;
        let has_file = alone.is_there()?;
        let on_disk = has_file || self.folders.join(&node).is_dir();
        if has_file {
            match alone.open().and_then(|file| self.pass_on(file, &[])) {
                // It has nothing to say any more, and may still be deleted.
                Err(Error::Damaged { file, .. }) if file.ends_with(&format!("{node}.db")) => {}
                passed => passed?,
            }
        }
        if broken!("removes a file before its node") {
            alone.remove()?;
            passed!("a file is gone before its node");
        }
        let saved = self
            .central
            .write(move |conn| central::delete(conn, delete, on_disk));
        let saved = saved.inspect_err(|e| {
            if !e.is_refusal() {
                hold(&self.in_doubt).insert(node.clone());
            }
        })?;
        if saved.repeated {
            return Ok(saved);
        }
        passed!("a node is removed from the tree");
        // The node is gone, which is what was asked. If the rest cannot be
        // removed now, the mark has that done at the next start.
        if on_disk && self.looks.may_go(&node) {
            let _ = alone.remove();
            let _ = self.remove_folder(&node);
        }
        hold(&self.marked).remove(&node);
        hold(&self.behind).remove(&node);
        Ok(saved)
    }
}

/// Ends the hold on blobs, now that a change was saved or refused.
///
/// Not after an error from the disk. Then the change may still turn up when the
/// store is next opened, so its blobs stay held for as long as this program
/// runs.
pub(super) fn let_go(held: Vec<Held>, wrong: Option<&Error>) {
    if wrong.is_some_and(|e| !e.is_refusal()) {
        std::mem::forget(held);
    }
}

/// What goes in the file of a new node. The request is remembered with the node
/// and not in its file, because a second try would come with another ID.
fn first_save(create: &Create) -> Save {
    Save {
        node: create.id.clone(),
        kind: create.kind.clone(),
        by: By {
            request: None,
            ..create.by.clone()
        },
        base: Base::Whole(0),
        runner: None,
        woken: None,
        outcome: create.outcome.clone(),
        blobs: create.blobs.clone(),
        // Told together with the node being made.
        tell: vec![],
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    }
}
