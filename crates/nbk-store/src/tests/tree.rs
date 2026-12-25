//! What the tree needs: names, the trash, several changes in one step, finding
//! nodes, and the lists of changes that undo works from.

use super::dump::recount;
use super::kinds::*;
use crate::types::*;
use crate::{Error, Result, Storage, Store};
use nbk_driver::{Change, Level, Undo, json};
use std::path::Path;

fn prepared(folder: &Path) -> Store {
    let store = Store::open(folder).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
}

fn make(store: &Store, id: &str, parent: &str, name: &str) -> Result<Saved> {
    let mut new = create(id, Some(parent), page(), by(2, ""));
    new.name = name.into();
    store.create(new)
}

fn change(store: &Store, node: &str, at: i64, to: To) -> Edit {
    let base = store.entry(node).unwrap().rev;
    Edit {
        node: node.into(),
        by: by(at, ""),
        base,
        to,
        said: vec![],
        tell: vec![],
    }
}

fn edit(store: &Store, node: &str, at: i64, to: To) -> Result<Saved> {
    store.edit(change(store, node, at, to))
}

fn taken<T>(name: &str) -> Result<T> {
    Err(Error::Taken { name: name.into() })
}

fn names(entries: Vec<Entry>) -> Vec<String> {
    entries.into_iter().map(|e| e.name).collect()
}

