//! Totals below a folder, questions about a folder's logs, what points at what,
//! and what changed since a revision.

use super::dump::recount;
use super::kinds::*;
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Activity, Change, Moved, json};
use std::path::Path;

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    for (id, parent) in [("a", "top"), ("b", "top"), ("in-a", "a")] {
        store
            .create(create(id, Some(parent), page(), by(2, "")))
            .unwrap();
    }
    store
        .create(create("list", Some("in-a"), things(), by(2, "")))
        .unwrap();
    store
}

fn write(store: &Store, node: &str, bytes: &str) {
    let held = store.put_blob("text", &mut bytes.as_bytes()).unwrap();
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save(node, page(), by(5, ""), Base::Touched(1000), changes);
    save.blobs = vec![held];
    store.save(save).unwrap();
}

fn put(store: &Store, node: &str, changes: Vec<Change>) -> Saved {
    store
        .save(save(
            node,
            things(),
            by(5, ""),
            Base::Touched(1000),
            changes,
        ))
        .unwrap()
}

fn edit(store: &Store, node: &str, to: To) {
    let base = store.entry(node).unwrap().rev;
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

/// A picture that a node looks like counts like contents, and stays for undo as long as
/// the node does. Nobody gets the one of another node by knowing its name.
#[test]
fn a_picture_stays_with_the_node_that_looks_like_it() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let look = |picture: &str| json!({ "picture": picture });
    let paint = |bytes: &str| {
        let held = store.put_blob("picture", &mut bytes.as_bytes()).unwrap();
        let picture = held.blob().id.clone();
        let to = To::Look {
            look: look(&picture),
            picture: Some(picture.clone()),
            held: Some(held),
        };
        edit(&store, "in-a", to);
        picture
    };
    let used = |node: &str| {
        let total = store.total(node).unwrap();
        (total.now, total.old)
    };
    write(&store, "in-a", "12345");
    let red = paint("red");
    let blue = paint("blue!");
    assert_eq!(store.entry("in-a").unwrap().look, look(&blue));
    assert_eq!((used("in-a"), used("top")), ((10, 3), (10, 3)));
    assert_eq!(store.usage("in-a").unwrap()["picture"].old, 3);
    // Other contents do not forget it.
    write(&store, "in-a", "123456");
    assert_eq!(used("top"), (11, 8));

    // Nothing holds either of them any more, and both are still needed.
    assert_eq!(store.clean_up().unwrap().blobs, 0);
    let bytes = |id: &str| store.read_blob_from(id, 0).map(|_| ());
    assert!(bytes(&red).is_ok() && bytes(&blue).is_ok());
    assert_eq!(store.moment().unwrap().mentioned().unwrap().len(), 4);

    // Back to the first one, which is known, and then to nothing.
    let known = |node: &str| {
        let base = store.entry(node).unwrap().rev;
        store.edit(Edit {
            node: node.into(),
            by: by(9, ""),
            base,
            to: To::Look {
                look: look(&red),
                picture: Some(red.clone()),
                held: None,
            },
            said: vec![],
            tell: vec![],
        })
    };
    assert!(matches!(known("b"), Err(Error::NoBlob { .. })));
    assert_eq!(store.entry("b").unwrap().look, json!(null));
    known("in-a").unwrap();
    assert_eq!(used("top"), (9, 10));
    let was = &store.changes_of("in-a", None, 1).unwrap()[0];
    assert_eq!(
        (&*was.what, &was.was),
        ("look", &json!({ "look": look(&blue) }))
    );
    let nothing = To::Look {
        look: json!(null),
        picture: None,
        held: None,
    };
    edit(&store, "in-a", nothing);
    assert_eq!(used("top"), (6, 13));
    drop(store);

    let store = Store::open(folder.path()).unwrap();
    assert_eq!(store.entry("in-a").unwrap().look, json!(null));
    let gone = |node: &str| {
        let base = store.entry(node).unwrap().rev;
        store.delete(Delete {
            node: node.into(),
            by: by(9, ""),
            base,
            said: vec![],
        })
    };
    gone("list").unwrap();
    gone("in-a").unwrap();
    assert_eq!(store.total("top").unwrap(), Usage::default());
    // Two pictures and two versions of the contents.
    assert_eq!(store.clean_up().unwrap().blobs, 4);
}

