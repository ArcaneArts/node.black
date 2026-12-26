//! Notices, runners that are asked to run, secrets, folders, and records in
//! nodes that are not made of them.

use super::dump::recount;
use super::kinds::*;
use crate::types::*;
use crate::{Error, Limits, Secret, Storage, Store};
use nbk_driver::{Change, Outcome, To as Whom, Value, Wake, json};
use std::io::Read;
use std::path::Path;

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

fn tell(user: &str, group: Option<&str>, value: Value) -> Tell {
    Tell {
        user: user.into(),
        group: group.map(Into::into),
        value,
        blob: None,
    }
}

/// Saves nothing but what else comes with a change, in the list and in the page,
/// because the two go different ways.
fn on(store: &Store, node: &str, at: i64, with: impl FnOnce(&mut Save)) -> Saved {
    let kind = if node == "list" { things() } else { page() };
    let mut save = save(node, kind, by(at, ""), Base::Touched(1000), vec![]);
    with(&mut save);
    store.save(save).unwrap()
}

#[test]
fn notices_wait_until_they_are_seen_and_count_up() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for (n, node) in ["list", "page", "list"].into_iter().enumerate() {
        on(&store, node, 10 + n as i64, |save| {
            let refused = tell("dana", Some("refused"), json!(n));
            save.tell = vec![
                refused,
                tell("dana", None, json!("each one")),
                tell("lee", None, json!(n)),
            ];
        });
    }
    store
        .tell(
            "page",
            by(20, ""),
            vec![tell("dana", Some("refused"), json!("alone"))],
        )
        .unwrap();

    let told = |unseen, before| -> Vec<(String, u64, Value, i64)> {
        let found = store.notices("dana", unseen, None, before, 100).unwrap();
        found
            .into_iter()
            .map(|n| (n.node, n.times, n.value, n.by.at))
            .collect()
    };
    let expected = [
        ("page".to_owned(), 2, json!("alone"), 20),
        ("list".to_owned(), 1, json!("each one"), 12),
        ("list".to_owned(), 2, json!(2), 12),
        ("page".to_owned(), 1, json!("each one"), 11),
        ("list".to_owned(), 1, json!("each one"), 10),
    ];
    assert_eq!(told(false, None), expected);
    assert_eq!(store.count_unseen("dana").unwrap(), 5);
    let second = store.notices("dana", false, None, None, 2).unwrap()[1].number;
    let of = |kinds: &[String]| {
        let found = store.notices("dana", true, Some(kinds), None, 100);
        found
            .unwrap()
            .into_iter()
            .map(|it| it.node)
            .collect::<Vec<_>>()
    };
    let ids = [things().id.clone(), page().id.clone()];
    assert_eq!(of(&ids[1..]), ["page", "page"]);
    assert_eq!(of(&ids).len(), 5);
    assert!(of(&[]).is_empty());
    assert_eq!(told(true, Some(second)), expected[2..]);

    store.see("dana", Which::Node("page".into()), 30).unwrap();
    assert_eq!(store.count_unseen("dana").unwrap(), 3);
    store.see("dana", Which::These(vec![second]), 31).unwrap();
    // One that was seen does not count up any more.
    store
        .tell(
            "page",
            by(40, ""),
            vec![tell("dana", Some("refused"), json!("new"))],
        )
        .unwrap();
    assert_eq!(
        told(true, None)[0],
        ("page".to_owned(), 1, json!("new"), 40)
    );
    store.see("dana", Which::All, 50).unwrap();
    assert_eq!(store.count_unseen("dana").unwrap(), 0);
    let seen: Vec<_> = store.notices("dana", false, None, None, 9).unwrap();
    let seen: Vec<_> = seen.iter().map(|n| n.seen.unwrap()).collect();
    assert_eq!(seen, [50, 30, 31, 50, 30, 50]);
    assert_eq!(store.count_unseen("lee").unwrap(), 3);

    let forgotten = Outcome::default().tell(Whom::Everyone, "x", &thing("a", json!({})));
    for (node, kind) in [("list", things()), ("page", page())] {
        let mut save = save(node, kind, by(60, ""), Base::Touched(1000), vec![]);
        save.outcome = forgotten.clone();
        let refused = store.save(save).unwrap_err();
        assert!(
            refused.to_string().contains("nobody said who gets"),
            "{refused}"
        );
    }
}

