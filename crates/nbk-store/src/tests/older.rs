//! Old copies of single files, put back in any mix and any order, the way
//! somebody does it who has lost one and has a few backups lying around.
//!
//! What was only in the newer file is gone, and nobody can help that. But
//! whatever is still mentioned has to be there, every node has to go on working,
//! and no number of a change may ever be given out twice.
//!
//! `NBK_SEED=7` tells one story, and `NBK_STORIES=500` that many.

use super::kill::chance;
use super::kinds::*;
use crate::types::*;
use crate::{Storage, Store};
use nbk_driver::{Change, Query, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const LISTS: [&str; 3] = ["one", "two", "three"];

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }
}

/// Every blob that anything in the store still mentions, now or in the past.
fn mentioned(store: &Store) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut add = |fields: &nbk_driver::Fields| {
        out.extend(thing_def().blobs(fields).into_iter().map(str::to_owned));
    };
    for list in LISTS {
        let query = Query::of("thing", 999);
        for record in store.records(list, &query).unwrap().it {
            add(&record.fields);
        }
        for id in 0..4 {
            for was in store.history(list, "thing", &format!("t{id}")).unwrap() {
                add(&was.before);
            }
        }
    }
    let versions = store.versions("page").unwrap();
    out.extend(versions.into_iter().map(|version| version.blob.id));
    out
}

/// What a tree does: looks, and saves based on that.
fn change(store: &Store, list: &str, id: u64, text: &str) {
    let seen = store.records(list, &Query::of("thing", 999)).unwrap();
    let held = store.put_blob("files", &mut text.as_bytes()).unwrap();
    let put = json!({ "cover": held.blob().id });
    let changes = vec![Change::Put(thing(&format!("t{id}"), put))];
    let mut save = save(list, things(), by(5, text), Base::Whole(seen.rev), changes);
    save.blobs = vec![held];
    let saved = store.save(save).unwrap();
    assert!(saved.shown && !saved.repeated, "{saved:?}");
    assert_eq!(saved.rev, seen.rev + 1);
    assert_eq!(store.entry(list).unwrap().inside, Some(saved.rev));
}

fn write(store: &Store, text: &str) {
    let rev = store.contents("page").unwrap().rev;
    let held = store.put_blob("text", &mut text.as_bytes()).unwrap();
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save("page", page(), by(5, text), Base::Whole(rev), changes);
    save.blobs = vec![held];
    assert!(!store.save(save).unwrap().repeated);
}

fn names() -> Vec<String> {
    let lists = LISTS.iter().map(|list| format!("nodes/{list}.db"));
    lists.chain(["org.db".to_owned()]).collect()
}

fn copies(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let read = |name: String| (name.clone(), std::fs::read(folder.join(name)).unwrap());
    names().into_iter().map(read).collect()
}

fn put_back(folder: &Path, name: &str, bytes: &[u8]) {
    for ending in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(folder.join(format!("{name}{ending}")));
    }
    std::fs::write(folder.join(name), bytes).unwrap();
}

