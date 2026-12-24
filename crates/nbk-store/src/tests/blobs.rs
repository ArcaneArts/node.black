//! Blobs: what goes in comes out, dying at every step, and losing power at
//! every step.

use super::disk::{Did, Forgetful, after_losing_power};
use super::faults::QUICK;
use super::kill::{Journal, die_at, journal, kill_after_a_while, places, side_by_side, start};
use crate::blobs::{Blobs, Hash};
use crate::disk::ThisDisk;
use crate::{Error, Held};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn hash(bytes: &[u8]) -> Hash {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.into()
}

fn some_bytes(n: usize) -> Vec<u8> {
    let long = [0, 1, 700, 131_072, 131_073, 400_000][n % 6];
    (0..long)
        .map(|i| (i * 31 + n * 7 + i / 251) as u8)
        .collect()
}

fn open(folder: &Path) -> Blobs {
    Blobs::open(Arc::new(ThisDisk), &folder.join("blobs")).unwrap()
}

fn put(blobs: &Blobs, bytes: &[u8]) -> Held {
    blobs.put("text", &mut &bytes[..]).unwrap()
}

fn get(blobs: &Blobs, hash: Hash) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    blobs.read(hash).unwrap().read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Every file with the name of a blob.
fn files(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for outer in std::fs::read_dir(folder.join("blobs")).unwrap() {
        let outer = outer.unwrap();
        for inner in std::fs::read_dir(outer.path()).unwrap() {
            let inner = inner.unwrap();
            let name = |e: &std::fs::DirEntry| e.file_name().into_string().unwrap();
            out.push((name(&outer) + &name(&inner), inner.path()));
        }
    }
    out
}

#[test]
fn what_goes_in_comes_out() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    for n in 0..6 {
        let bytes = some_bytes(n);
        let held = put(&blobs, &bytes);
        assert_eq!(held.blob().id, hash(&bytes).to_string());
        assert_eq!(held.blob().bytes, bytes.len() as u64);
        assert_eq!(get(&blobs, held.hash()).unwrap(), bytes);
    }
    let known = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    assert_eq!(put(&blobs, b"hello").blob().id, known);
    assert_eq!(files(folder.path()).len(), 7);
    put(&blobs, b"hello");
    assert_eq!(
        files(folder.path()).len(),
        7,
        "the same bytes are kept once"
    );
}

#[test]
fn a_name_has_one_spelling() {
    let name = hash(b"hello").to_string();
    assert_eq!(name.parse(), Ok(hash(b"hello")));
    for wrong in [
        "",
        "../../org.db",
        &name[1..],
        &name.to_uppercase(),
        &name.replace('2', "ü"),
    ] {
        assert!(wrong.parse::<Hash>().is_err(), "{wrong}");
    }
}

/// More bytes than anyone should keep in memory, and a note of the most that
/// was asked for at once.
struct Endless {
    left: usize,
    most: usize,
}

impl Read for Endless {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.most = self.most.max(into.len());
        let now = into.len().min(self.left);
        into[..now].fill(7);
        self.left -= now;
        Ok(now)
    }
}

#[test]
fn a_blob_is_never_whole_in_memory() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let mut from = Endless {
        left: 50_000_000,
        most: 0,
    };
    let held = blobs.put("video", &mut from).unwrap();
    assert_eq!(held.blob().bytes, 50_000_000);
    assert!(from.most <= 1_000_000, "asked for {} at once", from.most);
}

#[test]
fn an_upload_that_stops_leaves_nothing() {
    struct Stops(u32);
    impl Read for Stops {
        fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
            self.0 += 1;
            match self.0 {
                1 => Ok(into.len()),
                2 => Err(io::ErrorKind::Interrupted.into()), // Means: ask again.
                3 => Ok(into.len()),
                _ => Err(io::Error::other("the phone went into a tunnel")),
            }
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let stopped = open(folder.path()).put("video", &mut Stops(0)).unwrap_err();
    let why = "the phone went into a tunnel".to_owned();
    assert_eq!(stopped, Error::Source { why });
    assert_eq!(files(folder.path()), []);
}

#[test]
fn damage_is_noticed_and_storing_it_again_repairs_it() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = open(folder.path());
    let held = put(&blobs, b"hello");
    std::fs::write(&files(folder.path())[0].1, b"jello").unwrap();
    let damaged = get(&blobs, held.hash()).unwrap_err();
    assert!(damaged.to_string().contains("is damaged"), "{damaged}");
    put(&blobs, b"hello");
    assert_eq!(get(&blobs, held.hash()).unwrap(), b"hello");
}