/// Whether there is anything in a node, whatever was thrown away in it.
#[test]
fn a_node_knows_whether_anything_is_in_it() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let filled = |node: &str| {
        let own = store.entry(node).unwrap().filled;
        let mut listed = store.children("top", None, 10).unwrap().into_iter();
        let listed = listed.find(|entry| entry.id == node).unwrap().filled;
        assert_eq!(own, listed, "{node}");
        own
    };
    assert!(filled("a") && !filled("b"));
    edit(&store, "in-a", To::Trashed(true));
    assert!(!filled("a"));
    edit(&store, "in-a", To::Trashed(false));
    let there = To::Place {
        parent: "b".into(),
        name: "in-b".into(),
    };
    edit(&store, "in-a", there);
    assert!(!filled("a") && filled("b"));
}

#[test]
fn a_total_is_always_everything_below() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let total = |node: &str| {
        let total = store.total(node).unwrap();
        assert_eq!(store.entry(node).unwrap().total, total);
        assert_eq!(recount(folder.path()), Vec::<String>::new());
        (total.now, total.old)
    };
    write(&store, "in-a", "12345");
    write(&store, "in-a", "123");
    write(&store, "b", "1234567");
    assert_eq!(
        [total("in-a"), total("a"), total("b"), total("top")],
        [(3, 5), (3, 5), (7, 0), (10, 5)]
    );

    put(
        &store,
        "list",
        vec![Change::Put(thing("x", json!({ "rank": 1 })))],
    );
    assert_eq!(total("top"), (10 + 10, 5));
    std::fs::write(store.folder("list").unwrap().join("pack"), "1234").unwrap();
    store.measure("list").unwrap();
    assert_eq!(total("a"), (3 + 10 + 4, 5));

    // It moves with everything in it, and does not stop counting in the trash.
    edit(
        &store,
        "in-a",
        To::Place {
            parent: "b".into(),
            name: "moved".into(),
        },
    );
    assert_eq!(
        [total("a"), total("b"), total("top")],
        [(0, 0), (24, 5), (24, 5)]
    );
    edit(&store, "in-a", To::Trashed(true));
    assert_eq!(total("top"), (24, 5));
    for node in ["list", "in-a"] {
        let base = store.entry(node).unwrap().rev;
        let gone = Delete {
            node: node.into(),
            by: by(9, ""),
            base,
            said: vec![],
        };
        store.delete(gone).unwrap();
    }
    assert_eq!([total("b"), total("top")], [(7, 0), (7, 0)]);
    assert!(matches!(store.total("nobody"), Err(Error::NotFound { .. })));
}

/// How much of a folder is in the trash, for people who are not to know.
#[test]
fn the_trash_is_counted_apart() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let sizes = |node: &str| {
        let entry = store.entry(node).unwrap();
        assert_eq!(recount(folder.path()), Vec::<String>::new());
        (entry.total.now, entry.in_trash)
    };
    write(&store, "in-a", "12345");
    write(&store, "b", "1234567");
    assert_eq!([sizes("a"), sizes("top")], [(5, 0), (12, 0)]);

    // For the thing itself, nothing is in the trash.
    edit(&store, "in-a", To::Trashed(true));
    let now = [sizes("in-a"), sizes("a"), sizes("top")];
    assert_eq!(now, [(5, 0), (5, 5), (12, 5)]);
    // The folder goes as well, and counts once. Somebody writes to what is in it.
    edit(&store, "a", To::Trashed(true));
    assert_eq!([sizes("a"), sizes("top")], [(5, 5), (12, 5)]);
    write(&store, "in-a", "123456789");
    assert_eq!([sizes("a"), sizes("top")], [(9, 9), (16, 9)]);

    // Taken out one after the other, the outer one first.
    edit(&store, "a", To::Trashed(false));
    assert_eq!([sizes("a"), sizes("top")], [(9, 9), (16, 9)]);
    // In the trash it can still be moved.
    let there = To::Place {
        parent: "top".into(),
        name: "elsewhere".into(),
    };
    edit(&store, "in-a", there);
    assert_eq!([sizes("a"), sizes("top")], [(0, 0), (16, 9)]);
    edit(&store, "in-a", To::Trashed(false));
    assert_eq!(sizes("top"), (16, 0));

    // Gone for good.
    edit(&store, "b", To::Trashed(true));
    assert_eq!(sizes("top"), (16, 7));
    store
        .delete(Delete {
            node: "b".into(),
            by: by(9, ""),
            base: store.entry("b").unwrap().rev,
            said: vec![],
        })
        .unwrap();
    assert_eq!(sizes("top"), (9, 0));
}

