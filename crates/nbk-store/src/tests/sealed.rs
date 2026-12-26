//! Sealed blobs: that every bit of the file is checked wherever somebody starts to
//! read, that it says nothing without the key, and that older files are sealed
//! without losing one.

use super::blobs::*;
use super::disk::{Did, Forgetful};
use super::faults::QUICK;
use super::kill::{die_at, places, side_by_side};
use crate::Key;
use crate::blobs::{Blobs, Hash, Seals};
use crate::disk::{Disk, ThisDisk};
use crate::types::Sealed;
use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const PIECE: usize = 64 * 1024;
/// Nobody wants it to stop.
static GO: AtomicBool = AtomicBool::new(false);

fn bytes(long: usize) -> Vec<u8> {
    (0..long).map(|i| (i * 31 + i / 251) as u8).collect()
}

fn from(blobs: &Blobs, hash: Hash, at: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut read = blobs.read_from(hash, at as u64).map_err(io::Error::other)?;
    read.read_to_end(&mut out)?;
    Ok(out)
}

/// What is in a blob of a store that nobody has open.
pub fn left_in(folder: &Path, blob: &str) -> io::Result<Vec<u8>> {
    let hash: Hash = blob.parse().unwrap();
    let blobs = folder.join("blobs");
    let plain = blobs.join(&blob[..2]).join(&blob[2..]);
    let Ok(key) = Key::read(&folder.join("key")) else {
        return std::fs::read(plain);
    };
    let seals = Seals::new(&key);
    let name = seals.name(hash);
    let sealed = blobs.join(&name[..2]).join(&name[2..]);
    match ThisDisk.open(&sealed) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::read(plain),
        file => {
            let mut out = Vec::new();
            seals.open(file?, hash).unwrap().read_to_end(&mut out)?;
            Ok(out)
        }
    }
}

#[test]
fn reading_can_start_anywhere() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let long = [0, 1, PIECE - 1, PIECE, PIECE + 1, 2 * PIECE, 3 * PIECE + 77];
    for long in long {
        let bytes = bytes(long);
        let hash = put(&blobs, &bytes).hash();
        assert_eq!(blobs.size(hash).unwrap(), long as u64);
        let ends = [0, 1, PIECE - 1, PIECE, PIECE + 1, 2 * PIECE, 3 * PIECE];
        for at in ends.into_iter().chain([long.saturating_sub(1), long]) {
            let expected = bytes.get(at..).unwrap_or_default();
            assert_eq!(from(&blobs, hash, at).unwrap(), expected, "{long} at {at}");
        }
        // Beyond the end is nothing, and no error.
        assert_eq!(from(&blobs, hash, long + 1).unwrap(), b"");
    }
}

/// Counts what is read of a file.
struct Counted<R>(R, Arc<AtomicUsize>);

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read(into)?;
        self.1.fetch_add(read, Ordering::Relaxed);
        Ok(read)
    }
}

impl<R: Seek> Seek for Counted<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

#[test]
fn a_few_bytes_from_the_middle_do_not_read_the_whole() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let bytes = bytes(100 * PIECE);
    let hash = put(&blobs, &bytes).hash();
    let file = std::fs::File::open(blobs.file(hash).unwrap()).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let counted = Box::new(Counted(file, count.clone()));
    let mut read = seals().open_from(counted, hash, 5_000_000).unwrap();
    let mut few = [0; 100];
    read.read_exact(&mut few).unwrap();
    assert_eq!(few, bytes[5_000_000..][..100]);
    let read = count.load(Ordering::Relaxed);
    assert!(read < 2 * PIECE + 1000, "{read} bytes were read");
}