#[test]
fn a_blob_that_is_not_there_gives_a_clear_error() {
    let folder = tempfile::tempdir().unwrap();
    let missing = open(folder.path()).read(hash(b"never stored")).err();
    assert!(
        matches!(missing, Some(Error::Missing { .. })),
        "{missing:?}"
    );
}

/// In the child: some blobs of different sizes, one of them twice.
pub fn scenario(folder: &Path) {
    let journal = Journal::open(&folder.join("journal"));
    let blobs = open(folder);
    for n in [0, 2, 3, 5, 2] {
        journal.trying(&json!(n));
        put(&blobs, &some_bytes(n));
        journal.confirmed(&json!(n));
    }
}

/// In the child: several uploads at once, until somebody ends it.
pub fn many_uploads(folder: &Path) {
    let path = folder.join("journal");
    let next = super::kill::journal(&path).len();
    let journal = Journal::open(&path);
    let blobs = open(folder);
    std::thread::scope(|scope| {
        for who in 0..4 {
            let (blobs, journal) = (&blobs, &journal);
            scope.spawn(move || {
                for n in (next + who..).step_by(4) {
                    journal.trying(&json!(n));
                    put(blobs, &some_bytes(n));
                    journal.confirmed(&json!(n));
                }
            });
        }
    });
}

/// Everything wrong with the blobs a child left behind.
fn look(folder: &Path) -> Vec<String> {
    let mut wrong = Vec::new();
    let blobs = open(folder);
    for (name, path) in files(folder) {
        if hash(&std::fs::read(path).unwrap()).to_string() != name {
            wrong.push(format!("blob {name} has other bytes"));
        }
    }
    for (n, _) in journal(&folder.join("journal")).iter().filter(|(_, c)| *c) {
        let bytes = some_bytes(n.as_u64().unwrap() as usize);
        if blobs.read(hash(&bytes)).is_err() {
            wrong.push(format!("blob {n} was confirmed and is gone"));
        }
    }
    wrong
}

#[test]
fn dying_at_any_step_loses_nothing() {
    let home = tempfile::tempdir().unwrap();
    let whole = home.path().join("whole");
    std::fs::create_dir(&whole).unwrap();
    let mut places = places("blobs", &whole, &[]);
    assert_eq!(look(&whole), Vec::<String>::new());
    // Making the 256 folders is the same step over and over.
    places.retain(|p| {
        p.strip_prefix("make a folder for blobs#")
            .is_none_or(|n| n.len() == 1)
    });
    assert!(places.len() > 40, "{places:?}");
    side_by_side(&places, |place| {
        let folder = tempfile::tempdir_in(home.path()).unwrap();
        die_at(place, "blobs", folder.path(), &[QUICK]);
        assert_eq!(look(folder.path()), Vec::<String>::new(), "at {place}");
    });
}

#[test]
fn dying_at_random_moments_loses_nothing() {
    side_by_side(&[1, 2, 3], |_| {
        let folder = tempfile::tempdir().unwrap();
        for round in 0..8 {
            let child = start("blobs many", folder.path(), &[]);
            kill_after_a_while(child, &folder.path().join("journal"));
            assert_eq!(look(folder.path()), Vec::<String>::new(), "round {round}");
        }
    });
}

/// Two uploads and a repeat of the first, on a disk that writes down what it is
/// asked to do.
fn uploads(disk: &Forgetful) {
    let blobs = Blobs::open(Arc::new(disk.clone()), Path::new("/store/blobs")).unwrap();
    for bytes in [&b"hello"[..], b"a longer one", b"hello"] {
        let held = put(&blobs, bytes);
        disk.confirmed(&held.blob().id, bytes);
    }
}