#[test]
fn a_runner_that_was_asked_to_run_is_never_forgotten() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for node in ["list", "page"] {
        let ask = |now: i64, at: i64| {
            on(&store, node, now, |save| {
                save.outcome.wakes = vec![Wake {
                    runner: "send".into(),
                    at,
                    mine: false,
                }];
            });
        };
        let due = |by: i64| -> Vec<(i64, i64)> {
            let due = store.due(by, 9).unwrap();
            due.iter().map(|d| (d.at, d.number)).collect()
        };
        let run = |now: i64, number: i64, again: Option<i64>| {
            on(&store, node, now, |save| {
                save.runner = Some("send".into());
                save.woken = Some(("send".into(), number));
                save.outcome.memo = json!(now);
                let again = again.map(|at| Wake {
                    runner: "send".into(),
                    at,
                    mine: false,
                });
                save.outcome.wakes = again.into_iter().collect();
            });
            assert_eq!(store.memo(node, "send").unwrap(), json!(now));
        };
        assert_eq!(store.next_wake().unwrap(), None);
        ask(100, 200);
        assert_eq!((due(199), store.next_wake().unwrap()), (vec![], Some(200)));
        ask(100, 300); // It runs sooner than that anyway.
        ask(100, 150); // Sooner than it was going to.
        let found = due(1000);
        assert_eq!((found.len(), found[0].0), (1, 150));

        // While it runs somebody asks again, for now, and for a time long gone,
        // and the clock is set back.
        ask(151, 151);
        ask(90, 0);
        run(150, found[0].1, None);
        let found = due(151);
        assert_eq!(
            (found.len(), found[0].0),
            (1, 0),
            "asked for twice, one run is enough"
        );
        // It has more to do, and says so in the same save.
        run(152, found[0].1, Some(400));
        assert_eq!((due(399), due(400).len()), (vec![], 1));
        run(400, due(400)[0].1, None);
        assert_eq!(store.next_wake().unwrap(), None);
    }
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn any_node_can_have_records_next_to_its_contents() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let write = |bytes: &str, base: i64| {
        let held = store.put_blob("text", &mut bytes.as_bytes()).unwrap();
        let changes = vec![Change::Contents(held.blob().clone())];
        let mut save = save(
            "page",
            page_with_things(),
            by(5, ""),
            Base::Whole(base),
            changes,
        );
        save.blobs = vec![held];
        store.save(save)
    };
    let comment = |id: &str, base: i64| {
        let held = store.put_blob("text", &mut &b"pic"[..]).unwrap();
        let put = Change::Put(thing(id, json!({ "cover": held.blob().id })));
        let mut save = save(
            "page",
            page_with_things(),
            by(6, ""),
            Base::Whole(base),
            vec![put],
        );
        save.blobs = vec![held];
        store.save(save)
    };
    let file = folder.path().join("nodes/page.db");
    assert_eq!(write("hello", 1).unwrap().rev, 2);
    assert_eq!(store.entry("page").unwrap().inside, None);
    assert!(!file.exists());

    // The two count their own revisions.
    assert!(matches!(
        comment("a", 7),
        Err(Error::Stale { current: 0, .. })
    ));
    assert!(!file.exists(), "a refused first comment leaves no file");
    assert_eq!(comment("a", 0).unwrap().rev, 1);
    assert_eq!(comment("b", 1).unwrap().rev, 2);
    assert_eq!(write("hello again", 2).unwrap().rev, 3);
    let entry = store.entry("page").unwrap();
    assert_eq!(
        (entry.rev, entry.inside, entry.bytes),
        (3, Some(2), Some(11))
    );
    // Both use the same label, and each is counted once.
    assert_eq!(
        store.usage("page").unwrap()["text"],
        Usage {
            now: 11 + 3 + 3,
            old: 5
        }
    );

    let mut both = save(
        "page",
        page_with_things(),
        by(7, ""),
        Base::Whole(2),
        vec![],
    );
    let contents = store.contents("page").unwrap().it.unwrap();
    both.outcome.changes = vec![
        Change::Put(thing("c", json!({}))),
        Change::Contents(contents),
    ];
    let refused = store.save(both).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "contents and records cannot be changed in one go"
    );
    let gone = Delete {
        node: "page".into(),
        by: by(9, ""),
        base: 3,
        said: vec![],
    };
    store.delete(gone).unwrap();
    assert!(!file.exists());
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn a_blob_can_be_read_from_the_middle() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let bytes: Vec<u8> = (0..300_000_u32).map(|n| (n % 251) as u8).collect();
    let held = store.put_blob("video", &mut &bytes[..]).unwrap();
    for from in [0, 1, 131_072, 299_999, 300_000, 900_000] {
        let mut read = Vec::new();
        let mut reader = store.read_blob_from(&held.blob().id, from).unwrap();
        reader.read_to_end(&mut read).unwrap();
        assert!(
            read == bytes[(from as usize).min(bytes.len())..],
            "from {from}"
        );
    }
}