#[test]
fn two_names_that_some_computers_mix_up_cannot_be_neighbors() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    make(&store, "a", "top", "Café").unwrap();
    make(&store, "b", "top", "zoo").unwrap();
    make(&store, "c", "top", "Apple").unwrap();
    // The accent as a letter of its own, and other capitals.
    assert_eq!(
        make(&store, "x", "top", "CAFE\u{301}").map(|_| ()),
        taken("Café")
    );
    assert_eq!(store.child("top", "cafe\u{301}").unwrap().unwrap().id, "a");
    assert_eq!(store.child("top", "cafe").unwrap(), None);

    // Sorted the way people expect, and page by page.
    assert_eq!(
        names(store.children("top", None, 9).unwrap()),
        ["Apple", "Café", "zoo"]
    );
    assert_eq!(
        names(store.children("top", Some("APPLE"), 1).unwrap()),
        ["Café"]
    );

    // A name does not stand in its own way.
    let place = |parent: &str, name: &str| To::Place {
        parent: parent.into(),
        name: name.into(),
    };
    edit(&store, "a", 3, place("top", "CAFÉ")).unwrap();
    assert_eq!(store.child("top", "café").unwrap().unwrap().name, "CAFÉ");
    assert_eq!(
        edit(&store, "b", 3, place("top", "café")).map(|_| ()),
        taken("CAFÉ")
    );
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn the_trash_keeps_the_place_and_frees_the_name() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    make(&store, "a", "top", "Plan").unwrap();
    make(&store, "b", "top", "Other").unwrap();
    make(&store, "in-a", "a", "Inside").unwrap();
    edit(&store, "a", 10, To::Trashed(true)).unwrap();
    edit(&store, "b", 20, To::Trashed(true)).unwrap();
    assert_eq!(
        edit(&store, "a", 30, To::Trashed(true)).unwrap().change,
        None,
        "it is there"
    );

    assert_eq!(
        names(store.children("top", None, 9).unwrap()),
        Vec::<String>::new()
    );
    assert_eq!(
        names(store.all_children("top", None, 9).unwrap()),
        ["Plan", "Other"]
    );
    assert_eq!(
        names(store.all_children("top", Some("a"), 9).unwrap()),
        ["Other"]
    );
    let of = |kinds: &[&str], after| store.ids_in("top", kinds, after, 9).unwrap();
    let kind = store.entry("a").unwrap().kind;
    assert_eq!(of(&["nothing", &kind], None), ["a", "b"]);
    assert_eq!(of(&[&kind], Some("a")), ["b"]);
    assert_eq!(of(&["nothing"], None), Vec::<String>::new());
    assert_eq!(names(store.children("a", None, 9).unwrap()), ["Inside"]);
    let entry = store.entry("a").unwrap();
    assert_eq!(
        (entry.parent.as_deref(), entry.trashed),
        (Some("top"), Some(10))
    );
    let first = store.trashed(None, 1).unwrap().remove(0);
    assert_eq!(first.id, "b", "the last one first");
    let next = Some((first.trashed.unwrap(), first.id));
    assert_eq!(store.trashed(next, 9).unwrap()[0].id, "a");

    make(&store, "new", "top", "PLAN").unwrap();
    assert_eq!(
        edit(&store, "a", 40, To::Trashed(false)).map(|_| ()),
        taken("PLAN")
    );
    let place = To::Place {
        parent: "top".into(),
        name: "Plan 2".into(),
    };
    edit(&store, "a", 41, place).unwrap();
    edit(&store, "a", 42, To::Trashed(false)).unwrap();
    assert_eq!(
        names(store.children("top", None, 9).unwrap()),
        ["PLAN", "Plan 2"]
    );
    let not_empty = Delete {
        node: "top".into(),
        by: by(50, ""),
        base: 1,
        said: vec![],
    };
    assert!(
        store
            .delete(not_empty)
            .unwrap_err()
            .to_string()
            .contains("is not empty")
    );
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn several_edits_are_all_made_or_none() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    make(&store, "a", "top", "A").unwrap();
    make(&store, "b", "top", "B").unwrap();
    let place = |name: &str| To::Place {
        parent: "top".into(),
        name: name.into(),
    };
    // The second is refused, so the first is not made either.
    let refused = store.edit_all(vec![
        change(&store, "a", 5, To::Limited(true)),
        change(&store, "b", 5, place("a")),
    ]);
    assert_eq!(refused.map(|_| ()), taken("A"));
    assert_eq!(store.all_limited().unwrap(), Vec::<String>::new());

    // They swap names. Each edit is based on what was there before all of it.
    let mut swap = vec![
        change(&store, "a", 6, place("for a moment")),
        change(&store, "b", 6, place("A")),
        change(&store, "a", 6, place("B")),
    ];
    swap[0].by.request = Some("swap".into());
    let saved = store.edit_all(swap.clone()).unwrap();
    assert_eq!(names(store.children("top", None, 9).unwrap()), ["A", "B"]);
    assert_eq!(store.child("top", "A").unwrap().unwrap().id, "b");
    let what: Vec<_> = saved.iter().map(|s| (&*s.node, s.rev)).collect();
    assert_eq!(what, [("a", 2), ("b", 2), ("a", 3)]);
    let numbers: Vec<_> = saved.iter().map(|s| s.change.unwrap()).collect();
    assert_eq!(store.changed_by_request("swap").unwrap(), numbers);

    let again = store.edit_all(swap).unwrap();
    let expected: Vec<_> = saved
        .into_iter()
        .map(|s| Saved {
            repeated: true,
            ..s
        })
        .collect();
    assert_eq!(again, expected);
    let stale = Edit {
        base: 2,
        ..change(&store, "a", 7, To::Limited(true))
    };
    let stale = store.edit_all(vec![change(&store, "b", 7, To::Limited(true)), stale]);
    assert!(
        matches!(stale, Err(Error::Stale { current: 3, .. })),
        "{stale:?}"
    );
    assert_eq!(store.edit_all(vec![]).unwrap(), []);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