fn new_disk() -> Forgetful {
    Forgetful::after(&[])
}

/// Everything wrong with what might be left if the power goes after any of
/// these steps. The folder `/store` itself is there from the start.
fn without_power(steps: &[Did]) -> BTreeSet<String> {
    let mut wrong = BTreeSet::new();
    let mut before = vec![
        Did::MakeFolder("/store".into()),
        Did::FlushFolder("/".into()),
    ];
    let first = steps.iter().position(|s| matches!(s, Did::Create(..)));
    // Different steps often leave the same thing. Looking at it once is enough.
    let mut seen = BTreeSet::new();
    for (i, step) in steps.iter().enumerate() {
        before.push(step.clone());
        if i + 1 < first.unwrap_or(0) && i % 37 != 0 {
            continue; // Making the 256 folders is the same step over and over.
        }
        let confirmed: Vec<_> = before
            .iter()
            .filter_map(|did| match did {
                Did::Confirmed(id, bytes) => Some((id, bytes)),
                _ => None,
            })
            .collect();
        for left in after_losing_power(&before) {
            if !seen.insert((confirmed.len(), left.clone())) {
                continue;
            }
            for (path, bytes) in &left.files {
                let path = path.replace("/store/blobs/", "");
                let name = path.replace('/', "");
                if !path.starts_with("new/") && hash(bytes).to_string() != name {
                    wrong.insert("a blob has other bytes than its name says".into());
                }
            }
            let after =
                Blobs::open(Arc::new(Forgetful::with(&left)), Path::new("/store/blobs")).unwrap();
            for (id, bytes) in &confirmed {
                let hash = id.parse().unwrap();
                if after.read(hash).is_err() || get(&after, hash).ok().as_ref() != Some(*bytes) {
                    wrong.insert("a confirmed blob is gone".into());
                }
            }
        }
    }
    wrong
}

#[test]
fn losing_power_at_any_step_loses_nothing() {
    let disk = new_disk();
    uploads(&disk);
    assert_eq!(without_power(&disk.did()), BTreeSet::new());
}

#[test]
fn dying_first_and_losing_power_later_loses_nothing() {
    let whole = new_disk();
    uploads(&whole);
    let whole = whole.did();
    let first_upload = whole.iter().position(|d| matches!(d, Did::Create(..)));
    let first_upload = first_upload.unwrap();
    // The program ends after some steps, starts again, and then the power goes.
    for died_after in (0..first_upload)
        .step_by(50)
        .chain(first_upload..whole.len())
    {
        let disk = Forgetful::after(&whole[..died_after]);
        uploads(&disk);
        assert_eq!(without_power(&disk.did()), BTreeSet::new(), "{died_after}");
    }
}

#[test]
fn the_power_test_notices_every_flush_that_is_left_out() {
    let disk = new_disk();
    uploads(&disk);
    let did = disk.did();
    type Skip = fn(&Did) -> bool;
    let cases: [(&str, Skip, &str); 4] = [
        (
            "the file",
            |d| matches!(d, Did::FlushFile(_)),
            "a blob has other bytes than its name says",
        ),
        (
            "the blob's folder",
            |d| matches!(d, Did::FlushFolder(p) if p.starts_with("/store/blobs/")),
            "a confirmed blob is gone",
        ),
        (
            "the folder of folders",
            |d| matches!(d, Did::FlushFolder(p) if p == "/store/blobs"),
            "a confirmed blob is gone",
        ),
        (
            "the store's folder",
            |d| matches!(d, Did::FlushFolder(p) if p == "/store"),
            "a confirmed blob is gone",
        ),
    ];
    for (what, skip, expected) in cases {
        let mut steps = did.clone();
        steps.retain(|d| !skip(d));
        assert!(steps.len() < did.len());
        let wrong = without_power(&steps);
        assert!(
            wrong.contains(expected),
            "without flushing {what}: {wrong:?}"
        );
    }
}
