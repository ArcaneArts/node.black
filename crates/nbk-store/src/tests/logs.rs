//! The activity list, the access log, and cleaning up.

use super::dump::recount;
use super::kinds::*;
use crate::types::*;
use crate::{Error, Held, Storage, Store};
use nbk_driver::{Activity, Change, Time, json};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const MINUTE: Time = 60_000;
/// 2027-01-01, midnight in UTC.
const NEW_YEAR: Time = 1_798_761_600_000;

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    store
        .create(create("page", Some("top"), page(), by(3, "")))
        .unwrap();
    store
}

/// Says something about the list or the page, as somebody.
fn say(store: &Store, node: &str, user: &str, at: Time, what: &str) {
    let by = By {
        user: Some(user.into()),
        at,
        ..By::default()
    };
    let kind = if node == "list" { things() } else { page() };
    let mut save = save(node, kind, by, Base::Touched(1000), vec![]);
    save.outcome.activity = vec![Activity::new(
        "said",
        fields(json!({ "what": what, "title": "Tea" })),
    )];
    store.save(save).unwrap();
}

fn whats(lines: &[Logged]) -> Vec<&str> {
    lines
        .iter()
        .map(|l| l.line.values["what"].as_str().unwrap())
        .collect()
}

#[test]
fn the_activity_list_is_complete_and_newest_first() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    say(
        &store,
        "list",
        "sam",
        NEW_YEAR - 40 * 24 * 60 * MINUTE,
        "november",
    );
    say(&store, "page", "sam", NEW_YEAR - 2, "a");
    say(&store, "list", "dana", NEW_YEAR - 1, "b");
    say(&store, "list", "sam", NEW_YEAR, "c");
    say(&store, "page", "dana", NEW_YEAR, "d");
    // From a device that was offline, so it is older than what is there.
    say(&store, "list", "dana", NEW_YEAR - 2, "late");

    let all = Ask {
        limit: 100,
        ..Ask::default()
    };
    // Seen straight away, without anything having been tidied.
    let lines = store.activity(&all).unwrap();
    assert_eq!(whats(&lines), ["d", "c", "b", "late", "a", "november"]);
    let mut months: Vec<_> = std::fs::read_dir(folder.path().join("logs"))
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".db"))
        .collect();
    months.sort();
    assert_eq!(months, ["2026-11.db", "2026-12.db", "2027-01.db"]);

    let ask = |node: Option<&str>, user: Option<&str>| Ask {
        node: node.map(Into::into),
        user: user.map(Into::into),
        ..all.clone()
    };
    let list = store.activity(&ask(Some("list"), None)).unwrap();
    assert_eq!(whats(&list), ["c", "b", "late", "november"]);
    let sam = store.activity(&ask(None, Some("sam"))).unwrap();
    assert_eq!(whats(&sam), ["c", "a", "november"]);
    let both = store.activity(&ask(Some("page"), Some("dana"))).unwrap();
    assert_eq!(whats(&both), ["d"]);

    // Page by page gives the same.
    let pages = |mut ask: Ask| {
        let mut paged = Vec::new();
        loop {
            let page = store.activity(&ask).unwrap();
            assert!(page.len() <= ask.limit);
            let Some(last) = page.last() else {
                return paged;
            };
            ask.before = Some((last.by.at, last.number));
            paged.extend(page);
        }
    };
    let two = Ask {
        limit: 2,
        ..Ask::default()
    };
    assert_eq!(pages(two.clone()), lines);

    // So does looking in several places, also when one is in another. What is in
    // neither is left out.
    let within = |places: &[&str]| Ask {
        within: places.iter().map(|place| (*place).to_owned()).collect(),
        ..two.clone()
    };
    assert_eq!(pages(within(&["list"])), list);
    assert_eq!(pages(within(&["page", "nowhere", "list"])), lines);
    assert_eq!(pages(within(&["page", "top"])), lines);
    assert_eq!(pages(within(&["nowhere"])), []);
    let dana = Ask {
        user: Some("dana".into()),
        ..within(&["page", "list"])
    };
    assert_eq!(whats(&pages(dana)), ["d", "b", "late"]);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn many_changes_go_to_the_logs_without_being_asked() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for n in 0..210 {
        say(&store, "page", "sam", NEW_YEAR + n, "x");
    }
    assert!(folder.path().join("logs/2027-01.db").exists());
}