/// After something moved, both the list of its moves and what was said about it
/// before tell where it was.
#[test]
fn what_moved_says_where_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let line = |id: &str| Line {
        id: id.into(),
        text: id.into(),
        values: Default::default(),
        by: None,
    };
    let place = |parent: &str, name: &str| To::Place {
        parent: parent.into(),
        name: name.into(),
    };
    make(&store, "one", "top", "one").unwrap();
    make(&store, "two", "top", "two").unwrap();
    let mut new = create("it", Some("one"), page(), by(20, ""));
    new.said = vec![line("made")];
    store.create(new).unwrap();
    let mut numbers = Vec::new();
    for (at, to) in [
        (30, place("two", "it")),
        (40, To::Limited(true)),
        (50, place("two", "that")),
    ] {
        let mut change = change(&store, "it", at, to);
        change.said = vec![line("changed")];
        numbers.push(store.edit(change).unwrap().change.unwrap());
    }
    let moves = store.moves("it").unwrap();
    let from: Vec<_> = moves
        .iter()
        .map(|it| (it.number, it.was["parent"].as_str().unwrap()))
        .collect();
    assert_eq!(from, [(numbers[2], "two"), (numbers[0], "one")]);
    let ask = Ask {
        node: Some("it".into()),
        limit: 9,
        ..Ask::default()
    };
    let said = store.activity(&ask).unwrap().into_iter();
    let above: Vec<_> = said.map(|line| line.above[1].clone()).collect();
    assert_eq!(above, ["two", "two", "two", "one"]);
}

/// A list does not ask for the shares, the settings and the contents of each
/// thing in it. So what it says about them has to be right at every revision.
#[test]
fn an_entry_says_whether_there_is_more_to_ask_for() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    make(&store, "it", "top", "It").unwrap();
    make(&store, "next", "top", "Next").unwrap();
    let account = To::Account(Some(Account::default()));
    edit(&store, "next", 1, account).unwrap();
    let share = |level: Option<Level>| To::Share {
        user: "next".into(),
        share: level.map(|level| Share {
            level,
            only_here: false,
            until: None,
        }),
    };
    let says = || {
        let entry = store.entry("it").unwrap();
        let listed = store.children("top", None, 9).unwrap();
        let listed = listed.into_iter().find(|entry| entry.id == "it");
        assert_eq!(listed.as_ref(), Some(&entry));
        let hash = store.contents("it").unwrap().it.map(|blob| blob.id);
        assert_eq!(entry.hash, hash);
        assert_eq!(entry.shared, !store.shares("it").unwrap().is_empty());
        let settings = store.settings("it").unwrap();
        assert!(entry.has_settings || settings.is_null());
        (entry.shared, entry.has_settings, entry.hash.is_some())
    };
    assert_eq!(says(), (false, false, false));
    edit(&store, "it", 1, share(Some(Level::Read))).unwrap();
    assert_eq!(says(), (true, false, false));
    edit(&store, "it", 2, To::Settings(json!({ "a": 1 }))).unwrap();
    assert_eq!(says(), (true, true, false));
    edit(&store, "it", 3, share(None)).unwrap();
    assert_eq!(says(), (false, true, false));
    for text in ["one", "two"] {
        let held = store.put_blob("text", &mut text.as_bytes()).unwrap();
        let change = Change::Contents(held.blob().clone());
        let mut save = save("it", page(), by(4, text), Base::Touched(99), vec![change]);
        save.blobs = vec![held];
        store.save(save).unwrap();
        assert_eq!(says(), (false, true, true));
    }
    let next = store.entry("next").unwrap();
    assert!(!next.shared && !next.has_settings && next.hash.is_none());
}

#[test]
fn a_new_user_is_one_step() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let share = |level| Share {
        level,
        only_here: false,
        until: None,
    };
    let admin = |user: &str| To::Share {
        user: user.into(),
        share: Some(share(Level::Admin)),
    };
    let mut new = create("sam", Some("top"), page(), by(5, "invite"));
    new.also = vec![
        To::Account(Some(Account::default())),
        admin("sam"),
        To::Limited(true),
    ];
    let saved = store.create(new.clone()).unwrap();
    assert_eq!(store.entry("sam").unwrap().rev, 1);
    assert_eq!(store.accounts().unwrap().len(), 1);
    assert_eq!(store.shares("sam").unwrap()["sam"], share(Level::Admin));
    assert_eq!(
        store.changes_of("sam", None, 9).unwrap().len(),
        1,
        "it is one change"
    );
    assert_eq!(
        store.changed_by_request("invite").unwrap(),
        [saved.change.unwrap()]
    );

    // If one part cannot be done, there is no node.
    new.id = "lee".into();
    new.name = "Lee".into();
    new.by.request = None;
    new.also = vec![admin("nobody")];
    assert!(matches!(store.create(new), Err(Error::NotFound { .. })));
    assert!(store.child("top", "lee").unwrap().is_none());

    edit(
        &store,
        "top",
        6,
        To::Share {
            user: "sam".into(),
            share: Some(share(Level::Read)),
        },
    )
    .unwrap();
    let mine = store.shared_with("sam").unwrap();
    let expected = [
        ("sam".to_owned(), share(Level::Admin)),
        ("top".to_owned(), share(Level::Read)),
    ];
    assert_eq!(mine, expected);
    assert_eq!(store.all_limited().unwrap(), ["sam"]);
}

