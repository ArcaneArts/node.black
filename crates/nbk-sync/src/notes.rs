use crate::Result;
use crate::db::{Tx, all, run};
use nbk_core::{NodeId, Time};
use nbk_driver::Value;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// Something people should know. It stays until somebody has read it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "note", rename_all = "snake_case")]
pub enum Note {
    /// Contents were changed here and elsewhere. Both are there, side by side.
    BothKept {
        /// The node that has what came from elsewhere.
        node: NodeId,
        /// What it is called.
        name: String,
        /// What the version from this device is called now.
        fresh: String,
    },
    /// Something was thrown away here and changed elsewhere, so it is still
    /// there.
    Spared {
        /// What.
        node: NodeId,
        /// What it is called.
        name: String,
    },
    /// Work of yours that has no place any more. It stays on this device until
    /// somebody removes this note.
    Kept {
        /// Why.
        #[serde(default)]
        why: NoPlace,
        /// Where it was.
        name: String,
        /// Its contents, for [`Device::kept`](crate::Device::kept).
        hash: String,
        /// How big it is.
        bytes: u64,
        /// When it was written, by the clock of this device.
        at: Time,
    },
    /// The server said no to a change, and it was taken back.
    Refused {
        /// What it was about.
        node: Option<NodeId>,
        /// What that is called.
        name: String,
        /// What was done, as the operation is called.
        did: String,
        /// Why it was refused.
        why: nbk_core::Error,
        /// All of it, so nothing has to be typed again.
        was: Value,
        /// When it was done, by the clock of this device.
        at: Time,
    },
}

/// Why something has no place any more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoPlace {
    /// What it belongs to is gone, or you cannot open it any more.
    #[default]
    Gone,
    /// It belongs to something that is closed to others, and somebody else changed
    /// that too or threw it away. A copy beside it would be open to everybody who can
    /// open the folder, so it is up to you where it goes.
    Closed,
    /// The server was put back from a backup that does not have it, and you may not
    /// put it back yourself, or not without showing it to others.
    Restored,
}

/// All notes, oldest first, by number.
pub(crate) fn list(conn: &Connection) -> Result<Vec<(i64, Note)>> {
    all(conn, "SELECT id, what FROM notes ORDER BY id", &[], |r| {
        Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?)?))
    })
}

/// Forgets a note.
pub(crate) fn remove(tx: &Tx<'_>, id: i64) -> Result<()> {
    run(tx, "DELETE FROM notes WHERE id = ?1", &[&id])?;
    Ok(())
}