fn keep(store: &Store, node: &str, name: &str, secret: Option<&str>) {
    let base = store.entry(node).unwrap().rev;
    let to = To::Secret {
        name: name.into(),
        secret: secret.map(Secret::new),
    };
    let edit = Edit {
        node: node.into(),
        by: by(9, ""),
        base,
        to,
        said: vec![],
        tell: vec![],
    };
    store.edit(edit).unwrap();
}

#[test]
fn secrets_are_nowhere_in_the_open() {
    let folder = tempfile::tempdir().unwrap();
    let (data, key) = (folder.path().join("data"), folder.path().join("key"));
    let open = || Store::open_with_key(&data, Limits::default(), &key).unwrap();
    let store = open();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    let secret = "correct horse battery staple";
    keep(&store, "list", "mail", Some("purple zebra"));
    keep(&store, "list", "mail", Some(secret));
    keep(&store, "top", "mail", Some(secret));
    keep(&store, "top", "gone", Some(secret));
    keep(&store, "top", "gone", None);

    let read = |store: &Store, node: &str| store.secret(node, "mail").unwrap();
    assert_eq!(read(&store, "list").unwrap().reveal(), secret.as_bytes());
    assert_eq!(store.secret("top", "gone").unwrap(), None);
    assert_eq!(store.secrets("top").unwrap(), ["mail"]);
    assert_eq!(format!("{:?}", read(&store, "list")), "Some(Secret(…))");
    let changes = format!("{:?}", store.changes(0, 100).unwrap());
    assert!(
        changes.contains("had") && !changes.contains("horse"),
        "{changes}"
    );

    // Not in any file, also not in the log that SQLite writes first.
    let search = |store_is: &str| {
        let mut folders = vec![data.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let bytes = std::fs::read(&path).unwrap();
                let found = bytes.windows(5).any(|w| w == b"horse" || w == b"zebra");
                assert!(!found, "{} while {store_is}", path.display());
            }
        }
    };
    search("open");
    drop(store);
    search("closed");
    #[cfg(unix)]
    {
        let mode = std::fs::metadata(&key).unwrap().permissions();
        let mode = std::os::unix::fs::PermissionsExt::mode(&mode);
        assert_eq!(mode & 0o777, 0o600, "only this user can read the key");
    }

    // A sealed secret opens only where it belongs.
    let central = rusqlite::Connection::open(data.join("org.db")).unwrap();
    let swap = "UPDATE secrets SET sealed = (SELECT sealed FROM secrets WHERE node = 'list')
                WHERE node = 'top'";
    central.execute(swap, []).unwrap();
    drop(central);
    let store = open();
    assert_eq!(read(&store, "list").unwrap().reveal(), secret.as_bytes());
    assert!(matches!(
        store.secret("top", "mail"),
        Err(Error::Damaged { .. })
    ));
    drop(store);

    // Without the key they are lost, and nothing pretends otherwise. A store from
    // before files were sealed opens all the same.
    std::fs::rename(&key, folder.path().join("elsewhere")).unwrap();
    super::sealing::make_older(&data);
    let store = open();
    assert!(matches!(
        store.secret("list", "mail"),
        Err(Error::Missing { .. })
    ));
    let to = To::Secret {
        name: "new".into(),
        secret: Some(Secret::new("x")),
    };
    let base = store.entry("list").unwrap().rev;
    let edit = Edit {
        node: "list".into(),
        by: by(9, ""),
        base,
        to,
        said: vec![],
        tell: vec![],
    };
    assert!(matches!(store.edit(edit), Err(Error::Missing { .. })));
    assert!(!key.exists());
}