#[test]
fn nodes_are_found_by_kind() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    for id in ["l1", "l2", "l3"] {
        store
            .create(create(id, Some("top"), things(), by(2, "")))
            .unwrap();
    }
    for id in ["p1", "p2"] {
        make(&store, id, "l1", id).unwrap();
    }
    edit(&store, "l2", 3, To::Trashed(true)).unwrap();
    edit(&store, "p1", 3, To::Link(Some("node:l1".into()))).unwrap();
    let ids = |found: Vec<Entry>| -> Vec<String> { found.into_iter().map(|e| e.id).collect() };
    assert_eq!(
        ids(store.of_kinds(&["things"], None, 9).unwrap()),
        ["l1", "l3"]
    );
    let all = ["p1", "p2", "top", "l1", "l3"];
    let both = ["things", "page", "nothing", "page"];
    assert_eq!(ids(store.of_kinds(&both, None, 9).unwrap()), all);
    let mut paged = Vec::new();
    let mut after: Option<(String, String)> = None;
    while let Some(last) = {
        let after = after.as_ref().map(|(kind, id)| (&**kind, &**id));
        let page = store.of_kinds(&both, after, 2).unwrap();
        let last = page.last().map(|e| (e.kind.clone(), e.id.clone()));
        paged.extend(ids(page));
        last
    } {
        after = Some(last);
    }
    assert_eq!(paged, all);
    assert_eq!(store.entry("p1").unwrap().link.as_deref(), Some("node:l1"));
}

#[test]
fn undo_finds_what_it_has_to_take_back() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    let act = |user: &str, through: Option<&str>, at: i64, base: i64, changes: Vec<Change>| {
        let mut save = save(
            "list",
            things(),
            by(at, &format!("r{at}")),
            Base::Whole(base),
            changes,
        );
        save.by.user = Some(user.into());
        save.by.through = through.map(Into::into);
        store.save(save).unwrap()
    };
    let put = |id: &str, rank: i64| Change::Put(thing(id, json!({ "rank": rank })));
    act("sam", None, 10, 0, vec![put("a", 1), put("b", 1)]);
    let second = act(
        "sam",
        Some("claude"),
        20,
        1,
        vec![put("a", 2), remove("b"), put("c", 1)],
    );
    act("lee", Some("claude"), 30, 2, vec![put("c", 2)]);
    let nothing = act("sam", Some("claude"), 40, 3, vec![put("c", 2)]);
    assert_eq!(nothing.change, None);

    let number = second.change.unwrap();
    assert_eq!(store.changed_by_request("r20").unwrap(), [number]);
    let numbers =
        |found: Vec<Changed>| -> Vec<i64> { found.into_iter().map(|c| c.number).collect() };
    let by_claude = store.changes_by("sam", Some("claude"), 0, 9).unwrap();
    assert_eq!(numbers(by_claude), [number]);
    assert_eq!(
        numbers(store.changes_by("sam", None, 20, 9).unwrap()),
        [number]
    );
    assert_eq!(
        numbers(store.changes_of("list", Some(number), 9).unwrap()),
        [number - 1, number - 2]
    );

    let did: Vec<_> = store
        .changed_in("list", second.rev)
        .unwrap()
        .into_iter()
        .map(|(kind, id, was)| (kind, id, was.did, was.before.get("rank").cloned()))
        .collect();
    let thing = |id: &str, did, rank: Option<i64>| {
        ("thing".to_owned(), id.to_owned(), did, rank.map(Into::into))
    };
    let expected = [
        thing("a", Did::Changed, Some(1)),
        thing("b", Did::Removed, Some(1)),
        thing("c", Did::Added, None),
    ];
    assert_eq!(did, expected);
    // The answer to a repeated request has the number too.
    let again = act("sam", Some("claude"), 20, 1, vec![]);
    assert_eq!((again.repeated, again.change), (true, Some(number)));
}

