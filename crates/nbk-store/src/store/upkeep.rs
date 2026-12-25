//! Logs, and keeping things tidy.

use super::Store;
use crate::types::Cleaned;
use crate::{Error, Result, central, hold};
use std::sync::atomic::Ordering;

/// So many changes later, whoever makes the next one takes the lines to the
/// logs. Until then they are just as safe in the central database.
const ENOUGH: u64 = 200;
/// Lines taken to the logs in one go.
const LINES: usize = 1000;

impl Store {
    /// After every change that worked: things that can wait, and that must not
    /// turn the change into an error.
    pub(super) fn after_a_change(&self) {
        let _ = self.catch_up();
        if self.unlogged.fetch_add(1, Ordering::Relaxed) + 1 >= ENOUGH {
            let _ = self.log();
        }
    }

    /// Takes waiting lines from the central database to the logs.
    ///
    /// They are removed here only once they are safely there. If the program
    /// dies in between, they are taken again and the logs skip them.
    pub(super) fn log(&self) -> Result<()> {
        let _one_at_a_time = hold(&self.logging);
        self.unlogged.store(0, Ordering::Relaxed);
        loop {
            let lines = self.central.read(|conn| central::waiting(conn, LINES))?;
            let Some(last) = lines.last().map(|(number, _)| *number) else {
                return Ok(());
            };
            self.logs.add(lines)?;
            self.central
                .write(move |conn| central::logged(conn, last))?;
            passed!("lines are gone from the central database");
        }
    }

    /// Writes down who opened what.
    pub(super) fn write_visits(&self) -> Result<()> {
        self.logs
            .write_visits(|node| self.central.read(|conn| central::above(conn, node)))
    }

    pub(super) fn keep_tidy(&self) -> Result<()> {
        // One thing going wrong does not keep the others from being done.
        let caught_up = self.catch_up();
        let logged = self.log();
        let visits = self.write_visits();
        self.files.close_idle();
        caught_up.and(logged).and(visits)
    }

    /// Removes blobs that nothing mentions. That is certain only if everything
    /// that mentions blobs has been heard, so it stops at anything unheard.
    pub(super) fn remove_unused_blobs(&self) -> Result<Cleaned> {
        // Only from before this call. Whoever saves something from here on holds
        // its blobs until it has been heard.
        self.catch_up()?;
        // In this order: a node is marked before its file is made, and a mark
        // stays until the next start.
        let files = self.files.on_disk()?;
        let known = self.central.read(central::with_file)?;
        if let Some(node) = files.iter().find(|node| !known.contains(*node)) {
            let why = format!(
                "node {node} has a file and is not in the tree. An older central database may \
                 have been put back. Blobs that only this file mentions would be removed."
            );
            return Err(Error::refused(why));
        }
        passed!("everybody was heard");
        let mentioned = |hash| self.central.read(|conn| central::mentions(conn, hash));
        self.blobs.clean_up(mentioned)
    }
}
