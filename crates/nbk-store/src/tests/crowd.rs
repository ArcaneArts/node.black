//! Several writers at once, killed at random moments, over and over in the same
//! store. With real flushes.
//!
//! What each writer does depends only on its own number and how far it got. So
//! what must be there can be worked out from the journal alone.

use super::dump::recount;
use super::kill::{Journal, journal, kill_after_a_while, side_by_side, start};
use super::kinds::*;
use crate::types::*;
use crate::{Error, Limits, Result, Storage, Store};
use nbk_driver::{Change, Fields, Query, json};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub const WRITERS: usize = 6;
const SHARED: [&str; 3] = ["one", "two", "three"];

fn text(who: usize, n: usize) -> String {
    format!("{who} {n} ").repeat(1 + n * 37 % 400)
}

/// What one writer has made.
#[derive(Debug, Default, Clone, PartialEq)]
struct Mine {
    /// Records in the shared nodes, by node and ID.
    records: BTreeMap<(String, String), Fields>,
    /// The bytes of its page.
    page: Option<String>,
    /// Nodes of its own, with the title of the record in them.
    nodes: BTreeMap<String, Option<String>>,
}

/// Does the same in memory as [`act`] does in the store.
fn expect(mine: &mut Mine, who: usize, n: usize) {
    let shared = SHARED[n / 8 % 3].to_owned();
    let record = (shared, format!("w{who}-{}", n / 8 % 5));
    let own = format!("own-{who}-{}", n / 8);
    match n % 8 {
        0 => {
            let put = fields(json!({ "title": text(who, n), "rank": n, "score": 0.1 }));
            mine.records.insert(record, put);
        }
        1 => {
            let known = mine.records.get_mut(&record).unwrap();
            known.insert("title".into(), text(who, n).into());
            known.remove("score");
        }
        2 => mine.page = Some(text(who, n)),
        3 => drop(mine.nodes.insert(own, None)),
        4 => drop(mine.nodes.insert(own, Some(text(who, n)))),
        5 => {
            let known = mine.records.get_mut(&record).unwrap();
            known.insert("files".into(), json!([text(who, n), "shared by all"]));
        }
        6 => drop(mine.nodes.remove(&own)),
        _ => {
            if (n / 8).is_multiple_of(2) {
                mine.records.remove(&record);
            }
        }
    }
}

fn act(store: &Store, who: usize, n: usize) -> Result<Saved> {
    let by = By {
        user: Some(format!("w{who}")),
        // Six hours at a time, so months go by.
        ..by(
            1_798_000_000_000 + n as i64 * 21_600_000,
            &format!("{who} {n}"),
        )
    };
    let shared = SHARED[n / 8 % 3];
    let record = format!("w{who}-{}", n / 8 % 5);
    let own = format!("own-{who}-{}", n / 8);
    let page_id = format!("page-{who}");
    // Everybody is busy in the shared nodes, and only touches their own records.
    let now = |node: &str| -> Result<Base> {
        let query = Query::of("thing", 0);
        Ok(Base::Touched(store.records(node, &query)?.rev))
    };
    let blob = |bytes: &str| store.put_blob("files", &mut bytes.as_bytes());
    match n % 8 {
        0 => {
            let put = json!({ "title": text(who, n), "rank": n, "score": 0.1 });
            let changes = vec![Change::Put(thing(&record, put))];
            store.save(save(shared, things(), by, now(shared)?, changes))
        }
        1 => {
            let patch = json!({ "title": text(who, n), "score": null });
            let changes = vec![Change::Patch(thing(&record, patch))];
            store.save(save(shared, things(), by, now(shared)?, changes))
        }
        2 => {
            let held = blob(&text(who, n))?;
            let base = Base::Touched(store.entry(&page_id)?.rev);
            let changes = vec![Change::Contents(held.blob().clone())];
            let mut save = save(&page_id, page(), by, base, changes);
            save.blobs = vec![held];
            store.save(save)
        }
        3 => store.create(create(&own, Some("top"), things(), by)),
        4 => {
            let changes = vec![Change::Put(thing("x", json!({ "title": text(who, n) })))];
            store.save(save(&own, things(), by, Base::Whole(0), changes))
        }
        5 => {
            let held = vec![blob(&text(who, n))?, blob("shared by all")?];
            let ids: Vec<_> = held.iter().map(|h| h.blob().id.clone()).collect();
            let changes = vec![Change::Patch(thing(&record, json!({ "files": ids })))];
            let mut save = save(shared, things(), by, now(shared)?, changes);
            save.blobs = held;
            store.save(save)
        }
        6 => store.delete(Delete {
            node: own,
            by,
            base: 1,
            said: vec![],
        }),
        _ => {
            let changes = if (n / 8).is_multiple_of(2) {
                vec![remove(&record)]
            } else {
                vec![]
            };
            store.save(save(shared, things(), by, now(shared)?, changes))
        }
    }
}

