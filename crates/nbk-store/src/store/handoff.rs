//! Passing notes on, and picking up what was left halfway.

use super::Store;
use crate::central::{self, Mark};
use crate::inside::{Alone, Lease, NodeFile};
use crate::{Error, Held, Result, Storage, hold};
use rusqlite::Connection;

impl Store {
    /// Finishes what was left halfway: passes on notes, and removes files of
    /// nodes that were half made or half removed.
    ///
    /// Only a mark allows a file to be removed. So if an older central database
    /// is put back, files it knows nothing about are left alone.
    pub(super) fn pick_up(&self) -> Result<()> {
        let mut done = Vec::new();
        for (node, mark) in self.central.read(central::marks)? {
            let picked_up = match mark {
                Mark::Used => self.pick_up_notes(&node),
                Mark::Making => self.remove_half_made(&mut self.files.alone(&node)),
                Mark::Gone => {
                    let file = self.files.alone(&node).remove();
                    file.and_then(|()| self.remove_folder(&node))
                }
            };
            // One damaged calendar must not keep everybody else out. Its mark
            // stays, so it is tried again next time.
            match picked_up {
                Ok(()) => done.push(node),
                Err(_) if mark == Mark::Gone => {}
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
        if self.entry(node)?.inside.is_none() {
            // The program may have died before it was made, or halfway.
            self.remove_unused(&mut alone, node)?;
            if !alone.is_there()? {
                return Ok(());
            }
        }
        self.pass_on(alone.open()?, &[])
    }

    /// Removes a node file that was made for a first change that never came.
    fn remove_unused(&self, alone: &mut Alone<'_>, node: &str) -> Result<()> {
        let expected = self.entry(node)?.inside.is_some();
        if !expected && alone.is_there()? && alone.open_new()?.noted()? == 0 {
            alone.remove()?;
        }
        Ok(())
    }

    /// Removes the file of a node that was being made. Nobody was told that the
    /// node is there, so nobody can miss it.
    ///
    /// Unless the mark is from a backup that was made at that very moment. Then
    /// the node was made after all, and the file is the only copy of what is in
    /// it. It stays, and nothing explains it from here on.
    pub(super) fn remove_half_made(&self, alone: &mut Alone<'_>) -> Result<()> {
        if alone.is_there()? && !self.is_older()? && alone.open_new()?.noted()? <= 1 {
            alone.remove()?;
        }
        Ok(())
    }

    /// The same after a save that did not work out. If it cannot be done now, the
    /// mark has to outlive this program, so that the next start does it.
    pub(super) fn remove_if_unused(&self, node: &str) {
        let removed = self.entry(node).and_then(|entry| match entry.inside {
            Some(_) => Ok(()),
            None => self.remove_unused(&mut self.files.alone(node), node),
        });
        if removed.is_err() {
            hold(&self.marked).remove(node);
        }
    }

    /// Makes sure a node file is marked before it changes.
    pub(super) fn mark(&self, node: &str) -> Result<()> {
        if hold(&self.marked).contains(node) || broken!("does not mark a file before changing it") {
            return Ok(());
        }
        let name = node.to_owned();
        self.central.write(move |conn| central::mark(conn, &name))?;
        passed!("a node file is marked");
        hold(&self.marked).insert(node.to_owned());
        Ok(())
    }

    /// A node's file, compared with the central database.
    pub(super) fn file(&self, node: &str) -> Result<Lease<'_>> {
        let file = self.files.get(node)?;
        self.meet(&file)?;
        Ok(file)
    }

    /// Compares a file that was just opened with the central database, because an
    /// older copy of either may have been put back.
    pub(super) fn meet(&self, file: &NodeFile) -> Result<()> {
        if hold(&file.heard).is_some() {
            return Ok(());
        }
        let passed = self.pass_on(file, &[]);
        // That notes could not be passed on can wait. That the two do not agree
        // cannot.
        match *hold(&file.heard) {
            Some(_) => Ok(()),
            None => passed,
        }
    }

    /// Makes sure that the central database knows every blob a node's file
    /// mentions. Looks at the blobs themselves: if a file from another day is put
    /// back, all numbers can be the same on both sides, and nothing looks wrong.
    ///
    /// Once since the store was opened is enough, because nobody puts back a copy
    /// while it is open.
    pub(super) fn hear_of_blobs(&self, node: &str) -> Result<()> {
        if hold(&self.met).contains(node) {
            return Ok(());
        }
        match self.file(node).and_then(|file| self.compare_blobs(&file)) {
            Err(Error::NotFound { .. } | Error::Missing { .. })
                if !self.entry(node).is_ok_and(|entry| entry.inside.is_some()) =>
            {
                Ok(()) // It was deleted just now, or it is only half made.
            }
            met => met,
        }
    }

    fn compare_blobs(&self, file: &NodeFile) -> Result<()> {
        let node = file.node.clone();
        let blobs = file.blobs()?;
        let missing = |conn: &Connection| central::not_attached(conn, &node, &blobs);
        let missing = self.central.read(missing)?;
        if !missing.is_empty() {
            let name = node.clone();
            self.central
                .write(move |conn| central::attach(conn, &name, &missing))?;
            passed!("the central database is told of blobs it missed");
        }
        hold(&self.met).insert(node);
        Ok(())
    }

    /// Passes on every note in a node file that the central database has not
    /// heard. `held` are the blobs of the change that was just saved.
    pub(super) fn pass_on(&self, file: &NodeFile, held: &[Held]) -> Result<()> {
        // Somebody else may be passing on our note right now, along with
        // theirs. Then there is nothing left to do once they are done.
        let mut heard = hold(&file.heard);
        let from = match *heard {
            Some(from) => Ok(from),
            None => self.settle(file).inspect(|told| *heard = Some(*told)),
        };
        let passed = from.and_then(|from| self.pass_on_after(file, from));
        match &passed {
            Ok(last) => {
                *heard = Some(*last);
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

    /// Settles any difference with the central database that waiting notes do not
    /// explain. Returns the last note that was heard.
    fn settle(&self, file: &NodeFile) -> Result<i64> {
        let node = file.node.clone();
        let mut heard = self.central.read(|conn| central::heard(conn, &node))?;
        if let Some(note) = file.meet(heard)? {
            heard.told = note.number;
            self.central
                .write(move |conn| central::take(conn, &node, vec![note]))?;
            passed!("an older central database is told what it missed");
        }
        if broken!("counts a repeated note twice") {
            return Ok(0);
        }
        Ok(heard.told)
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
            let file = self.files.get(&node);
            let caught_up = file.and_then(|file| self.pass_on(&file, &[]));
            all = all.and(caught_up);
        }
        all
    }
}
