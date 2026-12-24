//! Passing notes on, and picking up what was left halfway.

use super::Store;
use crate::central::{self, Floor};
use crate::inside::NodeFile;
use crate::{Held, Result, Storage, hold};

impl Store {
    /// Finishes what was left halfway: passes on notes, and removes files of
    /// nodes that were half made or half removed.
    ///
    /// Only a mark allows a file to be removed. So if an older central database
    /// is put back, files it knows nothing about are left alone.
    pub(super) fn pick_up(&self) -> Result<()> {
        let mut done = Vec::new();
        for (node, in_the_tree) in self.central.read(central::marks)? {
            let picked_up = if in_the_tree {
                self.pick_up_notes(&node)
            } else {
                let file = self.files.alone(&node).remove();
                file.and_then(|()| self.remove_folder(&node))
            };
            // One damaged calendar must not keep everybody else out. Its mark
            // stays, so it is tried again next time.
            match picked_up {
                Ok(()) => done.push(node),
                Err(_) => drop(hold(&self.behind).entry(node).or_default()),
            }
        }
        if !done.is_empty() {
            passed!("everything left halfway is picked up");
            self.central
                .write(move |conn| central::clear_marks(conn, &done))?;
        }
        Ok(())
    }

    fn pick_up_notes(&self, node: &str) -> Result<()> {
        let mut alone = self.files.alone(node);
        if !alone.is_there()? && self.entry(node)?.inside.is_none() {
            // It was marked, and then the program died before making it.
            return Ok(());
        }
        let file = alone.open()?;
        self.pass_on(file, &[])?;
        if file.is_empty()? && self.entry(node)?.inside.is_none() {
            // It was made for a first change that never came.
            alone.remove()?;
        }
        Ok(())
    }

    /// Makes sure a node file is marked before it changes.
    pub(super) fn mark(&self, node: &str) -> Result<Floor> {
        if let Some(floor) = hold(&self.marked).get(node) {
            return Ok(*floor);
        }
        if broken!("does not mark a file before changing it") {
            return Ok(Floor::default());
        }
        let name = node.to_owned();
        let floor = self.central.write(move |conn| central::mark(conn, &name))?;
        passed!("a node file is marked");
        hold(&self.marked).insert(node.to_owned(), floor);
        Ok(floor)
    }

    /// Passes on every note in a node file that the central database has not
    /// heard. `held` are the blobs of the change that was just saved.
    pub(super) fn pass_on(&self, file: &NodeFile, held: &[Held]) -> Result<()> {
        // Somebody else may be passing on our note right now, along with
        // theirs. Then there is nothing left to do once they are done.
        let mut heard = hold(&file.heard);
        let passed = self.pass_on_after(file, *heard);
        match &passed {
            Ok(last) => {
                *heard = *last;
                hold(&self.behind).remove(&file.node);
            }
            Err(_) => {
                let mut behind = hold(&self.behind);
                let blobs = behind.entry(file.node.clone()).or_default();
                blobs.extend(held.iter().cloned());
            }
        }
        passed.map(drop)
    }

    fn pass_on_after(&self, file: &NodeFile, heard: i64) -> Result<i64> {
        let notes = file.notes(heard)?;
        let Some(last) = notes.last().map(|note| note.number) else {
            return Ok(heard);
        };
        let node = file.node.clone();
        self.central
            .write(move |conn| central::take(conn, &node, notes))?;
        passed!("a note is passed on");
        Ok(last)
    }

    /// Tries again for nodes whose notes could not be passed on earlier. Called
    /// after every change that did work, so things come right by themselves
    /// once there is room again.
    pub(super) fn catch_up(&self) -> Result<()> {
        let behind: Vec<String> = hold(&self.behind).keys().cloned().collect();
        let mut all = Ok(());
        for node in behind {
            let caught_up = self.files.get(&node).and_then(|f| self.pass_on(&f, &[]));
            all = all.and(caught_up);
        }
        all
    }
}