#[test]
fn a_folder_comes_and_goes_with_its_node() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for node in ["page", "list"] {
        let its = store.folder(node).unwrap();
        assert_eq!(its, store.folder(node).unwrap());
        std::fs::create_dir(its.join("objects")).unwrap();
        std::fs::write(its.join("objects/one"), "12345").unwrap();
        std::fs::write(its.join("HEAD"), "1").unwrap();
        assert_eq!(store.measure(node).unwrap(), 6);
        assert_eq!(
            store.usage(node).unwrap()["folder"],
            Usage { now: 6, old: 0 }
        );
        let base = store.entry(node).unwrap().rev;
        let gone = Delete {
            node: node.into(),
            by: by(9, ""),
            base,
            said: vec![],
        };
        store.delete(gone).unwrap();
        assert!(!its.exists());
        assert!(matches!(store.folder(node), Err(Error::NotFound { .. })));
    }
    for outside in ["../nodes", "", ".", "/"] {
        assert!(
            matches!(store.folder(outside), Err(Error::NotFound { .. })),
            "{outside}"
        );
    }
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn a_new_node_never_takes_over_what_an_old_one_left() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let old = store.folder("list").unwrap();
    std::fs::write(old.join("secret"), "of the old one").unwrap();
    drop(store);
    // As if it was deleted and nothing on disk could be removed.
    let central = rusqlite::Connection::open(folder.path().join("org.db")).unwrap();
    central
        .execute("DELETE FROM nodes WHERE id = 'list'", [])
        .unwrap();
    central
        .execute("INSERT INTO marks VALUES ('list', 1)", [])
        .unwrap();
    let files = [folder.path().join("nodes/list.db"), old.join("secret")];
    let saved = files.each_ref().map(|f| std::fs::read(f).unwrap());
    drop(central);
    let store = prepared_again(folder.path());
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(&files[0], &saved[0]).unwrap();
    std::fs::write(&files[1], &saved[1]).unwrap();
    // Nothing says why they are there, so they are not touched.
    let kinds = [things(), page()];
    for kind in kinds.clone() {
        let refused = store.create(create("list", Some("top"), kind, by(9, "")));
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("nothing says why")
        );
    }
    for kind in kinds {
        let central = rusqlite::Connection::open(folder.path().join("org.db")).unwrap();
        central
            .execute("INSERT OR IGNORE INTO marks VALUES ('list', 1)", [])
            .unwrap();
        drop(central);
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(&files[1], &saved[1]).unwrap();
        store
            .create(create("list", Some("top"), kind, by(9, "")))
            .unwrap();
        assert!(!files[1].exists());
        let base = store.entry("list").unwrap().rev;
        let gone = Delete {
            node: "list".into(),
            by: by(9, ""),
            base,
            said: vec![],
        };
        store.delete(gone).unwrap();
    }
}

fn prepared_again(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    assert!(
        !folder.join("folders/list").exists(),
        "a mark without a node"
    );
    store
}

#[test]
fn whoever_acts_as_somebody_else_is_always_named() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let dana = || By {
        really: Some("dana".into()),
        ..by(9, "")
    };
    let mut change = save("list", things(), dana(), Base::Whole(0), vec![]);
    change.outcome.changes = vec![Change::Put(thing("a", json!({})))];
    change.outcome.activity = vec![nbk_driver::Activity::new(
        "said",
        fields(json!({ "what": "x", "title": "y" })),
    )];
    change.tell = vec![tell("lee", None, json!(1))];
    store.save(change).unwrap();
    store.opened(Opened {
        node: "list".into(),
        item: None,
        by: by(10, ""),
    });
    store.opened(Opened {
        node: "list".into(),
        item: None,
        by: dana(),
    });

    let ask = Ask {
        limit: 9,
        ..Ask::default()
    };
    let was = |by: &By| {
        assert_eq!(
            (by.user.as_deref(), by.really.as_deref()),
            (Some("sam"), Some("dana"))
        )
    };
    was(&store.changes(0, 9).unwrap().last().unwrap().by);
    was(&store.history("list", "thing", "a").unwrap()[0].by);
    was(&store.activity(&ask).unwrap()[0].by);
    was(&store.notices("lee", true, None, None, 1).unwrap()[0].by);
    let mut really: Vec<_> = store
        .openings(&ask)
        .unwrap()
        .into_iter()
        .map(|o| o.really)
        .collect();
    really.sort();
    assert_eq!(really, [None, Some("dana".into())], "two lines, not one");
}

