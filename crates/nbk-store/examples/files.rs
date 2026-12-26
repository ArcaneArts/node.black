//! Measures what encrypting the files on disk costs: the same work in a store that
//! seals them and in one from before that, taking turns, so that whatever else the
//! computer does hits both. Then it switches the older one over while somebody works
//! in it.
//!
//! ```text
//! cargo run --release -p nbk-store --example files -- <new folder> [small files]
//! ```

use nbk_store::*;
use std::error::Error as Any;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

type Done<T = ()> = std::result::Result<T, Box<dyn Any + Send + Sync>>;

const GB: u64 = 1 << 30;
const SMALL: usize = 8_000;
const JUMPS: u64 = 400;
const WRITERS: usize = 8;

/// Bytes that no disk can make smaller, and different ones for each seed.
struct Noise {
    state: u64,
    left: u64,
}

impl Noise {
    fn new(seed: u64, long: u64) -> Self {
        Self {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            left: long,
        }
    }
    fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }
}

impl Read for Noise {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let long = into
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        for eight in into[..long].chunks_mut(8) {
            let bytes = self.next().to_le_bytes();
            eight.copy_from_slice(&bytes[..eight.len()]);
        }
        self.left -= long as u64;
        Ok(long)
    }
}

struct Side {
    name: &'static str,
    store: Store,
    film: Option<Held>,
    small: Vec<Held>,
}

/// A store as it was before files were sealed. The key it gets is not used yet.
fn older(folder: &Path) -> Done<Store> {
    drop(Store::open(folder)?);
    let conn = rusqlite::Connection::open(folder.join("org.db"))?;
    conn.execute("UPDATE about SET sealed = 0, key_mark = NULL", [])?;
    drop(conn);
    Ok(Store::open(folder)?)
}

fn read_all(store: &Store, held: &Held) -> Done<u64> {
    let mut from = store.read_blob(&held.blob().id)?;
    let mut part = vec![0; 256 * 1024];
    let mut all = 0;
    loop {
        match from.read(&mut part)? {
            0 => return Ok(all),
            read => all += read as u64,
        }
    }
}

fn typical(times: &mut [Duration]) -> (Duration, Duration) {
    times.sort_unstable();
    (times[times.len() / 2], times[times.len() * 99 / 100])
}

