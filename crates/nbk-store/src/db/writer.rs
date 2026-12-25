//! One writer per file, and one trip to the disk for everyone who is waiting.
//!
//! There is no thread behind this. Whoever wants to write joins the queue. If
//! nobody is writing, they take the whole queue, save it in one go and tell the
//! others. While they wait for the disk a new queue forms, so the busier it
//! gets, the more changes share one flush.

use crate::disk::Flush;
use crate::{Error, Result, hold};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

pub(super) struct Writer {
    queue: Mutex<Queue>,
    changed: Condvar,
    file: Mutex<File>,
}

#[derive(Default)]
struct Queue {
    waiting: Vec<Box<dyn Job>>,
    /// Somebody is writing.
    taken: bool,
}

struct File {
    conn: Connection,
    folder: PathBuf,
    flush: Flush,
    /// The file's name and its log's name are safe from losing power.
    named: bool,
}

/// One change in the queue.
trait Job: Send {
    /// Does the work. An error means none of it is kept.
    fn run(&mut self, conn: &Connection) -> Result<()>;
    /// Passes on the result, or the error that took everything down.
    fn answer(&mut self, failed: Option<&Error>);
}

type Answer<T> = Arc<Mutex<Option<Result<T>>>>;

struct Task<F, T> {
    work: Option<F>,
    result: Option<Result<T>>,
    answer: Answer<T>,
}

impl<T, F> Job for Task<F, T>
where
    T: Send,
    F: FnOnce(&Connection) -> Result<T> + Send,
{
    fn run(&mut self, conn: &Connection) -> Result<()> {
        let result = self.work.take().ok_or(Error::Interrupted)?(conn);
        let kept = result.as_ref().map(|_| ()).map_err(Error::clone);
        self.result = Some(result);
        kept
    }

    fn answer(&mut self, failed: Option<&Error>) {
        let result = self.result.take().unwrap_or(Err(Error::Interrupted));
        // A refusal counts for nothing either if the rest was not saved. It may
        // be about a change that was never made.
        let result = failed.map_or(result, |e| Err(e.clone()));
        *hold(&self.answer) = Some(result);
    }
}

impl<F, T> Drop for Task<F, T> {
    /// If a bug ended the write, whoever waits for this still gets an answer.
    fn drop(&mut self) {
        hold(&self.answer).get_or_insert(Err(Error::Interrupted));
    }
}

/// The turn to write. Passed on when dropped, even in a panic.
struct Turn<'a>(&'a Writer);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        hold(&self.0.queue).taken = false;
        self.0.changed.notify_all();
    }
}

impl Writer {
    pub fn new(conn: Connection, path: &Path, flush: Flush) -> Self {
        let folder = path.parent().unwrap_or(Path::new(".")).to_owned();
        Self {
            queue: Mutex::default(),
            changed: Condvar::new(),
            file: Mutex::new(File {
                conn,
                folder,
                flush,
                named: false,
            }),
        }
    }

    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        hold(&self.queue).waiting.len()
    }

    #[cfg(test)]
    pub fn save_late(&self) {
        hold(&self.file).save_late();
    }

    pub fn write<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let answer = Answer::default();
        let mut queue = hold(&self.queue);
        queue.waiting.push(Box::new(Task {
            work: Some(work),
            result: None,
            answer: answer.clone(),
        }));
        loop {
            // Not `if let` on the lock itself, which would hold it too long.
            let ready = hold(&answer).take();
            if let Some(result) = ready {
                return result;
            }
            if queue.taken {
                queue = self
                    .changed
                    .wait(queue)
                    .unwrap_or_else(|broken| broken.into_inner());
                continue;
            }
            queue.taken = true;
            let mut group = std::mem::take(&mut queue.waiting);
            drop(queue);
            let turn = Turn(self);
            let failed = hold(&self.file).save(&mut group).err();
            for job in &mut group {
                job.answer(failed.as_ref());
            }
            drop(group);
            drop(turn);
            queue = hold(&self.queue);
        }
    }
}

impl File {
    /// Saves a whole group or none of it. Only when this returns `Ok` is
    /// anything on disk, and only then may anyone be told.
    fn save(&mut self, group: &mut [Box<dyn Job>]) -> Result<()> {
        #[cfg(test)]
        self.save_late();
        if !self.conn.is_autocommit() {
            // Left behind by a panic or a failed write.
            self.conn.execute_batch("ROLLBACK")?;
        }
        self.name_it()?;
        let saved = self.try_to_save(group);
        if saved.is_err() && !self.conn.is_autocommit() {
            // If this fails as well, the next group starts by trying again.
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        saved
    }

    fn try_to_save(&self, group: &mut [Box<dyn Job>]) -> Result<()> {
        let conn = &self.conn;
        step!("begin a write");
        conn.execute_batch("BEGIN IMMEDIATE")?;
        for job in group {
            conn.execute_batch("SAVEPOINT one")?;
            let kept = job.run(conn);
            if conn.is_autocommit() {
                // SQLite gave up on the whole group, as it may when the disk is
                // full. Everyone in it gets the reason.
                return Err(kept.err().unwrap_or(Error::Interrupted));
            }
            conn.execute_batch(match kept {
                Ok(()) => "RELEASE one",
                Err(_) => "ROLLBACK TO one; RELEASE one",
            })?;
        }
        if broken!("confirms before saving") {
            return Ok(());
        }
        step!("flush a write");
        conn.execute_batch("COMMIT")?;
        passed!("a write is on disk");
        Ok(())
    }

    /// Only for a store that is broken on purpose: saves what somebody was told
    /// is saved.
    #[cfg(test)]
    fn save_late(&self) {
        if broken!("confirms before saving") && !self.conn.is_autocommit() {
            passed!("a change is confirmed and not saved");
            self.conn.execute_batch("COMMIT").unwrap();
        }
    }

    /// Before the first write, makes sure the names of the file and its log
    /// survive losing power.
    ///
    /// SQLite flushes the folder of a new log too, but with an ordinary flush,
    /// which on macOS stops at the disk's cache, and it ignores errors. See
    /// `unixSync` in its `os_unix.c`.
    fn name_it(&mut self) -> Result<()> {
        if !self.named {
            // Any read makes SQLite create the log, if it is not there yet.
            let _: u32 = self
                .conn
                .pragma_query_value(None, "schema_version", |row| row.get(0))?;
            step!("flush the folder of a file");
            self.flush.folder(&self.folder)?;
            self.named = true;
        }
        Ok(())
    }
}
