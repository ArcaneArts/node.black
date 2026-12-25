//! Small copies that were made already. A list of photos asks for the same ones
//! again and again, and making one takes a process and a large picture in
//! memory.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// How many bytes of them are kept. Most are 20 to 60 KB.
const MOST: usize = 32 << 20;

/// Which picture it is a copy of. Two with the same bytes share one, and a
/// picture that changes gets a new one.
pub(crate) type Of = [u8; 32];

pub(crate) fn of(picture: &[u8]) -> Of {
    Sha256::digest(picture).into()
}

/// The copies there are. Clones share them.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept(Arc<Mutex<Copies>>);

#[derive(Debug, Default)]
struct Copies {
    /// Each with when it was last asked for.
    all: HashMap<Of, (u64, Vec<u8>)>,
    bytes: usize,
    now: u64,
}

impl Kept {
    pub fn get(&self, of: &Of) -> Option<Vec<u8>> {
        let mut copies = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        copies.now += 1;
        let now = copies.now;
        let (last, bytes) = copies.all.get_mut(of)?;
        *last = now;
        Some(bytes.clone())
    }

    /// Keeps one, and lets go of those that nobody asked for the longest.
    pub fn put(&self, of: Of, small: &[u8]) {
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
            let Some(oldest) = oldest.map(|(of, _)| *of) else {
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
    use super::{Kept, MOST, of};

    #[test]
    fn the_ones_nobody_asks_for_go_first() {
        let kept = Kept::default();
        let third = vec![0; MOST / 3];
        let [a, b, c, d] = [b"a", b"b", b"c", b"d"].map(|name| of(name));
        for one in [a, b, c] {
            kept.put(one, &third);
        }
        assert!(kept.get(&a).is_some());
        kept.put(d, &third);
        assert_eq!(
            [a, b, c, d].map(|one| kept.get(&one).is_some()),
            [true, false, true, true]
        );
        // The same one twice counts once.
        kept.put(d, &third);
        assert!(kept.get(&a).is_some() && kept.get(&c).is_some());
        // One that is larger than everything is not kept, and moves nothing.
        kept.put(b, &vec![0; MOST + 1]);
        assert!(kept.get(&b).is_none() && kept.get(&a).is_some());
    }
}
