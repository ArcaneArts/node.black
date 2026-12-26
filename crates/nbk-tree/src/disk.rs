//! The disk with the organization goes away, and comes back.
//!
//! Storage says so with every error, thousands of times if somebody goes on asking.
//! So the first one has the disk looked at. If it is gone, that is said once, to
//! whoever runs the server in the log and to everybody who asks in the answer.
//! Nothing that runs by itself tries anything until it is back.

use crate::{Inner, Tree, hold};
use nbk_core::Error;
use nbk_store::DiskIs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// What was seen counts for this long, so that a crowd of errors at one moment is
/// one look.
const FRESH: Duration = Duration::from_millis(100);

pub(crate) struct Watched {
    gone: AtomicBool,
    looked: Mutex<Option<Instant>>,
    /// The disk is back, and only a new start can use it.
    back: watch::Sender<bool>,
}

impl Watched {
    pub fn new() -> Self {
        Self {
            gone: AtomicBool::new(false),
            looked: Mutex::default(),
            back: watch::channel(false).0,
        }
    }

    /// Whether it was gone when somebody last looked.
    pub fn is_gone(&self) -> bool {
        self.gone.load(Ordering::SeqCst)
    }
}

/// What does not answer then.
const DISK: &str = "the disk of this server";

/// What people hear then: "the disk of this server is not answering". A device
/// tries again later and keeps what it has.
pub(crate) fn not_answering() -> Error {
    Error::Unavailable { what: DISK.into() }
}

/// Whoever hears of problems, without those that are only there because the disk is
/// gone. That was said, and work that had begun would say it once more for each.
pub(crate) fn without_echoes(
    trouble: Arc<dyn Fn(&str) + Send + Sync>,
) -> Arc<dyn Fn(&str) + Send + Sync> {
    let echo = not_answering().to_string();
    Arc::new(move |text| {
        if !text.contains(&echo) {
            trouble(text);
        }
    })
}

impl Inner {
    /// Something did not work that needs the disk. Looks whether that is why.
    pub fn is_the_disk_gone(&self) -> bool {
        let mut looked = hold(&self.disk.looked);
        if looked.is_none_or(|at| at.elapsed() >= FRESH) {
            self.look_at_disk();
            *looked = Some(Instant::now());
        }
        self.disk.is_gone()
    }

    /// Looks at the disk, and says so if it went away or came back.
    fn look_at_disk(&self) {
        match self.storage.disk() {
            DiskIs::There => {
                if self.disk.gone.swap(false, Ordering::SeqCst) {
                    (self.trouble)("the disk with this organization is back, and it goes on");
                }
            }
            DiskIs::Gone { why } => {
                if !self.disk.gone.swap(true, Ordering::SeqCst) {
                    (self.trouble)(&format!(
                        "the disk with this organization is gone ({why}). Nothing can be saved \
                         until it is back, and everybody who asks is told so"
                    ));
                }
            }
            DiskIs::Back => {
                self.disk.gone.store(true, Ordering::SeqCst);
                if !self.disk.back.send_replace(true) {
                    (self.trouble)(
                        "the disk with this organization was gone and is back. It has to be \
                         opened again",
                    );
                }
            }
        }
    }
}

impl Tree {
    /// Whether the disk is gone. Then nothing that runs by itself has anything to do.
    pub fn is_the_disk_gone(&self) -> bool {
        self.0.disk.is_gone()
    }

    /// Waits until the disk was gone and is back. Whatever was open there is of no use
    /// any more, so the program has to open the organization again.
    pub async fn until_the_disk_is_back(&self) {
        let mut back = self.0.disk.back.subscribe();
        if back.wait_for(|back| *back).await.is_err() {
            // The tree is gone, and with it whoever would say so.
            std::future::pending::<()>().await;
        }
    }

    /// Looks whether it is back, if it is gone.
    pub(crate) async fn wait_for_the_disk(&self) -> bool {
        if self.0.disk.is_gone() {
            let looked = self.wait(|tree, _| Ok(tree.is_the_disk_gone()));
            return looked.await.unwrap_or(true);
        }
        false
    }
}
