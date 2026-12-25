//! Thousands of nodes with files of their own, in a program that may have only
//! 256 files open.

use super::dump::recount;
use super::faults::QUICK;
use super::kill::{finish, start_with};
use super::kinds::*;
use crate::types::*;
use crate::{Storage, Store};
use nbk_driver::{Change, json};
use std::path::Path;
use std::process::Command;

const NODES: usize = 2_000;
const THREADS: usize = 12;

/// In the child: makes them all, changes each, and reads each, from several
/// threads and in another order each time.
pub fn scenario(folder: &Path) {
    let limit = Command::new("sh")
        .args(["-c", "ulimit -n"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&limit.stdout).trim(), "256");
    let store = &Store::open(&folder.join("store")).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    let each = |stride: usize, act: &(dyn Fn(usize) + Sync)| {
        std::thread::scope(|scope| {
            for thread in 0..THREADS {
                scope.spawn(move || {
                    for n in (thread..NODES).step_by(THREADS) {
                        act(n * stride % NODES);
                    }
                });
            }
        });
    };
    let put = |rank: usize| Change::Put(thing("a", json!({ "rank": rank })));
    each(1, &|n| {
        let mut new = create(&format!("n{n}"), Some("top"), things(), by(2, ""));
        new.outcome = outcome(vec![put(n)]);
        store.create(new).unwrap();
    });
    each(7, &|n| {
        let changes = vec![put(n + 1)];
        let saved = store.save(save(
            &format!("n{n}"),
            things(),
            by(3, ""),
            Base::Whole(1),
            changes,
        ));
        assert!(saved.unwrap().shown);
    });
    each(1_201, &|n| {
        let seen = store.record(&format!("n{n}"), "thing", "a").unwrap();
        assert_eq!(seen.it.unwrap().number("rank"), Some(n as i64 + 1));
    });
}

#[test]
fn thousands_of_node_files_work_with_256_open_files() {
    let folder = tempfile::tempdir().unwrap();
    let mut shell = Command::new("sh");
    let program = std::env::current_exe().unwrap();
    shell
        .args(["-c", "ulimit -n 256 && exec \"$0\" \"$@\""])
        .arg(program);
    finish(start_with(
        shell,
        "store: many files",
        folder.path(),
        &[QUICK],
    ));
    assert_eq!(recount(&folder.path().join("store")), Vec::<String>::new());
    let files = std::fs::read_dir(folder.path().join("store/nodes")).unwrap();
    assert_eq!(
        files.count(),
        NODES,
        "each closed properly, with no log left over"
    );
}