#[test]
fn opening_again_within_minutes_is_one_line() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let open = |node: &str, item: Option<&str>, user: &str, at: Time| {
        let by = By {
            user: Some(user.into()),
            at,
            ..By::default()
        };
        store.opened(Opened {
            node: node.into(),
            item: item.map(Into::into),
            by,
        });
    };
    open("page", None, "sam", NEW_YEAR);
    open("page", None, "sam", NEW_YEAR + 4 * MINUTE);
    open("page", None, "dana", NEW_YEAR + 4 * MINUTE);
    open("list", Some("thing a"), "sam", NEW_YEAR + 5 * MINUTE);
    store.tidy().unwrap();
    // This joins a line that is in the file by now.
    open("page", None, "sam", NEW_YEAR + 8 * MINUTE);
    open("page", None, "sam", NEW_YEAR + 30 * MINUTE);
    open("page", None, "sam", NEW_YEAR - 60 * MINUTE);

    let seen = store
        .openings(&Ask {
            limit: 100,
            ..Ask::default()
        })
        .unwrap();
    let seen: Vec<_> = seen
        .iter()
        .map(|o| {
            let minutes = |at| (at - NEW_YEAR) / MINUTE;
            let user = o.user.as_deref().unwrap();
            (
                &*o.node,
                o.item.as_deref(),
                user,
                minutes(o.first),
                minutes(o.last),
                o.times,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("page", None, "sam", 30, 30, 1),
            ("list", Some("thing a"), "sam", 5, 5, 1),
            ("page", None, "dana", 4, 4, 1),
            ("page", None, "sam", 0, 8, 3),
            ("page", None, "sam", -60, -60, 1),
        ]
    );
    // Closing the store writes down the rest.
    open("page", None, "lee", NEW_YEAR);
    drop(store);
    let store = Store::open(folder.path()).unwrap();
    let lee = Ask {
        user: Some("lee".into()),
        limit: 9,
        ..Ask::default()
    };
    assert_eq!(store.openings(&lee).unwrap().len(), 1);
}

#[test]
fn an_older_central_database_does_not_hide_new_lines() {
    let folder = tempfile::tempdir().unwrap();
    drop(prepared(folder.path()));
    let central = folder.path().join("org.db");
    let old = std::fs::read(&central).unwrap();
    let store = Store::open(folder.path()).unwrap();
    say(&store, "page", "sam", NEW_YEAR, "before");
    drop(store);
    std::fs::write(&central, old).unwrap();
    // The next line gets the same number as the one before.
    let store = Store::open(folder.path()).unwrap();
    say(&store, "page", "sam", NEW_YEAR, "after");
    let lines = store
        .activity(&Ask {
            limit: 9,
            ..Ask::default()
        })
        .unwrap();
    assert_eq!(lines[0].number, lines[1].number);
    let mut whats = whats(&lines);
    whats.sort_unstable();
    assert_eq!(whats, ["after", "before"]);
}

fn blob(store: &Store, bytes: &str) -> Held {
    store.put_blob("files", &mut bytes.as_bytes()).unwrap()
}

fn write(store: &Store, held: Held) {
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save("page", page(), by(5, ""), Base::Touched(1000), changes);
    save.blobs = vec![held];
    store.save(save).unwrap();
}

fn attach(store: &Store, node: &str, held: Vec<Held>) {
    let ids: Vec<_> = held.iter().map(|h| h.blob().id.clone()).collect();
    let changes = vec![Change::Put(thing("a", json!({ "files": ids })))];
    let mut save = save(node, things(), by(5, ""), Base::Touched(1000), changes);
    save.blobs = held;
    store.save(save).unwrap();
}

fn delete(store: &Store, node: &str) {
    let base = store.entry(node).unwrap().rev;
    let gone = Delete {
        node: node.into(),
        by: by(9, ""),
        base,
        said: vec![],
    };
    store.delete(gone).unwrap();
}

