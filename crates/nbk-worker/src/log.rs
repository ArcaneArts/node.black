//! What happened on this computer, for whoever owns it: `log.jsonl`. The server has
//! a list of its own. This one is here so that nobody has to believe it.

use nbk_link::words::{Open, tidy};
use serde_json::json;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// When it is this large, it begins again. The one before is kept.
const LARGEST: u64 = 8 << 20;

/// The log.
#[derive(Debug, Clone)]
pub struct Log(PathBuf);

impl Log {
    /// In the folder of the program.
    pub fn new(home: &crate::Home) -> Self {
        Self(home.path().join("log.jsonl"))
    }

    /// Writes down what somebody asked for, and what came of it.
    pub fn write(&self, open: &Open, came: &str) {
        let at = SystemTime::now().duration_since(UNIX_EPOCH);
        let line = json!({
            "at": at.map_or(0, |at| at.as_millis() as u64),
            "what": tidy(&open.what),
            "who": tidy(&open.who.handle),
            "id": tidy(&open.who.id),
            "came": tidy(came),
        });
        if std::fs::metadata(&self.0).is_ok_and(|file| file.len() > LARGEST) {
            let _ = std::fs::rename(&self.0, self.0.with_extension("old.jsonl"));
        }
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        // In one piece, so that two at once do not mix. A full disk is no reason
        // to stop working.
        let _ = options
            .open(&self.0)
            .and_then(|mut file| file.write_all(format!("{line}\n").as_bytes()));
    }
}
