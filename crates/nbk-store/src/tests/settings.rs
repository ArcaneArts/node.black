//! Every connection the store opens, with its settings read back from SQLite.

use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

/// A connection's file and what SQLite says about how it saves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub file: String,
    pub journal: String,
    pub synchronous: i64,
    pub full: i64,
    pub full_checkpoint: i64,
}

static ALL: Mutex<Vec<Opened>> = Mutex::new(Vec::new());

pub fn remember(conn: &Connection) {
    let number = |name| conn.pragma_query_value(None, name, |r| r.get(0)).unwrap();
    let opened = Opened {
        file: conn.path().unwrap().to_owned(),
        journal: conn
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .unwrap(),
        synchronous: number("synchronous"),
        full: number("fullfsync"),
        full_checkpoint: number("checkpoint_fullfsync"),
    };
    ALL.lock().unwrap().push(opened);
}

/// All connections ever opened to files in a folder. Fails if one of them
/// would let a change be confirmed before it is on disk.
pub fn all_safe(folder: &Path) -> Vec<Opened> {
    let folder = folder.to_str().unwrap();
    let mut all = ALL.lock().unwrap().clone();
    all.retain(|o| o.file.contains(folder));
    for o in &all {
        assert_eq!(o.journal, "wal", "{o:?}");
        assert_eq!(o.synchronous, 2, "2 is FULL: {o:?}");
        assert_eq!((o.full, o.full_checkpoint), (1, 1), "{o:?}");
    }
    all
}