#[test]
fn what_is_only_for_one_person_shows_nobody_else_anything() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    let mut read = save("list", things(), by(50, ""), Base::Whole(0), vec![]);
    read.outcome.changes = vec![Change::Put(thing("read by lee", json!({ "rank": 9 })))];
    read.by.user = Some("lee".into());
    read.only_for = Some("lee".into());
    store.save(read).unwrap();
    let entry = store.entry("list").unwrap();
    assert_eq!(
        (entry.changed, entry.changed_by.user.as_deref()),
        (2, Some("sam"))
    );
    assert_eq!(entry.inside, Some(1));
    let last = store.changes(0, 9).unwrap().pop().unwrap();
    assert_eq!(last.only_for.as_deref(), Some("lee"));
}

#[test]
fn a_node_only_knows_its_own_blobs() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    make(&store, "page", "top", "Page").unwrap();
    let put = |bytes: &str| store.put_blob("text", &mut bytes.as_bytes()).unwrap();
    for (n, bytes) in ["old", "new"].into_iter().enumerate() {
        let held = put(bytes);
        let changes = vec![Change::Contents(held.blob().clone())];
        let mut save = save(
            "page",
            page(),
            by(5, ""),
            Base::Whole(n as i64 + 1),
            changes,
        );
        save.blobs = vec![held];
        store.save(save).unwrap();
        let held = put(&format!("{bytes} cover"));
        let cover = json!({ "cover": held.blob().id });
        let changes = vec![Change::Put(thing("a", cover))];
        let mut save = save_list(n as i64, changes);
        save.blobs = vec![held];
        store.save(save).unwrap();
    }
    for (node, bytes, expected) in [
        ("page", "old", true),
        ("page", "new", true),
        ("page", "new cover", false),
        ("list", "old cover", true),
        ("list", "old", false),
    ] {
        let id = put(bytes).blob().id.clone();
        assert_eq!(
            store.mentions(node, &id).unwrap(),
            expected,
            "{node} {bytes}"
        );
    }
}

fn save_list(base: i64, changes: Vec<Change>) -> Save {
    save("list", things(), by(5, ""), Base::Whole(base), changes)
}

#[test]
fn what_is_kept_goes_with_its_node() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    make(&store, "sam", "top", "Sam").unwrap();
    let keep = |kind: &str, key: &str, owner: Option<&str>, value| Keep {
        kind: kind.into(),
        key: key.into(),
        owner: owner.map(Into::into),
        value,
    };
    store
        .keep(vec![
            keep("key", "k1", Some("sam"), Some(json!(1))),
            keep("key", "k2", Some("sam"), Some(json!(2))),
            keep("invite", "i1", None, Some(json!("dana"))),
        ])
        .unwrap();
    // All or none.
    let wrong = vec![
        keep("key", "k1", None, None),
        keep("key", "k3", Some("nobody"), Some(json!(3))),
    ];
    assert!(matches!(store.keep(wrong), Err(Error::NotFound { .. })));
    store
        .keep(vec![keep("key", "k2", Some("sam"), Some(json!("two")))])
        .unwrap();
    let keys: Vec<_> = store.kept_by("key", Some("sam")).unwrap();
    let keys: Vec<_> = keys.into_iter().map(|k| (k.key, k.value)).collect();
    assert_eq!(
        keys,
        [("k1".to_owned(), json!(1)), ("k2".to_owned(), json!("two"))]
    );
    assert_eq!(
        store.kept("invite", "i1").unwrap().unwrap().value,
        json!("dana")
    );
    assert_eq!(store.kept_by("invite", None).unwrap().len(), 1);
    store.keep(vec![keep("invite", "i1", None, None)]).unwrap();
    assert_eq!(store.kept("invite", "i1").unwrap(), None);

    let gone = Delete {
        node: "sam".into(),
        by: by(9, ""),
        base: 1,
        said: vec![],
    };
    store.delete(gone).unwrap();
    assert_eq!(store.kept("key", "k1").unwrap(), None);
}