#[test]
fn cleaning_up_removes_only_what_nothing_needs() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("other", Some("top"), things(), by(2, "")))
        .unwrap();
    let there = |bytes: &str| store.read_blob(&blob_name(bytes)).is_ok();
    let nothing = Cleaned::default();

    let held = blob(&store, "held");
    drop(blob(&store, "forgotten"));
    assert_eq!(store.clean_up().unwrap(), removed(1, 9));
    assert!(there("held") && !there("forgotten"));

    // An old version of a file still needs its contents.
    write(&store, held);
    write(&store, blob(&store, "newer"));
    // So does a record that has let go of a file, and two nodes share one.
    attach(
        &store,
        "list",
        vec![blob(&store, "once in a list"), blob(&store, "shared")],
    );
    attach(&store, "list", vec![]);
    attach(&store, "other", vec![blob(&store, "shared")]);
    assert_eq!(store.clean_up().unwrap(), nothing);

    delete(&store, "list");
    assert_eq!(store.clean_up().unwrap(), removed(1, 14));
    assert!(there("shared") && !there("once in a list"));
    delete(&store, "other");
    delete(&store, "page");
    assert_eq!(store.clean_up().unwrap(), removed(3, 15));
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// So many small blobs, with this in them. Sealing adds 88 bytes to each.
fn removed(blobs: u64, bytes: u64) -> Cleaned {
    let bytes = bytes + blobs * 88;
    Cleaned { blobs, bytes }
}

fn blob_name(bytes: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    crate::Hash::from(hasher).to_string()
}

#[test]
fn cleaning_up_stops_at_a_file_it_cannot_explain() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    attach(&store, "list", vec![blob(&store, "needed")]);
    drop(store);
    let nodes = folder.path().join("nodes");
    std::fs::copy(nodes.join("list.db"), nodes.join("lost.db")).unwrap();
    let store = Store::open(folder.path()).unwrap();
    drop(blob(&store, "forgotten"));
    let refused = store.clean_up().unwrap_err();
    assert!(
        matches!(&refused, Error::Refused { why } if why.contains("node lost")),
        "{refused}"
    );
    assert!(store.read_blob(&blob_name("forgotten")).is_ok());
}

#[test]
fn cleaning_up_while_everybody_saves_takes_nothing_in_use() {
    let folder = tempfile::tempdir().unwrap();
    let store = &prepared(folder.path());
    let done = &AtomicBool::new(false);
    let cleaned = std::thread::scope(|scope| {
        let cleaner = scope.spawn(move || {
            let mut cleaned = 0;
            while !done.load(Ordering::Relaxed) {
                cleaned += store.clean_up().unwrap().blobs;
                store.tidy().unwrap();
            }
            cleaned
        });
        let savers: Vec<_> = (0..4)
            .map(|who| {
                scope.spawn(move || {
                    // The same few blobs again and again, in nodes that come and
                    // go, so each is needed and not needed all the time.
                    for n in 0..25 {
                        let id = format!("n{who}");
                        store
                            .create(create(&id, Some("top"), things(), by(5, "")))
                            .unwrap();
                        let bytes = format!("blob {}", (n + who) % 3);
                        attach(store, &id, vec![blob(store, &bytes)]);
                        assert!(store.read_blob(&blob_name(&bytes)).is_ok(), "{who} {n}");
                        delete(store, &id);
                    }
                })
            })
            .collect();
        let saved: Vec<_> = savers.into_iter().map(|t| t.join()).collect();
        done.store(true, Ordering::Relaxed);
        let cleaned = cleaner.join().unwrap();
        assert!(saved.iter().all(Result::is_ok));
        cleaned
    });
    assert!(cleaned > 0, "it never had anything to do");
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn files_nobody_uses_are_closed() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("other", Some("top"), things(), by(2, "")))
        .unwrap();
    assert_eq!(store.open_node_files(), 2);
    store.tidy().unwrap();
    attach(&store, "list", vec![]);
    store.tidy().unwrap();
    assert_eq!(
        store.open_node_files(),
        1,
        "only the one that was used since"
    );
    store.tidy().unwrap();
    assert_eq!(store.open_node_files(), 0);
    // Closed properly, so its log is part of the file and gone.
    assert!(!folder.path().join("nodes/list.db-wal").exists());
    assert!(store.record("list", "thing", "a").unwrap().it.is_some());
}
