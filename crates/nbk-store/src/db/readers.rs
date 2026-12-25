use super::{IfMissing, connect};
use crate::disk::Flush;
use crate::{Result, hold};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

/// Connections that only look. Opened when needed, up to a limit, because each
/// one takes two of the files a program may have open.
pub(super) struct Readers {
    path: PathBuf,
    max: usize,
    flush: Flush,
    state: Mutex<State>,
    back: Condvar,
}

#[derive(Default)]
struct State {
    idle: Vec<Connection>,
    /// How many places are taken, idle ones included.
    open: usize,
}

/// One place among the readers. Given back when dropped, together with the
/// connection if there still is one.
struct Place<'a> {
    of: &'a Readers,
    conn: Option<Connection>,
}

impl Readers {
    pub fn new(path: &Path, max: usize, flush: Flush) -> Self {
        Self {
            path: path.to_owned(),
            max: max.max(1),
            flush,
            state: Mutex::default(),
            back: Condvar::new(),
        }
    }

    pub fn read<T>(&self, look: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut place = self.wait_for_a_place();
        let mut conn = match place.conn.take() {
            Some(conn) => conn,
            None => self.connect()?,
        };
        // In a transaction, so all of it is answered from the same moment.
        let moment = conn.transaction()?;
        let seen = look(&moment);
        moment.finish()?;
        place.conn = Some(conn);
        seen
    }

    fn connect(&self) -> Result<Connection> {
        let conn = connect::open(&self.path, IfMissing::Fail)?;
        connect::prepare(&conn, self.flush)?;
        conn.pragma_update(None, "query_only", true)?;
        Ok(conn)
    }

    fn wait_for_a_place(&self) -> Place<'_> {
        let mut state = hold(&self.state);
        while state.idle.is_empty() && state.open >= self.max {
            state = self
                .back
                .wait(state)
                .unwrap_or_else(|broken| broken.into_inner());
        }
        let conn = state.idle.pop();
        if conn.is_none() {
            state.open += 1;
        }
        Place { of: self, conn }
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let mut state = hold(&self.of.state);
        match self.conn.take() {
            Some(conn) => state.idle.push(conn),
            None => state.open -= 1,
        }
        drop(state);
        self.of.back.notify_one();
    }
}