pub fn prepare(folder: &Path) {
    let store = Store::open(folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    for id in SHARED {
        store
            .create(create(id, Some("top"), things(), by(2, "")))
            .unwrap();
    }
    for who in 0..WRITERS {
        let id = format!("page-{who}");
        store
            .create(create(&id, Some("top"), page(), by(3, "")))
            .unwrap();
    }
}

fn progress(folder: &Path, who: usize) -> (usize, bool) {
    let mine = journal(&folder.join("journal"));
    let mine: Vec<_> = mine.iter().filter(|(c, _)| c[0] == who).collect();
    let done = mine.iter().filter(|(_, confirmed)| *confirmed).count();
    (done, mine.len() > done)
}

/// In the child: everybody goes on from where they were, until somebody ends it.
pub fn scenario(folder: &Path) {
    // Few open files, so they are closed and opened all the time.
    let limits = Limits { node_files: 7 };
    let store = Store::open_with(&folder.join("store"), limits).unwrap();
    let next: Vec<_> = (0..WRITERS).map(|who| progress(folder, who).0).collect();
    let journal = Journal::open(&folder.join("journal"));
    std::thread::scope(|scope| {
        // All the while, somebody tidies and cleans up.
        scope.spawn(|| {
            loop {
                store.tidy().unwrap();
                store.clean_up().unwrap();
            }
        });
        for (who, next) in next.into_iter().enumerate() {
            let (store, journal) = (&store, &journal);
            scope.spawn(move || {
                for n in next.. {
                    let change = json!([who, n]);
                    journal.trying(&change);
                    let saved = act(store, who, n).unwrap_or_else(|e| {
                        eprintln!("{who} {n}: {e}");
                        std::process::exit(1)
                    });
                    assert!(saved.shown);
                    journal.confirmed(&change);
                }
            });
        }
    });
}

/// What is really there, as far as it is one writer's.
fn found(store: &Store, who: usize) -> Mine {
    let read = |id: &str| {
        let mut text = String::new();
        store
            .read_blob(id)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let mut mine = Mine::default();
    for node in SHARED {
        let query = Query::of("thing", 1000);
        for mut record in store.records(node, &query).unwrap().it {
            if record.id.starts_with(&format!("w{who}-")) {
                if let Some(files) = record.fields.get_mut("files") {
                    let ids: Vec<String> = serde_json::from_value(files.take()).unwrap();
                    *files = ids.iter().map(|id| read(id)).collect();
                }
                mine.records.insert((node.into(), record.id), record.fields);
            }
        }
    }
    let page = store.contents(&format!("page-{who}")).unwrap().it;
    mine.page = page.map(|blob| read(&blob.id));
    for entry in store.children("top", None, 1000).unwrap() {
        if entry.id.starts_with(&format!("own-{who}-")) {
            let title = store.record(&entry.id, "thing", "x").unwrap().it;
            let title = title.map(|r| r.text("title").to_owned());
            mine.nodes.insert(entry.id, title);
        }
    }
    mine
}

/// The same for a store that is from some moment in between: everything that was
/// confirmed by then is there, and nothing that was only tried later. Both are
/// numbers of changes, one for each writer.
#[cfg(target_os = "macos")]
pub fn look_between(folder: &Path, confirmed: &[usize], tried: &[usize]) {
    let store = Store::open(folder).unwrap();
    assert_eq!(recount(folder), Vec::<String>::new());
    store.clean_up().unwrap();
    for who in 0..WRITERS {
        let found = found(&store, who);
        let mut model = Mine::default();
        let mut is_there = false;
        for n in 0..=tried[who] {
            is_there |= n >= confirmed[who] && model == found;
            expect(&mut model, who, n);
        }
        let (from, to) = (confirmed[who], tried[who]);
        assert!(
            is_there,
            "writer {who}, somewhere from {from} to {to}: {found:#?}"
        );
    }
}

fn look(folder: &Path) {
    let store = Store::open(&folder.join("store")).unwrap();
    assert_eq!(recount(&folder.join("store")), Vec::<String>::new());
    for who in 0..WRITERS {
        let (done, tried) = progress(folder, who);
        let mut before = Mine::default();
        (0..done).for_each(|n| expect(&mut before, who, n));
        let found = found(&store, who);
        if found == before {
            continue;
        }
        let mut after = before.clone();
        if tried {
            expect(&mut after, who, done);
        }
        assert_eq!(found, after, "writer {who} after {done} changes");
    }
}

#[test]
fn dying_at_random_moments_loses_nothing() {
    side_by_side(&[1, 2, 3], |_| {
        let folder = tempfile::tempdir().unwrap();
        prepare(&folder.path().join("store"));
        for _ in 0..10 {
            let child = start("store: crowd", folder.path(), &[]);
            kill_after_a_while(child, &folder.path().join("journal"));
            look(folder.path());
        }
        let done: usize = (0..WRITERS).map(|who| progress(folder.path(), who).0).sum();
        assert!(done > 50, "only {done} changes were confirmed");
    });
}

#[test]
fn a_store_is_open_only_once() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(folder.path()).unwrap();
    let second = Store::open(folder.path()).err();
    assert!(matches!(second, Some(Error::InUse { .. })), "{second:?}");
    drop(store);
    Store::open(folder.path()).unwrap();
}

#[test]
fn a_closed_store_opens_again_while_programs_are_started() {
    let folder = tempfile::tempdir().unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let mut nothing = std::process::Command::new(std::env::current_exe().unwrap());
                    nothing.arg("--list").stdout(std::process::Stdio::null());
                    nothing.status().unwrap();
                }
            });
        }
        let opened: Result<Vec<_>> = (0..40)
            .map(|_| Store::open(folder.path()).map(drop))
            .collect();
        done.store(true, Ordering::Relaxed);
        opened.unwrap();
    });
}
