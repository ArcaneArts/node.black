//! What the desktop app remembers for itself, in one small file.

use nbk_core::Time;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// What is remembered.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// Where folders that are always synced stand, if somebody chose another place.
    pub root: Option<PathBuf>,
    /// When a pause ends by itself. Without it, a pause lasts until somebody ends it.
    pub resumes: Option<Time>,
    /// What a notice was shown for already.
    pub told: Vec<String>,
    /// Who was asked what should always be on this computer. Nobody is asked twice.
    pub asked: Vec<String>,
    /// Whether this computer and others in the same network pass files to each other. They do
    /// as long as nobody chose anything.
    pub direct: Option<bool>,
}

/// How long to pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pause {
    /// For an hour.
    Hour,
    /// Until eight in the morning.
    Morning,
    /// Until somebody goes on.
    Open,
}

impl Pause {
    /// When it ends. `minutes` is how far the day is, by the clock on the wall.
    pub fn ends(self, now: Time, minutes: u16) -> Option<Time> {
        const MINUTE: Time = 60_000;
        const DAY: Time = 24 * 60;
        let until_eight = (8 * 60 - Time::from(minutes)).rem_euclid(DAY);
        match self {
            Self::Hour => Some(now + 60 * MINUTE),
            Self::Morning if until_eight == 0 => Some(now + DAY * MINUTE),
            Self::Morning => Some(now + until_eight * MINUTE),
            Self::Open => None,
        }
    }
}

impl Kept {
    /// Reads it. A file that is not there, or makes no sense, is the same as a new one: nothing in
    /// it is worth not starting for.
    pub fn read(file: &Path) -> Self {
        let read = |bytes: Vec<u8>| serde_json::from_slice(&bytes).ok();
        fs::read(file).ok().and_then(read).unwrap_or_default()
    }

    /// Writes it, whole or not at all.
    pub fn write(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        let mut to = fs::File::create(&new)?;
        to.write_all(&serde_json::to_vec_pretty(self)?)?;
        to.sync_all()?;
        fs::rename(&new, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_there_again_and_a_broken_file_is_a_new_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("deeper/desktop.json");
        assert_eq!(Kept::read(&file), Kept::default());
        let kept = Kept {
            resumes: Some(5),
            told: vec!["a".into()],
            ..Kept::default()
        };
        kept.write(&file).unwrap();
        kept.write(&file).unwrap();
        assert_eq!(Kept::read(&file), kept);
        fs::write(&file, "{ half").unwrap();
        assert_eq!(Kept::read(&file), Kept::default());
        // From a newer version, with something in it that we do not know.
        fs::write(&file, r#"{"resumes": 7, "moon": true}"#).unwrap();
        assert_eq!(Kept::read(&file).resumes, Some(7));
    }

    #[test]
    fn a_pause_ends_when_it_says() {
        let hour = 3_600_000;
        assert_eq!(Pause::Hour.ends(0, 0), Some(hour));
        assert_eq!(Pause::Morning.ends(0, 23 * 60), Some(9 * hour));
        assert_eq!(Pause::Morning.ends(0, 7 * 60), Some(hour));
        assert_eq!(Pause::Morning.ends(0, 8 * 60), Some(24 * hour));
        assert_eq!(Pause::Open.ends(0, 0), None);
    }
}