fn main() -> Done {
    let mut args = std::env::args().skip(1);
    let folder = args.next().ok_or("say in which folder")?;
    let count: usize = args.next().map_or(Ok(20_000), |n| n.parse())?;
    let folder = Path::new(&folder);
    let mut sides = [
        Side {
            name: "open",
            store: older(&folder.join("open"))?,
            film: None,
            small: vec![],
        },
        Side {
            name: "sealed",
            store: Store::open(&folder.join("sealed"))?,
            film: None,
            small: vec![],
        },
    ];
    for round in 0..2 {
        for side in &mut sides {
            let began = Instant::now();
            let held = side
                .store
                .put_blob("files", &mut Noise::new(7 + round, GB))?;
            let wrote = began.elapsed();
            let began = Instant::now();
            assert_eq!(read_all(&side.store, &held)?, GB);
            let read = began.elapsed();
            println!(
                "{}: 1 GB written in {wrote:.2?}, read in {read:.2?}",
                side.name
            );
            side.film = Some(held);
        }
    }
    let began = Instant::now();
    std::io::copy(&mut Noise::new(1, GB), &mut std::io::sink())?;
    println!(
        "(of writing, {:.2?} is making up the bytes)",
        began.elapsed()
    );

    for side in &sides {
        let film = side.film.as_ref().ok_or("no film")?;
        let mut places = Noise::new(3, 0);
        let (mut first, mut second) = (Vec::new(), Vec::new());
        let mut part = vec![0; 1 << 20];
        for _ in 0..JUMPS {
            let at = places.next() % (GB - part.len() as u64);
            let began = Instant::now();
            let mut from = side.store.read_blob_from(&film.blob().id, at)?;
            from.read_exact(&mut part[..1])?;
            first.push(began.elapsed());
            from.read_exact(&mut part[1..])?;
            second.push(began.elapsed());
        }
        let ((a, b), (c, d)) = (typical(&mut first), typical(&mut second));
        println!(
            "{}: jump in 1 GB: first byte {a:.2?} (slowest 1% {b:.2?}), 1 MB {c:.2?} ({d:.2?})",
            side.name
        );
    }

    let mut wrote = [Duration::ZERO; 2];
    let part = count / 4;
    for round in 0..4 {
        for (side, wrote) in sides.iter_mut().zip(&mut wrote) {
            let (next, began) = (AtomicUsize::new(round * part), Instant::now());
            let some = std::thread::scope(|scope| -> Done<Vec<Held>> {
                let all: Vec<_> = (0..WRITERS)
                    .map(|_| {
                        scope.spawn(|| {
                            let mut some = Vec::new();
                            loop {
                                let n = next.fetch_add(1, Ordering::Relaxed);
                                if n >= (round + 1) * part {
                                    return Ok(some);
                                }
                                let mut bytes = Noise::new(100 + n as u64, SMALL as u64);
                                some.push(side.store.put_blob("files", &mut bytes)?);
                            }
                        })
                    })
                    .collect();
                let mut out = Vec::new();
                for one in all {
                    let some: Result<Vec<Held>> = one.join().map_err(|_| "a writer died")?;
                    out.extend(some?);
                }
                Ok(out)
            });
            side.small.extend(some?);
            *wrote += began.elapsed();
        }
    }
    for (side, wrote) in sides.iter().zip(wrote) {
        let began = Instant::now();
        for held in &side.small {
            read_all(&side.store, held)?;
        }
        println!(
            "{}: {} files of 8 KB written in {wrote:.2?}, read in {:.2?}",
            side.name,
            side.small.len(),
            began.elapsed()
        );
    }

    // Somebody reads and writes small files in the older one all the time: first
    // alone, and then while it is switched over.
    let [older, _] = &sides;
    let work = |stop: &AtomicBool, seed: u64| -> Done<(Vec<Duration>, Vec<Duration>)> {
        let (mut reads, mut writes, mut n) = (Vec::new(), Vec::new(), 0);
        while !stop.load(Ordering::Relaxed) {
            let held = &older.small[(n as usize * 7919) % older.small.len()];
            let began = Instant::now();
            read_all(&older.store, held)?;
            reads.push(began.elapsed());
            let began = Instant::now();
            let mut bytes = Noise::new(seed + n, SMALL as u64);
            older.store.put_blob("files", &mut bytes)?;
            writes.push(began.elapsed());
            n += 1;
        }
        Ok((reads, writes))
    };
    let tell = |what: &str, (mut reads, mut writes): (Vec<Duration>, Vec<Duration>)| {
        let ((a, b), (c, d)) = (typical(&mut reads), typical(&mut writes));
        println!(
            "{what}: a small read {a:.2?} (slowest 1% {b:.2?}), a small write {c:.2?} ({d:.2?})"
        );
    };
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| -> Done {
        let alone = scope.spawn(|| work(&stop, 1 << 40));
        std::thread::sleep(Duration::from_secs(4));
        stop.store(true, Ordering::Relaxed);
        tell("alone", alone.join().map_err(|_| "died")??);
        Ok(())
    })?;
    stop.store(false, Ordering::Relaxed);
    std::thread::scope(|scope| -> Done {
        let meanwhile = scope.spawn(|| work(&stop, 1 << 41));
        let began = Instant::now();
        let mut all = Sealed::default();
        loop {
            let done = older
                .store
                .seal_older_files(&mut |_| true, &AtomicBool::new(false))?;
            all.blobs += done.blobs;
            all.bytes += done.bytes;
            if !done.stopped {
                break;
            }
        }
        println!(
            "switched over: {} files, {} MB, in {:.2?}",
            all.blobs,
            all.bytes / 1_000_000,
            began.elapsed()
        );
        stop.store(true, Ordering::Relaxed);
        tell("meanwhile", meanwhile.join().map_err(|_| "died")??);
        Ok(())
    })
}