#[test]
fn every_bit_of_the_file_is_checked() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let bytes = bytes(3 * PIECE + 77);
    let hash = put(&blobs, &bytes).hash();
    let path = blobs.file(hash).unwrap();
    let good = std::fs::read(&path).unwrap();
    let (head, sealed) = (24, PIECE + 16);

    let mut damaged: Vec<(String, Vec<u8>)> = Vec::new();
    for at in [
        0,
        8,
        23,
        24,
        25,
        head + sealed,
        good.len() - 49,
        good.len() - 1,
    ] {
        let mut bad = good.clone();
        bad[at] ^= 1;
        damaged.push((format!("one bit at {at}"), bad));
    }
    for cut in [1, 48, 77, sealed, good.len()] {
        let bad = good[..good.len() - cut].to_vec();
        damaged.push((format!("{cut} bytes cut off"), bad));
    }
    let piece = |n: usize| &good[head + n * sealed..][..sealed];
    let tail = &good[head + 3 * sealed..];
    let order = |all: &[usize]| {
        let pieces: Vec<&[u8]> = all.iter().map(|n| piece(*n)).collect();
        [&good[..head], &pieces.concat(), tail].concat()
    };
    assert_eq!(order(&[0, 1, 2]), good);
    damaged.push(("two pieces change places".into(), order(&[1, 0, 2])));
    damaged.push(("a piece is left out".into(), order(&[0, 2])));
    damaged.push(("a piece is there twice".into(), order(&[0, 1, 1, 2])));
    let last = [&good[..head + 3 * sealed], &good[good.len() - 48..]].concat();
    damaged.push(("the last piece is left out".into(), last));

    for (what, bad) in damaged {
        std::fs::write(&path, bad).unwrap();
        assert!(get(&blobs, hash).is_err(), "{what}");
        // Whatever comes out from anywhere is right, or an error.
        for at in [0, PIECE, 2 * PIECE + 5, 3 * PIECE + 1] {
            let mut out = Vec::new();
            if let Ok(mut read) = blobs.read_from(hash, at as u64) {
                let _ = read.read_to_end(&mut out);
            }
            assert!(bytes[at..].starts_with(&out), "{what}, from {at}");
        }
    }
    std::fs::write(&path, good).unwrap();
    assert_eq!(get(&blobs, hash).unwrap(), bytes);
}

#[test]
fn a_file_in_the_place_of_another_is_noticed_wherever_reading_starts() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let one = put(&blobs, &bytes(2 * PIECE)).hash();
    let other = put(&blobs, &bytes(2 * PIECE + 1)).hash();
    std::fs::copy(blobs.file(other).unwrap(), blobs.file(one).unwrap()).unwrap();
    assert!(blobs.read(one).is_err());
    assert!(blobs.read_from(one, 70_000).is_err());
}

#[test]
fn a_file_says_nothing_without_the_key() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let text = "a sentence that somebody may look for. ".repeat(5000);
    let hash = put(&blobs, text.as_bytes()).hash();
    let (name, path) = files(folder.path()).remove(0);
    let full = hash.to_string();
    for part in full.as_bytes().windows(6) {
        let part = std::str::from_utf8(part).unwrap();
        assert!(!name.contains(part), "{name} has a part of {full}");
    }
    let first = std::fs::read(&path).unwrap();
    assert!(!first.windows(8).any(|w| w == b"sentence"));
    let raw = hash.bytes();
    assert!(
        !first.windows(8).any(|w| w == &raw[..8]),
        "the hash is there"
    );

    // The same name every time, and other bytes.
    put(&blobs, text.as_bytes());
    assert_eq!(files(folder.path()).len(), 1);
    assert_ne!(std::fs::read(&path).unwrap(), first);

    let other = Seals::new(&Key::for_tests(8));
    assert_eq!(seals().hash(&name), Some(hash));
    assert_eq!(other.hash(&name), None);
    assert_ne!(other.name(hash), name);
    let stranger = open_plain(folder.path());
    stranger.seal_with(other);
    assert!(stranger.read(hash).is_err());
    // It does not take what it cannot read for something to clean up.
    assert_eq!(stranger.clean_up(|_| Ok(false)).unwrap().blobs, 0);
    assert_eq!(get(&blobs, hash).unwrap(), text.as_bytes());
}

/// Some files in a store from before they were sealed.
fn older(folder: &Path) -> Vec<Hash> {
    let blobs = open_plain(folder);
    let put = |n| put(&blobs, &some_bytes(n)).hash();
    [1, 2, 3, 5, 8].map(put).to_vec()
}

fn all_there(blobs: &Blobs, all: &[Hash]) {
    for blob in all {
        let bytes = get(blobs, *blob).unwrap();
        assert_eq!(hash(&bytes), *blob);
        assert_eq!(blobs.size(*blob).unwrap(), bytes.len() as u64);
        let at = bytes.len() / 2;
        assert_eq!(from(blobs, *blob, at).unwrap(), &bytes[at..]);
    }
}

fn open_ones(folder: &Path) -> usize {
    let names = files(folder).into_iter().map(|(name, _)| name);
    names.filter(|name| name.parse::<Hash>().is_ok()).count()
}

