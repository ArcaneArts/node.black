//! The hashes of the pieces of a file.
//!
//! The store knows the hash of all of it. That is only of use at the end, and
//! somebody who gives something wrong could waste twenty gigabytes until then. So a
//! file is read once, and what comes out is remembered for as long as there is room.
//! It is handed out while it is still being read, which is faster than any network.

use crate::hold;
use nbk_core::{Bytes, PieceList};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, watch};

/// How long each piece is. A device that gives something wrong costs one of them.
pub const PIECE: u64 = 4 << 20;
/// How much is read at once.
const PART: usize = 256 << 10;
/// How many are remembered. Each takes about a hundred bytes.
const MOST: usize = 500_000;
/// How many go out at once.
const PAGE: usize = 4096;
/// How many files are read at the same time.
const READS: usize = 2;
/// How long to wait for the next one.
const PATIENCE: Duration = Duration::from_secs(10);
/// After this long without anybody who wants to know, reading stops.
const NOBODY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    /// There are more to come.
    Read,
    /// That was all of it.
    Done,
    /// It could not be read, or nobody wanted to know.
    Broken,
}

struct List {
    hashes: Mutex<Vec<String>>,
    /// Rings with every new one.
    is: watch::Sender<Is>,
    asked: Mutex<Instant>,
}

pub(crate) struct Lists {
    all: Mutex<HashMap<String, Arc<List>>>,
    turns: Arc<Semaphore>,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            all: Mutex::default(),
            turns: Arc::new(Semaphore::new(READS)),
        }
    }
}

impl Lists {
    /// Whether somebody has to bring the contents.
    pub fn is_missing(&self, hash: &str) -> bool {
        !hold(&self.all).contains_key(hash)
    }

    /// Reads contents of `long` bytes, unless that is going on already.
    pub fn begin(&self, hash: &str, long: u64, bytes: Bytes) {
        let list = {
            let mut all = hold(&self.all);
            if all.contains_key(hash) {
                return;
            }
            make_room(&mut all);
            let list = Arc::new(List {
                hashes: Mutex::default(),
                is: watch::Sender::new(Is::Read),
                asked: Mutex::new(Instant::now()),
            });
            all.insert(hash.to_owned(), list.clone());
            list
        };
        let turns = self.turns.clone();
        tokio::spawn(async move {
            let _turn = turns.acquire_owned().await;
            let reading = list.clone();
            let read = tokio::task::spawn_blocking(move || reading.read(long, bytes));
            let is = read.await.unwrap_or(Is::Broken);
            list.is.send_replace(is);
        });
    }

    /// What comes after so many, once there is something. Nothing if nobody reads it.
    pub async fn after(&self, hash: &str, after: u64) -> Option<PieceList> {
        let list = hold(&self.all).get(hash).cloned()?;
        let mut is = list.is.subscribe();
        let after = usize::try_from(after).ok()?;
        let until = tokio::time::Instant::now() + PATIENCE;
        loop {
            *hold(&list.asked) = Instant::now();
            let now = *is.borrow_and_update();
            let (hashes, more) = {
                let all = hold(&list.hashes);
                let end = all.len().min(after.saturating_add(PAGE));
                let some = all.get(after..end).unwrap_or_default().to_vec();
                (some, end < all.len() || now == Is::Read)
            };
            if now == Is::Broken {
                // The next one who asks lets it be read again.
                hold(&self.all).remove(hash);
                return None;
            }
            if !hashes.is_empty() || !more {
                return Some(PieceList { hashes, more });
            }
            if tokio::time::timeout_at(until, is.changed()).await.is_err() {
                return Some(PieceList { hashes, more });
            }
        }
    }
}

/// Forgets those that nobody asked about for the longest time.
fn make_room(all: &mut HashMap<String, Arc<List>>) {
    while all
        .values()
        .map(|one| hold(&one.hashes).len())
        .sum::<usize>()
        >= MOST
    {
        let oldest = all.iter().min_by_key(|(_, one)| *hold(&one.asked));
        let Some(oldest) = oldest.map(|(hash, _)| hash.clone()) else {
            return;
        };
        all.remove(&oldest);
    }
}

impl List {
    fn read(&self, long: u64, mut from: Bytes) -> Is {
        let mut part = vec![0; PART];
        let mut left = long;
        while left > 0 {
            if hold(&self.asked).elapsed() > NOBODY {
                return Is::Broken;
            }
            let mut hasher = Sha256::new();
            let mut piece = PIECE.min(left);
            left -= piece;
            while piece > 0 {
                let most = PART.min(usize::try_from(piece).unwrap_or(PART));
                match from.read(&mut part[..most]) {
                    Ok(0) => return Is::Broken,
                    Ok(read) => {
                        hasher.update(&part[..read]);
                        piece -= read as u64;
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => return Is::Broken,
                }
            }
            hold(&self.hashes).push(crate::hex(&hasher.finalize()));
            self.is.send_replace(Is::Read);
        }
        // Damage is only noticed at the end of reading.
        match from.read(&mut part) {
            Ok(0) => Is::Done,
            _ => Is::Broken,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn film(long: usize) -> Vec<u8> {
        (0..long).map(|i| (i * 31 % 251) as u8).collect()
    }

    async fn all(lists: &Lists, hash: &str) -> Option<Vec<String>> {
        let mut out = Vec::new();
        loop {
            let next = lists.after(hash, out.len() as u64).await?;
            out.extend(next.hashes);
            if !next.more {
                return Some(out);
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn every_piece_has_its_hash() {
        let piece = PIECE as usize;
        for long in [1, piece, piece + 1, 3 * piece] {
            let (lists, film) = (Lists::default(), film(long));
            assert!(lists.is_missing("x"));
            lists.begin(
                "x",
                long as u64,
                Box::new(std::io::Cursor::new(film.clone())),
            );
            assert!(!lists.is_missing("x"));
            let hashes = all(&lists, "x").await.unwrap();
            let wanted = film.chunks(piece);
            let wanted: Vec<_> = wanted.map(|it| crate::hex(&Sha256::digest(it))).collect();
            assert_eq!(hashes, wanted, "{long}");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn what_cannot_be_read_is_tried_again_the_next_time() {
        struct Ends(u64);
        impl Read for Ends {
            fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
                if self.0 == 0 {
                    return Err(std::io::ErrorKind::InvalidData.into());
                }
                let read = (into.len() as u64).min(self.0);
                self.0 -= read;
                Ok(read as usize)
            }
        }
        let lists = Lists::default();
        lists.begin("x", 3 * PIECE, Box::new(Ends(PIECE + 5)));
        assert_eq!(all(&lists, "x").await, None);
        assert!(lists.is_missing("x"));
        assert_eq!(lists.after("x", 0).await, None);
    }
}