fn story(seed: u64) {
    let folder = tempfile::tempdir().unwrap();
    let folder: PathBuf = folder.path().to_owned();
    std::fs::create_dir_all(&folder).unwrap();
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    dice.roll(2);
    let mut store = Store::open(&folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    for (id, kind) in [("page", page())]
        .into_iter()
        .chain(LISTS.map(|list| (list, things())))
    {
        let new = create(id, Some("top"), kind, by(1, ""));
        store.create(new).unwrap();
    }
    let mut backups = Vec::new();
    let mut last_number = 0;
    for n in 0..60 {
        let text = format!("story {seed} step {n}");
        let roll = dice.roll(12);
        match roll {
            0..=4 => change(&store, LISTS[dice.roll(3) as usize], dice.roll(4), &text),
            5 | 6 => write(&store, &text),
            7 => {
                drop(store);
                backups.push(copies(&folder));
                store = Store::open(&folder).unwrap();
            }
            8 | 9 if !backups.is_empty() => {
                drop(store);
                // One file, or a few, and not all from the same day.
                for _ in 0..=dice.roll(3) {
                    let from = &backups[dice.roll(backups.len() as u64) as usize];
                    let name = &names()[dice.roll(4) as usize];
                    put_back(&folder, name, &from[name]);
                }
                store = Store::open(&folder).unwrap();
                if dice.roll(4) == 0 {
                    // From here on the copies that know more are worth nothing:
                    // what only they mention may be cleaned up.
                    store.accept_older().unwrap();
                    backups.clear();
                }
            }
            10 => {
                // It may refuse, if it cannot be sure.
                let _ = store.clean_up();
            }
            _ => {
                drop(store);
                store = Store::open(&folder).unwrap();
            }
        }
        for blob in mentioned(&store) {
            assert!(
                store.read_blob(&blob).is_ok(),
                "blob {blob} is gone after step {n}"
            );
        }
        let changes = store.changes(last_number, 999).unwrap();
        if let 0..=6 = changes.len() {
            // Whatever was changed in this step has a number nobody ever had.
            last_number = changes.last().map_or(last_number, |change| change.number);
        }
    }
    // In the end everything works, and says the same everywhere.
    store.accept_older().unwrap();
    store.clean_up().unwrap();
    for blob in mentioned(&store) {
        assert!(
            store.read_blob(&blob).is_ok(),
            "blob {blob} is gone at the end"
        );
    }
    for (i, list) in LISTS.into_iter().enumerate() {
        change(&store, list, 0, &format!("story {seed} the end {i}"));
    }
    write(&store, &format!("story {seed} the end"));
    let new = store.changes(last_number, 999).unwrap();
    assert!(new.len() >= 4, "devices would never hear of {new:?}");
    drop(store);
    let store = Store::open(&folder).unwrap();
    store.clean_up().unwrap();
    for blob in mentioned(&store) {
        assert!(store.read_blob(&blob).is_ok(), "blob {blob} is gone");
    }
    std::fs::remove_dir_all(folder).unwrap();
}

/// The same in the fewest steps. Something is attached on Wednesday. Then
/// everything is put back from Monday, somebody accepts that, and work goes on.
/// At last the file from Wednesday turns up and is put back. What was attached
/// then is in that file, and `org.db` has never heard of it.
///
/// With as many changes on both days, the numbers are the same on both sides and
/// nothing looks wrong.
#[test]
#[ignore = "waits for a fix in the store"]
fn a_file_from_another_day_brings_blobs_that_nobody_was_told_about() {
    let gone = std::cell::RefCell::new(Vec::new());
    for (wednesday, thursday) in [(1, 2), (1, 1), (2, 1), (3, 1)] {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let day = |act: &dyn Fn(&Store)| {
            let store = Store::open(folder).unwrap();
            act(&store);
            drop(store);
            copies(folder)
        };
        let work = |store: &Store, day: &str, changes: u64| {
            for n in 1..=changes {
                change(store, "one", n, &format!("{day} {n}"));
            }
        };
        let monday = day(&|store| {
            store
                .create(create("top", None, page(), by(1, "")))
                .unwrap();
            for id in LISTS {
                let new = create(id, Some("top"), things(), by(1, ""));
                store.create(new).unwrap();
            }
            work(store, "monday", 1);
        });
        let from_wednesday = day(&|store| work(store, "wednesday", wednesday));
        for (name, bytes) in &monday {
            put_back(folder, name, bytes);
        }
        day(&|store| {
            store.accept_older().unwrap();
            work(store, "thursday", thursday);
        });
        let list = "nodes/one.db";
        put_back(folder, list, &from_wednesday[list]);
        day(&|store| {
            // It may refuse, if it is not sure.
            let _ = store.clean_up();
            for record in store.records("one", &Query::of("thing", 9)).unwrap().it {
                if store.read_blob(record.text("cover")).is_err() {
                    gone.borrow_mut().push((wednesday, thursday, record.id));
                }
            }
        });
    }
    let none: Vec<(u64, u64, String)> = vec![];
    assert_eq!(
        gone.into_inner(),
        none,
        "changes on both days, and what is gone"
    );
}

#[test]
#[ignore = "waits for a fix in the store"]
fn old_copies_in_any_mix_cost_only_what_was_in_the_newer_ones() {
    let number = |name| std::env::var(name).ok().map(|n| n.parse::<u64>().unwrap());
    let first = number("NBK_SEED").unwrap_or_else(|| chance(1 << 30) as u64);
    for seed in first..first + number("NBK_STORIES").unwrap_or(6) {
        println!("NBK_SEED={seed}");
        story(seed);
    }
}
