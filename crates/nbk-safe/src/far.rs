//! What makes a place far away bearable: reading more than was asked for, sending
//! while the next pack is filled, and asking several things at once.
//!
//! None of it changes what is true. A pack only counts as copied when the place said
//! that it has it, and a state is only written when that is so for all of them.

use crate::cache::Entry;
use crate::target::Target;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

/// How many things are asked at once. A bucket takes far more, and somebody's line at
/// home does not.
pub(crate) const AT_ONCE: usize = 4;
/// How many packs wait in memory until they are sent.
const WAITING: usize = 4;
/// How many bytes wait on the disk, while the folder of a repository is kept still.
const ON_DISK: u64 = 1 << 30;
/// How much is read for the first piece that somebody wants from a pack.
const AHEAD: usize = 1 << 20;
/// More than any pack is long.
const WHOLE: usize = 32 << 20;
/// How much of what was read is kept.
const KEPT: usize = 128 << 20;

fn hold<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does something for each of these, several at once, and gives the answers in order.
pub(crate) fn each<T: Sync, R: Send>(all: &[T], does: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut mine = Vec::new();
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(n) else {
                return mine;
            };
            mine.push((n, does(one)));
        }
    };
    let mut out = std::thread::scope(|scope| {
        let others: Vec<_> = (1..AT_ONCE.min(all.len()))
            .map(|_| scope.spawn(work))
            .collect();
        let mut out = work();
        for other in others {
            match other.join() {
                Ok(some) => out.extend(some),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        out
    });
    out.sort_unstable_by_key(|(n, _)| *n);
    out.into_iter().map(|(_, answer)| answer).collect()
}

/// Parts of packs that were read, so that a thousand pieces are not a thousand
/// questions. The first piece from a pack brings what is behind it along, and the
/// second one all of the pack.
#[derive(Default)]
pub(crate) struct Ahead(Mutex<Parts>);

#[derive(Default)]
struct Parts {
    /// The pack, where it begins, and the bytes. What was used last is at the end.
    all: VecDeque<(String, u64, Arc<Vec<u8>>)>,
    bytes: usize,
    /// Packs that somebody wanted something from.
    seen: HashSet<String>,
}

impl Parts {
    fn find(&mut self, pack: &str, from: u64, bytes: usize) -> Option<Vec<u8>> {
        let n = self.all.iter().position(|(its, start, part)| {
            let end = start + part.len() as u64;
            its == pack && *start <= from && from + bytes as u64 <= end
        })?;
        let found = self.all.remove(n)?;
        let at = (from - found.1) as usize;
        let out = found.2[at..at + bytes].to_vec();
        self.all.push_back(found);
        Some(out)
    }

    fn keep(&mut self, pack: &str, from: u64, part: Arc<Vec<u8>>) {
        self.bytes += part.len();
        self.all.push_back((pack.to_owned(), from, part));
        while self.bytes > KEPT
            && let Some((_, _, gone)) = self.all.pop_front()
        {
            self.bytes -= gone.len();
        }
    }
}

impl Ahead {
    pub fn get(&self, of: &dyn Target, pack: &str, from: u64, bytes: usize) -> Result<Vec<u8>> {
        let again = {
            let mut parts = hold(&self.0);
            if let Some(found) = parts.find(pack, from, bytes) {
                return Ok(found);
            }
            !parts.seen.insert(pack.to_owned())
        };
        let (start, many) = match again {
            true => (0, WHOLE),
            false => (from, bytes.max(AHEAD)),
        };
        let part = Arc::new(of.get(pack, start, many)?);
        let at = part.len().min((from - start) as usize);
        let end = part.len().min(at + bytes);
        let out = part[at..end].to_vec();
        hold(&self.0).keep(pack, start, part);
        Ok(out)
    }
}

/// A pack on its way.
struct Parcel {
    name: String,
    bytes: Held,
    entries: Vec<Entry>,
}

enum Held {
    Memory(Vec<u8>),
    Disk(PathBuf, u64),
}

/// A pack that is there now.
pub(crate) struct Sent {
    pub name: String,
    pub bytes: u64,
    pub entries: Vec<Entry>,
}

#[derive(Default)]
struct Line {
    waiting: VecDeque<Parcel>,
    under_way: usize,
    in_memory: usize,
    on_disk: u64,
    sent: Vec<Sent>,
    wrong: Option<Error>,
    /// Nobody waits for the rest.
    over: bool,
}

/// Sends packs while the next one is being filled.
pub(crate) struct Sending {
    line: Arc<(Mutex<Line>, Condvar)>,
    threads: Vec<JoinHandle<()>>,
    /// Where packs can wait, for as long as nobody may have to.
    spool: Option<PathBuf>,
    count: u64,
}

impl Sending {
    /// `spool` is a folder on this computer. What an earlier one left there is of no
    /// use to anybody.
    pub fn new(to: &Arc<dyn Target>, spool: Option<&Path>) -> Result<Self> {
        if let Some(spool) = spool {
            match std::fs::remove_dir_all(spool) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    return Err(Error::io(spool, &e));
                }
                _ => {}
            }
        }
        let line: Arc<(Mutex<Line>, Condvar)> = Arc::default();
        let thread = |_| {
            let (to, line) = (to.clone(), line.clone());
            std::thread::spawn(move || send(&*to, &line))
        };
        Ok(Self {
            threads: (0..AT_ONCE).map(thread).collect(),
            line,
            spool: spool.map(Path::to_owned),
            count: 0,
        })
    }

    /// Takes a pack. Waits if there are too many already. In a `hurry` it is put on
    /// the disk instead, because somebody waits for whoever calls this.
    pub fn put(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        entries: Vec<Entry>,
        hurry: bool,
    ) -> Result<()> {
        let (line, changed) = &*self.line;
        let long = bytes.len() as u64;
        let mut now = hold(line);
        let mut bytes = Some(bytes);
        let held = loop {
            if let Some(wrong) = &now.wrong {
                return Err(wrong.clone());
            }
            if now.in_memory < WAITING {
                now.in_memory += 1;
                break Held::Memory(bytes.take().unwrap_or_default());
            }
            if hurry
                && now.on_disk + long <= ON_DISK
                && let Some(spool) = &self.spool
            {
                self.count += 1;
                let file = spool.join(self.count.to_string());
                let write = std::fs::create_dir_all(spool)
                    .and_then(|()| std::fs::write(&file, bytes.as_deref().unwrap_or_default()));
                if write.is_ok() {
                    now.on_disk += long;
                    break Held::Disk(file, long);
                }
                // There is no room here. Then it takes as long as it takes.
                let _ = std::fs::remove_file(&file);
            }
            now = changed.wait(now).unwrap_or_else(PoisonError::into_inner);
        };
        now.waiting.push_back(Parcel {
            name,
            bytes: held,
            entries,
        });
        changed.notify_all();
        Ok(())
    }

    /// The packs that arrived since somebody last asked.
    pub fn sent(&self) -> Vec<Sent> {
        std::mem::take(&mut hold(&self.line.0).sent)
    }

    /// Waits until all of them are there, or one of them cannot be.
    pub fn wait(&self) -> Result<()> {
        let (line, changed) = &*self.line;
        let mut now = hold(line);
        while now.wrong.is_none() && (now.under_way > 0 || !now.waiting.is_empty()) {
            now = changed.wait(now).unwrap_or_else(PoisonError::into_inner);
        }
        now.wrong.clone().map_or(Ok(()), Err)
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        {
            let mut now = hold(&self.line.0);
            now.over = true;
            now.waiting.clear();
        }
        self.line.1.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        if let Some(spool) = &self.spool {
            let _ = std::fs::remove_dir_all(spool);
        }
    }
}