#[test]
fn a_folder_shows_what_happened_in_it_at_the_time() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let minute = 60_000;
    // From the last day of a year to the first of the next.
    let start = 1_798_761_600_000 - 2 * minute;
    let say = |node: &str, n: i64, what: &str, through: Option<&str>| {
        let kind = if node == "list" { things() } else { page() };
        let mut save = save(
            node,
            kind,
            by(start + n * minute, ""),
            Base::Touched(1000),
            vec![],
        );
        save.by.through = through.map(Into::into);
        let values = fields(json!({ "what": what, "title": "x" }));
        save.outcome.activity = vec![Activity::new("said", values)];
        store.save(save).unwrap();
        let who = By {
            through: through.map(Into::into),
            ..by(start + n * minute, "")
        };
        store.opened(Opened {
            node: node.into(),
            item: Some(what.into()),
            by: who,
        });
    };
    say("list", 0, "one", None);
    say("b", 1, "two", Some("claude"));
    say("in-a", 2, "three", Some("claude"));
    store.tidy().unwrap();
    edit(
        &store,
        "in-a",
        To::Place {
            parent: "b".into(),
            name: "moved".into(),
        },
    );
    say("list", 3, "four", None);

    let ask = |ask: Ask| {
        let ask = Ask { limit: 9, ..ask };
        let said = store.activity(&ask).unwrap();
        let said: Vec<_> = said
            .iter()
            .map(|l| l.line.values["what"].as_str().unwrap().to_owned())
            .collect();
        let opened = store.openings(&ask).unwrap();
        let opened: Vec<_> = opened.into_iter().map(|o| o.item.unwrap()).collect();
        assert_eq!(said, opened, "both lists answer alike to {ask:?}");
        said
    };
    let below = |node: &str| Ask {
        below: Some(node.into()),
        ..Ask::default()
    };
    assert_eq!(ask(below("top")), ["four", "three", "two", "one"]);
    assert_eq!(
        ask(below("a")),
        ["three", "one"],
        "what happened while it was there"
    );
    assert_eq!(ask(below("b")), ["four", "two"]);
    assert_eq!(ask(below("in-a")), ["four", "three", "one"]);
    let claude = Ask {
        through: Some("claude".into()),
        ..below("top")
    };
    assert_eq!(ask(claude), ["three", "two"]);
    let since = |n: i64| Ask {
        since: Some(start + n * minute),
        ..below("top")
    };
    assert_eq!(ask(since(1)), ["four", "three", "two"]);
    assert_eq!(
        ask(Ask {
            node: Some("list".into()),
            ..since(0)
        }),
        ["four", "one"]
    );
    let first = store
        .activity(&Ask {
            limit: 2,
            ..below("top")
        })
        .unwrap()
        .pop()
        .unwrap();
    let next = Ask {
        before: Some((first.by.at, first.number)),
        limit: 9,
        ..below("top")
    };
    assert_eq!(store.activity(&next).unwrap().len(), 2);
}

#[test]
fn a_line_can_name_who_really_did_it() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let mut save = save("list", things(), by(5, ""), Base::Whole(0), vec![]);
    save.by.through = Some("git".into());
    let line = Activity::new("said", fields(json!({ "what": "pushed", "title": "x" })));
    let found = Activity {
        by: Some("lee".into()),
        ..line.clone()
    };
    save.outcome.activity = vec![line, found];
    store.save(save).unwrap();
    let lines = store
        .activity(&Ask {
            limit: 9,
            ..Ask::default()
        })
        .unwrap();
    let who: Vec<_> = lines
        .iter()
        .map(|l| (l.by.user.as_deref(), l.by.through.as_deref()))
        .collect();
    assert_eq!(who, [(Some("lee"), None), (Some("sam"), Some("git"))]);
    let lee = Ask {
        user: Some("lee".into()),
        limit: 9,
        ..Ask::default()
    };
    assert_eq!(store.activity(&lee).unwrap().len(), 1);
}

