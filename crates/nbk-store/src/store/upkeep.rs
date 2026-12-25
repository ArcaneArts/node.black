//! Logs, and keeping things tidy.

use super::Store;
use crate::logs::Failed;
use crate::types::Cleaned;
use crate::{Error, Result, central, hold};
use rusqlite::Connection;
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
    ///
    /// Lines for a month that cannot be written stay, and that month is returned.
    pub(super) fn log(&self) -> Result<Failed> {
        let _one_at_a_time = hold(&self.logging);
        self.unlogged.store(0, Ordering::Relaxed);
        let (mut failed, mut after) = (Failed::new(), 0);
        loop {
            let read = |conn: &Connection| central::waiting(conn, after, LINES);
            let lines = self.central.read(read)?;
            let Some(last) = lines.last().map(|(number, _)| *number) else {
                return Ok(failed);
            };
            after = last;
            let safe = self.logs.add(lines, &mut failed);
            if !safe.is_empty() {
                self.central
                    .write(move |conn| central::logged(conn, &safe))?;
                passed!("lines are gone from the central database");
            }
        }
    }

    /// Writes down who opened what.
    pub(super) fn write_visits(&self) -> Result<Failed> {
        self.logs
            .write_visits(|node| self.central.read(|conn| central::above(conn, node)))
    }

    pub(super) fn keep_tidy(&self) -> Result<()> {
        // One thing going wrong does not keep the others from being done.
        let caught_up = self.catch_up();
        let logged = self.log().and_then(first);
        let visits = self.write_visits().and_then(first);
        let reached = self.write_reached();
        self.files.close_idle();
        caught_up.and(logged).and(visits).and(reached)
    }

    /// Removes blobs that nothing mentions. That is certain only if everything
    /// that mentions blobs has been heard, so it stops at anything unheard.
    pub(super) fn remove_unused_blobs(&self) -> Result<Cleaned> {
        let _nobody_looks = self.looks.clean();
        self.write_reached()?;
        if self.is_older()? {
            let why = "org.db is older than the files around it, so a backup of it was put back. \
                       Files it does not know may be all that is left of something, and nothing \
                       is removed until somebody says that they may go.";
            return Err(Error::refused(why));
        }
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
        // It may know all nodes, and not everything that is in their files.
        for node in &files {
            self.hear_of_blobs(node)?;
        }
        // Only what was saved before this call. Whoever saves something from here
        // on holds its blobs until it has been heard.
        self.catch_up()?;
        passed!("everybody was heard");
        let mentioned = |hash| self.central.read(|conn| central::mentions(conn, hash));
        self.blobs.clean_up(mentioned)
    }
}

/// The first thing that went wrong, if anything did.
fn first(failed: Failed) -> Result<()> {
    failed.into_values().next().map_or(Ok(()), Err)
}