fn send(to: &dyn Target, (line, changed): &(Mutex<Line>, Condvar)) {
    loop {
        let parcel = {
            let mut now = hold(line);
            loop {
                if now.over {
                    return;
                }
                if now.wrong.is_none()
                    && let Some(parcel) = now.waiting.pop_front()
                {
                    now.under_way += 1;
                    break parcel;
                }
                now = changed.wait(now).unwrap_or_else(PoisonError::into_inner);
            }
        };
        let Parcel {
            name,
            bytes,
            entries,
        } = parcel;
        let (bytes, file) = match bytes {
            Held::Memory(bytes) => (Ok(bytes), None),
            Held::Disk(file, long) => {
                let read = std::fs::read(&file).map_err(|e| Error::io(&file, &e));
                (read, Some((file, long)))
            }
        };
        let put = || bytes.and_then(|bytes| to.put(&name, &bytes).map(|()| bytes.len() as u64));
        // Whoever waits for this one would wait forever.
        let put = std::panic::catch_unwind(AssertUnwindSafe(put));
        let put = put.unwrap_or_else(|_| Err(Error::Refused("sending it broke off".into())));
        let mut now = hold(line);
        now.under_way -= 1;
        match file {
            Some((file, long)) => {
                let _ = std::fs::remove_file(file);
                now.on_disk -= long;
            }
            None => now.in_memory -= 1,
        }
        match put {
            Ok(bytes) => now.sent.push(Sent {
                name,
                bytes,
                entries,
            }),
            Err(e) => now.wrong = now.wrong.take().or(Some(e)),
        }
        drop(now);
        changed.notify_all();
    }
}

/// Which of these names can really be found, although a list left them out.
pub(crate) fn still_there(of: &dyn Target, names: &[String]) -> Result<HashMap<String, bool>> {
    let asked = each(names, |name| match of.get(name, 0, 1) {
        Ok(_) => Ok(true),
        Err(Error::Missing { .. }) => Ok(false),
        Err(e) => Err(e),
    });
    names
        .iter()
        .zip(asked)
        .map(|(name, there)| Ok((name.clone(), there?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Listed;

    /// A place whose client has a mistake in it.
    struct Broken;

    impl Target for Broken {
        fn put(&self, name: &str, _: &[u8]) -> Result<()> {
            assert_ne!(name, "third", "this one breaks");
            Ok(())
        }
        fn get(&self, _: &str, _: u64, _: usize) -> Result<Vec<u8>> {
            Ok(vec![])
        }
        fn list(&self, _: &str) -> Result<Vec<Listed>> {
            Ok(vec![])
        }
        fn remove(&self, _: &str) -> Result<()> {
            Ok(())
        }
        fn place(&self) -> String {
            "here".into()
        }
    }

    #[test]
    fn a_mistake_while_sending_is_an_error_and_no_end() {
        let to: Arc<dyn Target> = Arc::new(Broken);
        let mut sending = Sending::new(&to, None).unwrap();
        for name in ["first", "second"] {
            sending.put(name.into(), vec![1], vec![], false).unwrap();
        }
        sending.wait().unwrap();
        assert_eq!(sending.sent().len(), 2);
        sending.put("third".into(), vec![1], vec![], false).unwrap();
        assert!(sending.wait().is_err());
        assert!(
            sending
                .put("fourth".into(), vec![1], vec![], false)
                .is_err()
        );
        assert_eq!(sending.sent().len(), 0);
    }

    #[test]
    fn answers_come_in_the_order_of_the_questions() {
        let all: Vec<u32> = (0..100).collect();
        assert_eq!(
            each(&all, |n| n * 2),
            (0..200).step_by(2).collect::<Vec<_>>()
        );
        assert_eq!(each(&[] as &[u32], |n| *n), Vec::<u32>::new());
    }
}