#[test]
fn a_change_knows_how_it_can_be_taken_back() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    make(&store, "page", "top", "Page").unwrap();
    let held = store.put_blob("text", &mut &b"sent"[..]).unwrap();
    let sent = Change::Contents(held.blob().clone());
    for (node, kind, change) in [
        ("list", things(), Change::Put(thing("a", json!({})))),
        ("page", page(), sent),
    ] {
        for (n, undo) in [Undo::Never, Undo::Driver].into_iter().enumerate() {
            let changes = if n == 0 { vec![change.clone()] } else { vec![] };
            let mut save = save(node, kind.clone(), by(5, ""), Base::Touched(1000), changes);
            save.blobs = vec![held.clone()];
            save.undo = undo.clone();
            match store.save(save).unwrap().change {
                Some(number) => {
                    let change = store.change(number).unwrap().unwrap();
                    assert_eq!((&*change.node, change.undo), (node, undo));
                }
                None => assert_eq!(n, 1, "nothing changed, so there is nothing to undo"),
            }
        }
    }
    let renamed = To::Place {
        parent: "top".into(),
        name: "x".into(),
    };
    let number = edit(&store, "page", 9, renamed).unwrap().change.unwrap();
    let change = store.change(number).unwrap().unwrap();
    assert_eq!((&*change.what, change.undo), ("place", Undo::Automatic));
    assert_eq!(store.change(number + 1).unwrap(), None);
}

#[test]
fn a_repeated_request_is_known_before_anything_is_done_again() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    make(&store, "page", "top", "Page").unwrap();
    for (node, kind) in [("list", things()), ("page", page())] {
        let request = format!("send from {node}");
        assert_eq!(store.answered(node, &request).unwrap(), None);
        let mut save = save(node, kind, by(5, &request), Base::Touched(1000), vec![]);
        save.outcome.reply = json!({ "sent": node });
        let saved = store.save(save).unwrap();
        let before = store.changes(0, 99).unwrap();
        let known = store.answered(node, &request).unwrap().unwrap();
        assert_eq!(
            known,
            Saved {
                repeated: true,
                ..saved
            }
        );
        assert_eq!(store.changes(0, 99).unwrap(), before);
    }
    assert!(matches!(
        store.answered("nobody", "x"),
        Err(Error::NotFound { .. })
    ));
}

/// An undo of several nodes is saved in several parts. All of them are found by
/// the request that was sent, and those of another request that starts the same
/// way are not.
#[test]
fn a_request_is_found_with_all_of_its_parts() {
    let folder = tempfile::tempdir().unwrap();
    let store = prepared(folder.path());
    let ids = [
        "undo",
        "undo\u{1f}a",
        "undo\u{1f}b\u{1f}place",
        "undo 2",
        "undo/x",
        "und",
    ];
    let mut numbers = Vec::new();
    for (n, request) in ids.into_iter().enumerate() {
        let name = format!("n{n}");
        let made = create(&name, Some("top"), page(), by(n as i64, request));
        numbers.push(store.create(made).unwrap().change.unwrap());
    }
    let found = |request: &str| store.changed_by_request(request).unwrap();
    assert_eq!(found("undo"), numbers[..3]);
    assert_eq!(found("undo\u{1f}b"), numbers[2..3]);
    assert_eq!(found("undo 2"), numbers[3..4]);
    assert_eq!(found("un"), [0; 0]);
}
