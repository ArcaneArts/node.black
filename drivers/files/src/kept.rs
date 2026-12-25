//! Small copies that were made already. A list of photos asks for the same ones
//! again and again, and making one takes a process and a large picture in
//! memory. Also copies of pictures that a browser cannot show.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// How many bytes of them are kept. Most are 20 to 60 KB, and those that take the
/// place of a picture 1 to 3 MB.
const MOST: usize = 96 << 20;

/// The copies there are. Clones share them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept(Arc<Mutex<Copies>>);

#[derive(Debug, Default)]
struct Copies {
    /// By the hash of the picture and the size of the copy, each with when it was
    /// last asked for.
    all: HashMap<String, (u64, Vec<u8>)>,
    bytes: usize,
    now: u64,
}

impl Kept {
    pub fn get(&self, of: &str) -> Option<Vec<u8>> {
        let mut copies = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        copies.now += 1;
        let now = copies.now;
        let (last, bytes) = copies.all.get_mut(of)?;
        *last = now;
        Some(bytes.clone())
    }

    /// Keeps one, and lets go of those that nobody asked for the longest.
    pub fn put(&self, of: String, small: &[u8]) {
        if small.len() > MOST {
            return;
        }
        let mut copies = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        copies.now += 1;
        let one = (copies.now, small.to_vec());
        copies.bytes += small.len();
        if let Some((_, before)) = copies.all.insert(of, one) {
            copies.bytes -= before.len();
        }
        while copies.bytes > MOST {
            let oldest = copies.all.iter().min_by_key(|(_, (last, _))| *last);
            let Some(oldest) = oldest.map(|(of, _)| of.clone()) else {
                break;
            };
            if let Some((_, gone)) = copies.all.remove(&oldest) {
                copies.bytes -= gone.len();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Kept, MOST};

    #[test]
    fn the_ones_nobody_asks_for_go_first() {
        let kept = Kept::default();
        let third = vec![0; MOST / 3];
        for one in ["a", "b", "c"] {
            kept.put(one.into(), &third);
        }
        assert!(kept.get("a").is_some());
        kept.put("d".into(), &third);
        assert_eq!(
            ["a", "b", "c", "d"].map(|one| kept.get(one).is_some()),
            [true, false, true, true]
        );
        // The same one twice counts once.
        kept.put("d".into(), &third);
        assert!(kept.get("a").is_some() && kept.get("c").is_some());
        // One that is larger than everything is not kept, and moves nothing.
        kept.put("b".into(), &vec![0; MOST + 1]);
        assert!(kept.get("b").is_none() && kept.get("a").is_some());
    }
}
