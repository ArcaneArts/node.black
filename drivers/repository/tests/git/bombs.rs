//! Repositories that are small to send and huge to look at.

use crate::support::*;
use flate2::{Compression, write::ZlibEncoder};
use nbk_repository::git::*;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Runs Git with something to read, and gives the ID it answers with.
fn make(folder: &Path, args: &[&str], input: &str) -> Id {
    let mut child = git(folder)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    to.write_all(input.as_bytes()).unwrap();
    drop(to);
    text(child.wait_with_output().unwrap()).parse().unwrap()
}

/// Ten files, in ten folders, in ten folders, and so on, on top of `below`.
fn bomb(repo: &Repo, contents: &str, below: Id) -> Id {
    let folder = repo.folder();
    let file = make(folder, &["hash-object", "-w", "--stdin"], contents);
    let ten =
        |kind: &str, id: Id| -> String { (0..10).map(|n| format!("{kind} {id}\t{n}\n")).collect() };
    let mut tree = make(folder, &["mktree"], &ten("100644 blob", file));
    for _ in 0..12 {
        tree = make(folder, &["mktree"], &ten("040000 tree", tree));
    }
    let args = [
        "commit-tree",
        &tree.to_string(),
        "-p",
        &below.to_string(),
        "-m",
        "boom",
    ];
    make(folder, &args, "")
}

#[test]
fn ten_billion_files_are_too_many() {
    let lab = Lab::new();
    let work = lab.work("work");
    let first = work.save("a", "a", "one");
    let repo = lab.import("code", &work);
    let (one, two) = (bomb(&repo, "x", first), bomb(&repo, "y", first));
    assert!(repo.bytes().unwrap() < 200_000);
    let started = Instant::now();
    let top = RepoPath::top();
    for wrong in [
        repo.changes(Some(first), one, 0, 10).err(),
        repo.changes(None, one, 0, 10).err(),
        repo.changes(Some(one), two, 0, 10).err(),
        repo.archive(one, &top, "x", Format::Zip).err(),
        repo.archive(one, &path("0/0/0/0/0/0/0/0/0/0/0/0"), "x", Format::Tar)
            .err(),
        repo.check_merge(one, two, How::Merge, &[]).err(),
    ] {
        assert!(matches!(wrong, Some(Error::BadInput { .. })), "{wrong:?}");
    }
    // Each of these took a minute, and all the memory it could get.
    assert!(started.elapsed() < Duration::from_secs(50));
    // Looking at it is fine.
    assert_eq!(repo.folder_at(one, &path("1/2"), 0, 5).unwrap().total, 10);
}

/// The head of an object in a pack: what it is, and how long.
fn head(kind: u8, mut length: usize) -> Vec<u8> {
    let mut last = kind << 4 | (length & 15) as u8;
    length >>= 4;
    let mut head = Vec::new();
    while length > 0 {
        head.push(last | 128);
        last = (length & 127) as u8;
        length >>= 7;
    }
    head.push(last);
    head
}

fn number(mut n: usize) -> Vec<u8> {
    let mut all = Vec::new();
    while n > 127 {
        all.push((n & 127) as u8 | 128);
        n >>= 7;
    }
    all.push(n as u8);
    all
}

fn zip(bytes: &[u8]) -> Vec<u8> {
    let mut to = ZlibEncoder::new(Vec::new(), Compression::best());
    to.write_all(bytes).unwrap();
    to.finish().unwrap()
}

fn sha1(parts: &[&[u8]]) -> Vec<u8> {
    let mut hasher = gix_hash::hasher(gix_hash::Kind::Sha1);
    parts.iter().for_each(|part| hasher.update(part));
    hasher.try_finalize().unwrap().as_bytes().to_vec()
}

/// A push of a few kilobytes: one long file of nothing, and `many` others that
/// are each a copy of it and four bytes more. Git has to write out every one of
/// them to find its name.
fn work_for_hours(many: u32) -> Vec<u8> {
    const LONG: usize = 64 << 20;
    const PIECE: usize = 8 << 20;
    let nothing = vec![0; LONG];
    let name = sha1(&[format!("blob {LONG}\0").as_bytes(), &nothing]);
    let mut pack = b"PACK\0\0\0\x02".to_vec();
    pack.extend((many + 1).to_be_bytes());
    pack.extend(head(3, LONG));
    pack.extend(zip(&nothing));
    let mut copy = Vec::new();
    for at in (0..LONG).step_by(PIECE) {
        copy.push(0x80 | 0x0f | 0x70);
        copy.extend((at as u32).to_le_bytes());
        copy.extend(&(PIECE as u32).to_le_bytes()[..3]);
    }
    for n in 0..many {
        let mut delta = [number(LONG), number(LONG + 4), copy.clone(), vec![4]].concat();
        delta.extend(n.to_be_bytes());
        pack.extend(head(7, delta.len()));
        pack.extend(&name);
        pack.extend(zip(&delta));
    }
    let sum = sha1(&[&pack]);
    pack.extend(sum);
    let line = format!(
        "{} {} refs/heads/new\0 report-status side-band-64k",
        "0".repeat(40),
        "1".repeat(40)
    );
    let mut push = format!("{:04x}{line}0000", line.len() + 4).into_bytes();
    push.extend(pack);
    push
}

/// The time limit is about work, and is over long before that.
#[cfg(unix)]
#[test]
fn a_push_that_is_nothing_but_work_is_stopped() {
    let lab = Lab::new();
    let repo = lab.empty("code");
    let push = work_for_hours(20_000);
    assert!(push.len() < 2_000_000, "{}", push.len());
    let door = Door {
        patience: Duration::from_secs(2),
        ..Door::new(Style::Ask)
    };
    // As if all of it had arrived long ago.
    let started = Instant::now();
    let session = repo.push(&door, |_, _| Ok(())).unwrap();
    let mut said = Vec::new();
    let end = session.answer(&push[..], &mut said);
    assert!(matches!(end, Err(Error::TookTooLong { .. })), "{end:?}");
    let allowed = Duration::from_secs(2 + push.len() as u64 / 10_000 + 60);
    assert!(started.elapsed() < allowed, "{:?}", started.elapsed());
    let said = String::from_utf8_lossy(&said);
    assert!(
        said.contains("more work than the server is willing to do"),
        "{said}"
    );
    assert!(repo.refs().unwrap().is_empty());
    // What had arrived is gone as well.
    let left = std::fs::read_dir(repo.folder().join("objects")).unwrap();
    let left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
    let incoming = |name: &std::ffi::OsString| name.to_string_lossy().starts_with("tmp_objdir");
    assert!(!left.iter().any(incoming), "{left:?}");
}