#[test]
fn older_files_are_read_and_then_sealed() {
    let folder = tempfile::tempdir().unwrap();
    let all = older(folder.path());
    let there = all.iter().collect::<BTreeSet<_>>().len();
    assert_eq!(open_ones(folder.path()), there);
    all_there(&open_plain(folder.path()), &all);

    let blobs = open(folder.path());
    all_there(&blobs, &all);
    assert_eq!(blobs.all().unwrap().len(), there);
    let mut reading = blobs.read(all[2]).unwrap();
    let mut asked = 0;
    let mut twice = |_: &Sealed| {
        asked += 1;
        asked <= 2
    };
    let first = blobs.seal_old(&mut twice, &GO);
    let first = first.unwrap();
    assert!(first.stopped && first.blobs == 2, "{first:?}");
    assert_eq!(open_ones(folder.path()), there - 2);
    all_there(&blobs, &all);
    assert_eq!(blobs.all().unwrap().len(), there);

    // One that is damaged stays, because somebody may still make sense of it.
    let left = files(folder.path());
    let (name, path) = left
        .into_iter()
        .find(|(name, _)| name.parse::<Hash>().is_ok())
        .unwrap();
    let good = std::fs::read(&path).unwrap();
    std::fs::write(&path, b"something else").unwrap();
    let second = blobs.seal_old(&mut |_| true, &GO).unwrap();
    assert_eq!(second.damaged, std::slice::from_ref(&name));
    assert_eq!(std::fs::read(&path).unwrap(), b"something else");
    std::fs::write(&path, good).unwrap();
    let last = blobs.seal_old(&mut |_| true, &GO).unwrap();
    assert!(last.blobs == 1 && last.damaged.is_empty(), "{last:?}");
    assert_eq!(open_ones(folder.path()), 0);
    all_there(&blobs, &all);

    // Whoever was reading meanwhile got all of it.
    let mut bytes = Vec::new();
    reading.read_to_end(&mut bytes).unwrap();
    assert_eq!(hash(&bytes), all[2]);
}

/// In the child: seals the files that are there.
pub fn scenario(folder: &Path) {
    open(folder).seal_old(&mut |_| true, &GO).unwrap();
}

#[test]
fn dying_while_older_files_are_sealed_loses_nothing() {
    let home = tempfile::tempdir().unwrap();
    let whole = home.path().join("whole");
    std::fs::create_dir(&whole).unwrap();
    older(&whole);
    let places = places("blobs: seal", &whole, &[]);
    assert!(places.len() > 40, "{places:?}");
    side_by_side(&places, |place| {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        let all = older(folder.path());
        die_at(place, "blobs: seal", folder.path(), &[QUICK]);
        let blobs = open(folder.path());
        all_there(&blobs, &all);
        blobs.seal_old(&mut |_| true, &GO).unwrap();
        assert_eq!(open_ones(folder.path()), 0, "at {place}");
        all_there(&blobs, &all);
    });
}

/// Older files on a disk that forgets, and then they are sealed.
fn sealed_later() -> Vec<Did> {
    let disk = Forgetful::after(&[]);
    let shared: Arc<dyn Disk> = Arc::new(disk.clone());
    let blobs = Blobs::open(shared, Path::new("/store/blobs")).unwrap();
    for bytes in [&b"hello"[..], b"a longer one"] {
        let held = put(&blobs, bytes);
        disk.confirmed(&held.blob().id, bytes);
    }
    let sealed = on(&disk).seal_old(&mut |_| true, &GO).unwrap();
    assert_eq!(sealed.blobs, 2);
    disk.did()
}

#[test]
fn losing_power_while_older_files_are_sealed_loses_nothing() {
    assert_eq!(without_power(&sealed_later()), BTreeSet::new());
}

#[test]
fn the_power_test_notices_a_file_that_is_removed_too_early() {
    let mut steps = sealed_later();
    // Everything but the folder in which the sealed file gets its name.
    let sealed = |p: &str| {
        let names = [b"hello".as_slice(), b"a longer one"].map(|b| seals().name(hash(b)));
        names
            .iter()
            .any(|name| p.ends_with(&format!("/{}", &name[..2])))
    };
    let before = steps.len();
    steps.retain(|did| !matches!(did, Did::FlushFolder(p) if sealed(p)));
    assert!(steps.len() < before);
    let wrong = without_power(&steps);
    assert!(wrong.contains("a confirmed blob is gone"), "{wrong:?}");
}
