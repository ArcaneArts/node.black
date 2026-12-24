use super::Hash;
use crate::hold;
use nbk_driver::Blob;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A blob that is safely stored and that nothing mentions yet.
///
/// Cleaning up leaves it alone for as long as this exists, so keep it until the
/// change that mentions the blob has been saved. If the program dies this is
/// gone, and so is the change that was going to mention it.
#[derive(Debug, Clone)]
pub struct Held {
    blob: Blob,
    label: String,
    hold: Arc<Hold>,
}

impl Held {
    pub(super) fn new(blob: Blob, label: &str, hold: Hold) -> Self {
        Self {
            blob,
            label: label.to_owned(),
            hold: Arc::new(hold),
        }
    }
    /// The blob, to mention in a change.
    pub fn blob(&self) -> &Blob {
        &self.blob
    }
    /// What its bytes are counted under.
    pub fn label(&self) -> &str {
        &self.label
    }
    pub(crate) fn hash(&self) -> Hash {
        self.hold.hash
    }
}

/// How often each blob is held right now.
#[derive(Debug, Default)]
pub(super) struct Holds(Mutex<HashMap<Hash, usize>>);

/// One hold on a blob, until it is dropped.
#[derive(Debug)]
pub(super) struct Hold {
    hash: Hash,
    all: Arc<Holds>,
}

impl Holds {
    pub fn take(self: &Arc<Self>, hash: Hash) -> Hold {
        *hold(&self.0).entry(hash).or_default() += 1;
        let all = self.clone();
        Hold { hash, all }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut all = hold(&self.all.0);
        if let Some(times) = all.get_mut(&self.hash) {
            *times -= 1;
            if *times == 0 {
                all.remove(&self.hash);
            }
        }
    }
}
