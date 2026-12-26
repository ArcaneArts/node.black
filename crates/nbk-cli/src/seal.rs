//! `nbk seal`: encrypts the files of an organization from before that was done. The
//! server does the same by itself, while people work.

use crate::backup::Here;
use clap::Args;
use nbk_store::{Error, Sealed, SealedSoFar, Store};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The server does it for so long at once, and then looks after the backups.
const TURN: Duration = Duration::from_secs(20);
/// If something is in the way, such as a full disk, it tries again after this.
const AGAIN: Duration = Duration::from_secs(60 * 60);

/// Encrypts the files on disk of an organization from before that was done. A
/// server does that by itself, so this is for one that does not run.
#[derive(Args)]
pub struct Seal {
    #[command(flatten)]
    here: Here,
}

impl Seal {
    pub fn run(self) -> Result<(), String> {
        let store = match Store::open(&self.here.folder()?) {
            Ok(store) => store,
            Err(Error::InUse { .. }) => {
                println!(
                    "The server does that by itself, while people work. `nbk key` says whether \
                     it is done."
                );
                return Ok(());
            }
            Err(e) => return Err(e.to_string()),
        };
        let mut said = Instant::now();
        let mut tell = |done: &Sealed| {
            if said.elapsed() > Duration::from_secs(5) {
                said = Instant::now();
                println!("{} files so far", done.blobs);
            }
            true
        };
        // Nobody else writes anything now, so one round is all of them.
        let done = store.seal_older_files(&mut tell, &AtomicBool::new(false));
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
#[derive(Default)]
pub struct Sealing {
    so_far: Sealed,
    done: bool,
    /// Not before then.
    rests: Option<Instant>,
}

impl Sealing {
    /// Goes on, if there is anything to do. Once all of it is done, this says so in
    /// words for the Admins, one time.
    pub fn go_on(&mut self, store: &Store, stop: &AtomicBool) -> Option<String> {
        let rests = self.rests.is_some_and(|until| Instant::now() < until);
        if self.done || rests {
            return None;
        }
        match self.try_to(store, stop) {
            Ok(news) => news,
            Err(e) => {
                eprintln!("nbk: encrypting older files: {e}");
                self.rests = Some(Instant::now() + AGAIN);
                None
            }
        }
    }

    fn try_to(&mut self, store: &Store, stop: &AtomicBool) -> nbk_store::Result<Option<String>> {
        if store.sealed_so_far()? == SealedSoFar::Everything {
            self.done = true;
            return Ok(None);
        }
        let until = Instant::now() + TURN;
        let mut go_on = |_: &Sealed| !stop.load(Ordering::Relaxed) && Instant::now() < until;
        let done = store.seal_older_files(&mut go_on, stop)?;
        self.so_far.blobs += done.blobs;
        self.so_far.bytes += done.bytes;
        self.so_far.damaged = done.damaged;
        if done.stopped {
            return Ok(None);
        }
        // Damaged ones stay as they are, and are looked at again at the next start.
        self.done = true;
        eprintln!("nbk: {}", in_words(&self.so_far));
        Ok((self.so_far.blobs > 0).then(|| {
            "The files of this organization are encrypted on disk now. Nobody can read them \
             without its key, so keep a copy of the key somewhere else: Settings, Backups"
                .to_owned()
        }))
    }
}