#[test]
fn a_wake_can_be_somebodys_own() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for node in ["list", "page"] {
        let ask = |user: &str, at: i64, mine: bool| {
            on(&store, node, 10, |save| {
                save.by.user = Some(user.into());
                save.outcome.wakes = vec![Wake {
                    runner: "send".into(),
                    at,
                    mine,
                }];
            });
        };
        let due = || -> Vec<(Option<String>, i64, i64)> {
            let due = store.due(1000, 9).unwrap();
            due.into_iter().map(|d| (d.user, d.at, d.number)).collect()
        };
        let run = |number: i64| {
            on(&store, node, 1000, |save| {
                // A run as somebody keeps no memo, and is used up all the same.
                save.woken = Some(("send".into(), number));
            });
        };
        ask("sam", 100, true);
        ask("dana", 200, true);
        ask("dana", 300, false);
        // Sooner than Dana's, and still nobody else's business.
        ask("sam", 50, true);
        let found = due();
        let who: Vec<_> = found
            .iter()
            .map(|(user, at, _)| (user.as_deref(), *at))
            .collect();
        assert_eq!(who, [(Some("sam"), 50), (Some("dana"), 200), (None, 300)]);

        let (dana, sam) = (found[1].2, found[0].2);
        run(dana);
        assert_eq!(due().len(), 2);
        // Twice, without a request ID. It may not use up another one.
        run(dana);
        run(sam);
        let left = due();
        assert_eq!((left.len(), left[0].0.as_deref()), (1, None));
        run(left[0].2);
        assert_eq!(due(), []);
    }
}

/// An AI may be allowed less than whoever it works for. So what it asked for
/// stays apart from what they asked for themselves.
#[test]
fn a_wake_remembers_through_what_it_was_asked_for() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for node in ["list", "page"] {
        let ask = |through: Option<&str>, at: i64, mine: bool| {
            on(&store, node, 10, |save| {
                save.by.user = Some("sam".into());
                save.by.through = through.map(Into::into);
                save.outcome.wakes = vec![Wake {
                    runner: "send".into(),
                    at,
                    mine,
                }];
            });
        };
        let due = || {
            let due = store.due(1000, 9).unwrap();
            let due = due.into_iter().map(|d| ((d.through, d.at), d.number));
            due.collect::<Vec<_>>()
        };
        ask(Some("claude"), 100, true);
        ask(None, 200, true);
        // Sooner than its own, and no reason for Sam's to go.
        ask(Some("claude"), 50, true);
        // What the node asked for is nobody's, whoever it was that led to it.
        ask(Some("claude"), 300, false);
        let found = due();
        let who: Vec<_> = found.iter().map(|(who, _)| who.clone()).collect();
        let claude = Some("claude".to_owned());
        assert_eq!(who, [(claude, 50), (None, 200), (None, 300)]);
        on(&store, node, 1000, |save| {
            save.runner = Some("send".into());
            save.woken = Some(("send".into(), found[0].1));
        });
        assert_eq!(due(), found[1..]);
        for (_, number) in &found[1..] {
            on(&store, node, 1000, |save| {
                save.runner = Some("send".into());
                save.woken = Some(("send".into(), *number));
            });
        }
    }
}

#[test]
fn a_file_stays_as_long_as_the_notice_does() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let there = |id: &str| store.read_blob(id).is_ok();
    let mut ids = Vec::new();
    for node in ["list", "page"] {
        let held = store.put_blob("files", &mut node.as_bytes()).unwrap();
        ids.push(held.blob().id.clone());
        on(&store, node, 5, |save| {
            let blob = Some(held.blob().clone());
            save.tell = vec![Tell {
                blob,
                ..tell("lee", None, json!(node))
            }];
            save.blobs = vec![held];
        });
        let base = store.entry(node).unwrap().rev;
        let gone = Delete {
            node: node.into(),
            by: by(9, ""),
            base,
            said: vec![],
        };
        store.delete(gone).unwrap();
    }
    assert_eq!(store.clean_up().unwrap(), Cleaned::default());
    let told = store.notices("lee", true, None, None, 9).unwrap();
    let blobs: Vec<_> = told.iter().rev().map(|n| n.blob.clone().unwrap()).collect();
    assert_eq!(blobs.iter().map(|b| b.id.clone()).collect::<Vec<_>>(), ids);
    assert_eq!(blobs[0].bytes, 4);
    assert!(ids.iter().all(|id| there(id)));
    assert_eq!(recount(folder.path()), Vec::<String>::new());

    // Not one that only somebody else has.
    let blob = Some(blobs[0].clone());
    let refused = store.tell(
        "top",
        by(9, ""),
        vec![Tell {
            blob,
            ..tell("lee", None, json!(1))
        }],
    );
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("was never saved for this node")
    );
}