#[test]
fn whatever_points_at_a_node_is_found() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let pointing = || -> Vec<(String, String)> {
        let found = store.pointing_at("b", None, 99).unwrap();
        found.into_iter().map(|p| (p.from, p.to)).collect()
    };
    let expect = |expected: &[(&str, &str)]| {
        let expected: Vec<_> = expected
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(pointing(), expected);
        assert_eq!(recount(folder.path()), Vec::<String>::new());
    };
    let about = |id: &str, to: &[&str]| Change::Put(thing(id, json!({ "about": to })));
    put(
        &store,
        "list",
        vec![
            about("x", &["node:b", "node:a", "not a ref", "node:b#thing/1"]),
            about("y y", &["node:b/src/main.rs"]),
            about("z", &["node:a"]),
        ],
    );
    edit(&store, "in-a", To::Link(Some("node:b".into())));
    store
        .point(
            "node:a",
            vec!["node:b".into(), "node:b".into(), "node:a".into()],
        )
        .unwrap();
    store
        .point("node:list#thing/x", vec!["node:b".into()])
        .unwrap();
    let all = [
        ("node:a", "node:b"),
        ("node:in-a", "node:b"),
        ("node:list#thing/x", "node:b"),
        ("node:list#thing/x", "node:b#thing/1"),
        ("node:list#thing/y%20y", "node:b/src/main.rs"),
    ];
    expect(&all);
    let page = store.pointing_at("b", None, 3).unwrap();
    assert_eq!(store.pointing_at("b", page.last(), 99).unwrap().len(), 2);

    // Text and fields are replaced each by itself.
    put(&store, "list", vec![about("x", &["node:a"])]);
    expect(&[all[0], all[1], all[2], all[4]]);
    store.point("node:a", vec![]).unwrap();
    edit(&store, "in-a", To::Link(None));
    expect(&[all[2], all[4]]);
    put(&store, "list", vec![remove("x")]);
    expect(&[all[4]]);
    let base = store.entry("list").unwrap().rev;
    let gone = Delete {
        node: "list".into(),
        by: by(9, ""),
        base,
        said: vec![],
    };
    store.delete(gone).unwrap();
    expect(&[]);
    assert!(store.point("no ref", vec![]).is_err());
    assert!(matches!(
        store.point("node:nobody", vec![]),
        Err(Error::NotFound { .. })
    ));
}

#[test]
fn what_changed_is_each_record_once_and_whole_revisions() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let set = |id: &str, rank: i64| Change::Put(thing(id, json!({ "rank": rank })));
    put(&store, "list", vec![set("a", 1), set("b", 1), set("c", 1)]);
    put(&store, "list", vec![set("b", 2)]);
    put(&store, "list", vec![set("d", 3), set("e", 3), remove("c")]);
    put(&store, "list", vec![set("d", 4)]);
    let changed = |after: i64, limit: usize| -> Vec<(String, i64, bool)> {
        let found: Seen<Vec<Moved>> = store.changed("list", "thing", after, limit).unwrap();
        assert_eq!(found.rev, 4);
        found
            .it
            .into_iter()
            .map(|m| (m.id, m.rev, m.removed))
            .collect()
    };
    let all = [
        ("a", 1, false),
        ("b", 2, false),
        ("c", 3, true),
        ("e", 3, false),
        ("d", 4, false),
    ];
    let all = all.map(|(id, rev, removed)| (id.to_owned(), rev, removed));
    assert_eq!(changed(0, 99), all);
    assert_eq!(changed(2, 1), all[2..4], "a revision is never cut in two");
    let mut paged = Vec::new();
    while let page @ [_, ..] =
        &changed(paged.last().map_or(0, |(_, rev, _): &(_, i64, _)| *rev), 1)[..]
    {
        paged.extend_from_slice(page);
    }
    assert_eq!(paged, all);
    assert_eq!(changed(4, 9), []);
    assert_eq!(store.changed("b", "thing", 0, 9).unwrap(), Seen::default());
}
