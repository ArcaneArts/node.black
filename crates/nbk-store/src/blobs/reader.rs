use super::Hash;
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};

/// Reads a file and checks its hash on the way. Reaching the end of a damaged
/// file is an error.
pub(super) struct Checked<R> {
    from: R,
    seen: Sha256,
    expected: Hash,
}

impl<R: Read> Checked<R> {
    pub fn new(from: R, expected: Hash) -> Self {
        let seen = Sha256::new();
        Self {
            from,
            seen,
            expected,
        }
    }
}

impl<R: Read> Read for Checked<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(into)?;
        self.seen.update(&into[..read]);
        if read == 0 && !into.is_empty() {
            let found = Hash::from(self.seen.clone());
            if found != self.expected {
                let why = format!("blob {} is damaged, it now has {found}", self.expected);
                return Err(io::Error::new(io::ErrorKind::InvalidData, why));
            }
        }
        Ok(read)
    }
}

/// Reads until somebody wants it to stop. Then every read is an error.
pub(super) struct Until<'a, R> {
    from: R,
    stop: &'a AtomicBool,
    stopped: bool,
}

impl<'a, R> Until<'a, R> {
    pub fn new(from: R, stop: &'a AtomicBool) -> Self {
        Self {
            from,
            stop,
            stopped: false,
        }
    }

    /// Whether that is why it ended.
    pub fn stopped(&self) -> bool {
        self.stopped
    }
}

impl<R: Read> Read for Until<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            self.stopped = true;
            return Err(io::Error::other("somebody wanted it to stop"));
        }
        self.from.read(into)
    }
}
