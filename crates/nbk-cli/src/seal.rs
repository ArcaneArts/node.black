//! `nbk seal`: encrypts the files of an organization from before that was done.
//! Beside a server that runs, the server does it, while people work.

use crate::backup::Here;
use clap::Args;
use nbk_store::{Error, Sealed, SealedSoFar, Store};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// While this file is in the folder of the organization, somebody waits for the
/// server to begin.
const ASKED: &str = "seal";
/// The server does it for so long at once, and then looks after the backups.
const TURN: Duration = Duration::from_secs(20);

/// Encrypts the files on disk that are not yet. New organizations never need this.
#[derive(Args)]
pub struct Seal {
    #[command(flatten)]
    here: Here,
}

impl Seal {
    pub fn run(self) -> Result<(), String> {
        let folder = self.here.folder()?;
        let store = match Store::open(&folder) {
            Ok(store) => store,
            Err(Error::InUse { .. }) => {
                let asked = folder.join(ASKED);
                let wrote = std::fs::write(&asked, "");
                wrote.map_err(|e| format!("{}: {e}", asked.display()))?;
                println!(
                    "The server encrypts them from now on, while people work. It says so when it \
                     is done."
                );
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        };
        let mut said = Instant::now();
        let done = store.seal_older_files(&mut |done| {
            if said.elapsed() > Duration::from_secs(5) {
                said = Instant::now();
                println!("{} files so far", done.blobs);
            }
            true
        });
        println!("{}", in_words(&done.map_err(|e| e.to_string())?));
        Ok(())
    }
}

fn in_words(done: &Sealed) -> String {
    let mut text = match done.blobs {
        0 => "Every file was encrypted already.".to_owned(),
        1 => "1 file was encrypted.".to_owned(),
        many => format!("{many} files were encrypted."),
    };
    if !done.damaged.is_empty() {
        text = format!(
            "{text} {} are damaged and stay as they are. A backup may have them: {}",
            done.damaged.len(),
            done.damaged.join(", ")
        );
    }
    text
}

/// What the server does about it, a while at a time.
pub struct Sealing {
    asked: PathBuf,
    so_far: Sealed,
    /// Nothing more to do, as long as nobody asks.
    rests: bool,
}

impl Sealing {
    pub fn new(folder: &Path) -> Self {
        Self {
            asked: folder.join(ASKED),
            so_far: Sealed::default(),
            rests: false,
        }
    }

    /// Goes on, if somebody asked for it at any time and it is not done.
    pub fn go_on(&mut self, store: &Store, stop: &AtomicBool) {
        let asked = self.asked.exists();
        if self.rests && !asked {
            return;
        }
        if let Err(e) = self.try_to(store, stop, asked) {
            eprintln!("nbk: encrypting older files: {e}");
            // Until somebody asks again, or the next start.
            self.rests = true;
        }
        if asked {
            // Only now: the store remembers it from here on.
            let _ = std::fs::remove_file(&self.asked);
        }
    }

    fn try_to(&mut self, store: &Store, stop: &AtomicBool, asked: bool) -> nbk_store::Result<()> {
        let begun = store.sealed_so_far()? == SealedSoFar::NewOnes;
        if !begun && !asked {
            self.rests = true;
            return Ok(());
        }
        let until = Instant::now() + TURN;
        let done = store
            .seal_older_files(&mut |_| !stop.load(Ordering::Relaxed) && Instant::now() < until)?;
        self.so_far.blobs += done.blobs;
        self.so_far.bytes += done.bytes;
        self.so_far.damaged = done.damaged;
        self.rests = !done.stopped;
        if self.rests {
            eprintln!("nbk: {}", in_words(&self.so_far));
            self.so_far = Sealed::default();
        }
        Ok(())
    }
}
