//! Stale and repeated saves, also at the same moment, and what reading gives.

use super::dump::recount;
use super::kinds::*;
use super::settings;
use crate::types::*;
use crate::{Error, Storage, Store};
use nbk_driver::{Change, Driver, ID, Is, Kind, Level, Manifest, Query, Record, Test, Value, json};
use nbk_driver_test::Rig;
use std::collections::BTreeMap;
use std::sync::{Arc, Barrier};
use tempfile::TempDir;

fn store() -> (TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(folder.path()).unwrap();
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("list", Some("top"), things(), by(2, "")))
        .unwrap();
    store
        .create(create("page", Some("top"), page(), by(3, "")))
        .unwrap();
    (folder, store)
}

fn put(store: &Store, base: Base, request: &str, id: &str, value: Value) -> crate::Result<Saved> {
    let changes = vec![Change::Put(thing(id, value))];
    store.save(save("list", things(), by(5, request), base, changes))
}

fn write(store: &Store, base: Base, request: &str, bytes: &str) -> crate::Result<Saved> {
    let held = store.put_blob("text", &mut bytes.as_bytes()).unwrap();
    let changes = vec![Change::Contents(held.blob().clone())];
    let mut save = save("page", page(), by(5, request), base, changes);
    save.blobs = vec![held];
    store.save(save)
}

fn all() -> Query {
    Query::of("thing", 1000)
}

#[test]
fn a_stale_save_is_refused_with_the_current_revision() {
    let (folder, store) = store();
    assert_eq!(
        put(&store, Base::Whole(0), "", "a", json!({})).unwrap().rev,
        1
    );
    assert_eq!(
        put(&store, Base::Whole(1), "", "b", json!({})).unwrap().rev,
        2
    );
    let stale = |what: &str, current| {
        Err(Error::Stale {
            what: what.into(),
            current,
        })
    };
    assert_eq!(
        put(&store, Base::Whole(1), "", "c", json!({})),
        stale("node list", 2)
    );
    assert_eq!(
        put(&store, Base::Whole(3), "", "c", json!({})),
        stale("node list", 2)
    );

    // Based on revision 1, when `a` was there and `b` was not.
    let base = Base::Touched(1);
    assert_eq!(
        put(&store, base, "", "a", json!({ "rank": 1 }))
            .unwrap()
            .rev,
        3
    );
    assert_eq!(
        put(&store, base, "", "a", json!({ "rank": 2 })),
        stale("thing a", 3)
    );
    assert_eq!(
        put(&store, base, "", "b", json!({ "rank": 2 })),
        stale("thing b", 3)
    );
    assert_eq!(
        put(&store, base, "", "c", json!({ "rank": 2 }))
            .unwrap()
            .rev,
        4
    );
    // Also if it was removed in the meantime.
    let changes = vec![remove("a")];
    store
        .save(save("list", things(), by(5, ""), Base::Whole(4), changes))
        .unwrap();
    let changes = vec![Change::Patch(thing("a", json!({ "rank": 9 })))];
    let patched = store.save(save("list", things(), by(5, ""), Base::Touched(4), changes));
    assert_eq!(patched, stale("thing a", 5));

    assert_eq!(write(&store, Base::Whole(1), "", "one").unwrap().rev, 2);
    assert_eq!(
        write(&store, Base::Whole(1), "", "two"),
        stale("node page", 2)
    );
    assert_eq!(
        write(&store, Base::Touched(1), "", "two"),
        stale("node page", 2)
    );
    // Renaming it does not touch the contents.
    let to = To::Place {
        parent: "top".into(),
        name: "New name".into(),
    };
    let edit = Edit {
        node: "page".into(),
        by: by(6, ""),
        base: 2,
        to,
        said: vec![],
        tell: vec![],
    };
    assert_eq!(store.edit(edit).unwrap().rev, 3);
    assert_eq!(
        write(&store, Base::Whole(2), "", "two"),
        stale("node page", 3)
    );
    assert_eq!(write(&store, Base::Touched(2), "", "two").unwrap().rev, 4);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn a_repeated_request_gets_the_first_answer() {
    let (_folder, store) = store();
    let first = put(&store, Base::Whole(0), "r1", "a", json!({ "rank": 1 })).unwrap();
    put(&store, Base::Whole(1), "r2", "a", json!({ "rank": 2 })).unwrap();
    let again = put(&store, Base::Whole(0), "r1", "a", json!({ "rank": 1 })).unwrap();
    assert_eq!(
        again,
        Saved {
            repeated: true,
            ..first
        }
    );
    assert_eq!(
        store.records("list", &all()).unwrap().it[0].number("rank"),
        Some(2)
    );

    let first = write(&store, Base::Whole(1), "r3", "one").unwrap();
    write(&store, Base::Whole(2), "r4", "two").unwrap();
    let again = write(&store, Base::Whole(1), "r3", "one").unwrap();
    assert_eq!(
        again,
        Saved {
            repeated: true,
            ..first
        }
    );
    assert_eq!(store.versions("page").unwrap().len(), 2);

    // The second try to make a node comes with another ID.
    let first = store
        .create(create("x1", Some("top"), things(), by(7, "r5")))
        .unwrap();
    let again = store
        .create(create("x2", Some("top"), things(), by(7, "r5")))
        .unwrap();
    assert_eq!(
        again,
        Saved {
            repeated: true,
            ..first
        }
    );
    assert!(matches!(store.entry("x2"), Err(Error::NotFound { .. })));
    // A refusal is not remembered. The next try may work.
    let stale = put(&store, Base::Whole(0), "r6", "b", json!({}));
    assert!(matches!(stale, Err(Error::Stale { .. })), "{stale:?}");
    assert!(
        !put(&store, Base::Whole(2), "r6", "b", json!({}))
            .unwrap()
            .repeated
    );
}

/// Does the same thing from several threads at the same moment.
fn at_once<T: Send>(threads: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let ready = Barrier::new(threads);
    std::thread::scope(|scope| {
        let all: Vec<_> = (0..threads)
            .map(|i| {
                let (ready, work) = (&ready, &work);
                scope.spawn(move || {
                    ready.wait();
                    work(i)
                })
            })
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    })
}

#[test]
fn of_two_at_the_same_moment_only_one_is_saved() {
    let (folder, store) = store();
    for round in 0..30 {
        let request = format!("same {round}");
        for (name, act) in [
            (
                "list",
                &(|request: &str, i: usize| {
                    put(
                        &store,
                        Base::Whole(round),
                        request,
                        "a",
                        json!({ "rank": i, "score": round }),
                    )
                }) as &(dyn Fn(&str, usize) -> crate::Result<Saved> + Sync),
            ),
            ("page", &|request: &str, i: usize| {
                write(
                    &store,
                    Base::Whole(round + 1),
                    request,
                    &format!("{round} {i}"),
                )
            }),
        ] {
            // Even rounds are different changes, odd ones the same one twice.
            let answers = at_once(4, |i| act(if round % 2 == 0 { "" } else { &request }, i));
            let first: Vec<_> = answers
                .iter()
                .filter(|a| a.as_ref().is_ok_and(|s| !s.repeated))
                .collect();
            assert_eq!(first.len(), 1, "{name} {round}: {answers:?}");
            for answer in &answers {
                match answer {
                    Ok(saved) => assert_eq!(saved.rev, first[0].as_ref().unwrap().rev),
                    Err(Error::Stale { current, .. }) => {
                        assert_eq!(*current, first[0].as_ref().unwrap().rev);
                        assert_eq!(round % 2, 0);
                    }
                    Err(e) => panic!("{e}"),
                }
            }
            if round % 2 == 1 {
                assert!(answers.iter().all(Result::is_ok), "{answers:?}");
            }
        }
    }
    let made = at_once(4, |i| {
        store.create(create(
            &format!("n{i}"),
            Some("top"),
            things(),
            by(9, "make one"),
        ))
    });
    let ids: Vec<_> = made.into_iter().map(|saved| saved.unwrap().node).collect();
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    // The same name at the same moment, without a request to recognize it by.
    let made = at_once(4, |i| {
        let mut new = create(&format!("m{i}"), Some("top"), things(), by(9, ""));
        new.name = "The same".into();
        store.create(new)
    });
    assert_eq!(made.iter().filter(|m| m.is_ok()).count(), 1, "{made:?}");
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn whoever_saves_and_looks_sees_it() {
    let (folder, store) = store();
    at_once(4, |who| {
        for n in 0..15 {
            let id = format!("t{who}");
            let request = format!("{who} {n}");
            let rev = put(
                &store,
                Base::Touched(1000),
                &request,
                &id,
                json!({ "rank": n }),
            )
            .unwrap()
            .rev;
            let children = store.children("top", None, 10).unwrap();
            let listed = children.iter().find(|e| e.id == "list").unwrap();
            assert!(listed.inside.unwrap() >= rev, "{listed:?} after {rev}");
            let seen = store.records("list", &all()).unwrap();
            assert!(seen.rev >= rev);
            let mine = seen.it.iter().find(|r| r.id == id).unwrap();
            assert_eq!(mine.number("rank"), Some(n));
        }
    });
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}

#[test]
fn history_gives_every_earlier_state_and_who_set_each_field() {
    let (_folder, store) = store();
    let mut states: Vec<Option<Value>> = vec![None];
    let mut save_one = |change: Change, state: Option<Value>| {
        let base = Base::Whole(states.len() as i64 - 1);
        store
            .save(save("list", things(), by(5, ""), base, vec![change]))
            .unwrap();
        states.push(state);
    };
    let a = |value: &Value| thing("a", value.clone());
    let one = json!({ "title": "Tea", "rank": 1 });
    save_one(Change::Put(a(&one)), Some(one));
    let patch = json!({ "rank": null, "score": 0.5 });
    save_one(
        Change::Patch(a(&patch)),
        Some(json!({ "title": "Tea", "score": 0.5 })),
    );
    save_one(remove("a"), None);
    let back = json!({ "title": "Tea again", "score": 0.5 });
    save_one(Change::Put(a(&back)), Some(back));
    let patch = json!({ "score": 0.7 });
    save_one(
        Change::Patch(a(&patch)),
        Some(json!({ "title": "Tea again", "score": 0.7 })),
    );

    let history = store.history("list", "thing", "a").unwrap();
    let now = store.record("list", "thing", "a").unwrap().it;
    let mut state = now.map(|r| r.fields);
    let mut set: BTreeMap<String, i64> = BTreeMap::new();
    for (was, earlier) in history.iter().zip(states.iter().rev()) {
        assert_eq!(state.clone().map(Value::Object), *earlier, "at {}", was.rev);
        match was.did {
            Did::Added => {
                for field in state.unwrap().keys() {
                    set.entry(field.clone()).or_insert(was.rev);
                }
                state = None;
            }
            Did::Removed => state = Some(was.before.clone()),
            Did::Changed => {
                for (field, value) in &was.before {
                    set.entry(field.clone()).or_insert(was.rev);
                    let state = state.as_mut().unwrap();
                    state.insert(field.clone(), value.clone());
                    state.retain(|_, v| !v.is_null());
                }
            }
        }
    }
    assert_eq!(state, None);
    // The second one cleared the rank, and nothing gave it one after that.
    let expected = [("rank", 2), ("score", 5), ("title", 4)];
    assert_eq!(
        set,
        expected.map(|(field, rev)| (field.to_owned(), rev)).into()
    );
}

#[test]
fn numbers_and_text_come_back_exactly() {
    let (_folder, store) = store();
    let awkward = json!({
        "title": "zero \u{0} quote ' \" back \\ line\n ünïcode 🎂 \u{ffff}",
        "score": 0.1 + 0.2,
        "rank": i64::MIN,
    });
    put(
        &store,
        Base::Whole(0),
        "",
        "' \" % \u{0} 🎂",
        awkward.clone(),
    )
    .unwrap();
    // Decimal numbers that a quick JSON reader gets slightly wrong.
    let mut tricky = 0x3fb9_9999_9999_999a_u64;
    let mut numbers = BTreeMap::new();
    for n in 0..500 {
        tricky = tricky
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        let number = f64::from_bits(tricky);
        if number.is_finite() {
            numbers.insert(format!("n{n}"), json!({ "score": number }));
        }
    }
    let changes = numbers
        .iter()
        .map(|(id, v)| Change::Put(thing(id, v.clone())));
    let base = Base::Whole(1);
    store
        .save(save("list", things(), by(5, ""), base, changes.collect()))
        .unwrap();
    for record in store.records("list", &all()).unwrap().it {
        let expected = numbers.get(&record.id).unwrap_or(&awkward);
        assert_eq!(Value::Object(record.fields), *expected, "{}", record.id);
    }
}

/// The things, as a driver for the in-memory stand-in.
struct Things(Arc<Kind>);

impl Driver for Things {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "things".into(),
            version: "0".into(),
            contract: nbk_driver::CONTRACT,
            kinds: vec![(*self.0).clone()],
        }
    }
}

/// A small generator, so a failure can be repeated.
struct Dice(u64);

/// Few enough that many are the same but for letter case.
fn title(dice: &mut Dice) -> String {
    let word = ["title", "Title", "TITLE", "t", "É", "é%_"][dice.roll(6) as usize];
    format!("{word} {}", dice.roll(9))
}

impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % sides
    }
}

fn any_field(dice: &mut Dice) -> &'static str {
    ["rank", "score", "done", "title", "tags", "cover", ID][dice.roll(7) as usize]
}

/// Any test at all, with others inside it a few levels deep.
fn any_test(dice: &mut Dice, deep: u32) -> Test {
    if deep > 0 && dice.roll(3) == 0 {
        let some = (0..dice.roll(4))
            .map(|_| any_test(dice, deep - 1))
            .collect();
        return match dice.roll(3) {
            0 => Test::All { all: some },
            1 => Test::Any { any: some },
            _ => Test::None { none: some },
        };
    }
    let is = [
        Is::Equal,
        Is::Not,
        Is::OneOf,
        Is::Below,
        Is::AtLeast,
        Is::Has,
        Is::Missing,
        Is::There,
    ][dice.roll(8) as usize];
    let mut value = || match dice.roll(9) {
        0 => Value::Null,
        1 => true.into(),
        2 => false.into(),
        3 => json!(["t 1"]),
        4 => (dice.roll(40) as f64 / 4.0).into(),
        5 => ["t", "T 1", "title 7", "É 2", "%", "", "2a"][dice.roll(7) as usize].into(),
        _ => (dice.roll(50) as i64 - 5).into(),
    };
    let value = match is {
        Is::OneOf => Value::Array(vec![value(), value(), value()]),
        _ => value(),
    };
    Test::only(any_field(dice), is, value)
}

#[tokio::test]
async fn queries_give_what_the_stand_in_gives() {
    let (_folder, store) = store();
    let rig = Rig::create(Arc::new(Things(things())), "things", Value::Null)
        .await
        .unwrap();
    let mut dice = Dice(7);
    let mut changes = Vec::new();
    for _ in 0..300 {
        let score = match dice.roll(6) {
            0 => json!(dice.roll(10) as f64 + 0.5),
            1 => json!(u64::MAX - dice.roll(5)),
            2 => json!(-1.0),
            3 => Value::Null,
            _ => json!(dice.roll(20) as i64 - 10),
        };
        let mut fields =
            json!({ "score": score, "done": dice.roll(2) == 0, "title": title(&mut dice) });
        if dice.roll(5) > 0 {
            fields["rank"] = json!(dice.roll(40));
        }
        if dice.roll(3) > 0 {
            let tags: Vec<_> = (0..dice.roll(4)).map(|_| title(&mut dice)).collect();
            fields["tags"] = json!(tags);
        }
        let id = format!("{:x}", dice.roll(1 << 30));
        changes.push(Change::Put(thing(&id, fields)));
    }
    for change in &changes {
        rig.from_device(change.clone()).await.unwrap();
    }
    store
        .save(save("list", things(), by(5, ""), Base::Whole(0), changes))
        .unwrap();

    let cx = rig.cx("sam", Level::Read);
    for _ in 0..500 {
        let kind = ["thing", "nothing"][usize::from(dice.roll(20) == 0)];
        let mut query = Query::of(kind, dice.roll(60) as usize);
        for _ in 0..dice.roll(3) {
            query = query.test(any_test(&mut dice, 2));
        }
        for _ in 0..dice.roll(4) {
            let by = any_field(&mut dice);
            query = match dice.roll(3) {
                0 => query.up(by),
                1 => query.up(by).empty_last(),
                _ => query.down(by),
            };
        }
        let by = (dice.roll(4) > 0).then(|| any_field(&mut dice));
        let sums = [any_field(&mut dice), "score"];
        let expected = cx.tally(&query, by, &sums).await.unwrap();
        let found = store.tally("list", &query, by, &sums).unwrap().it;
        assert_eq!(found, expected, "{by:?} {sums:?} {query:?}");
        // Page by page, so where each one starts is compared too.
        for _ in 0..4 {
            let expected: Vec<Record> = cx.records(&query).await.unwrap();
            let found = store.records("list", &query).unwrap().it;
            assert_eq!(found, expected, "{query:?}");
            let Some(last) = found.last() else { break };
            query.after = Some(query.place(last));
        }
    }
}

#[test]
fn an_indexed_field_is_looked_up_and_not_searched_for() {
    let (_folder, store) = store();
    put(&store, Base::Whole(0), "", "a", json!({ "rank": 1 })).unwrap();
    let mut query = all()
        .only("rank", Is::AtLeast, 1)
        .only("rank", Is::Below, 5)
        .up("rank");
    let expected = "SEARCH records USING INDEX records by rank (kind=? AND <expr>>? AND <expr><?)";
    assert_eq!(store.plan("list", &query).unwrap(), expected);
    // Nor does the next page start by going over the ones before it.
    query.after = Some(query.place(&thing("a", json!({ "rank": 3 }))));
    assert_eq!(store.plan("list", &query).unwrap(), expected);
    // Records without the field are skipped, from either end.
    for (query, more) in [
        (all().only("rank", Is::There, ()).up("rank"), ""),
        (
            all().only("rank", Is::There, ()).down("rank"),
            "; USE TEMP B-TREE FOR LAST TERM OF ORDER BY",
        ),
    ] {
        let expected = "SEARCH records USING INDEX records by rank (kind=? AND <expr>>?)";
        let plan = store.plan("list", &query).unwrap();
        assert_eq!(plan, format!("{expected}{more}"));
    }
    query.sort.clear();
    query.only.clear();
    let expected = "SEARCH records USING INDEX sqlite_autoindex_records_1 (kind=? AND id>?)";
    assert_eq!(store.plan("list", &query).unwrap(), expected);
}

/// A list goes by the index that reads the fewest records. SQLite alone would
/// walk the one it is sorted by, whatever the tests leave.
#[test]
fn the_index_that_leaves_the_fewest_is_used() {
    let (_folder, store) = store();
    // Half of them are done, and five are of each rank.
    let changes = (0..2000).map(|n| {
        let fields = json!({ "rank": n / 5, "score": n * 7919 % 2000, "done": n % 2 == 0 });
        Change::Put(thing(&format!("t{n}"), fields))
    });
    let save = save(
        "list",
        things(),
        by(5, ""),
        Base::Whole(0),
        changes.collect(),
    );
    store.save(save).unwrap();
    let by_index = |query: &Query| {
        let plan = store.plan("list", query).unwrap();
        let used = plan.split("USING INDEX ").nth(1).unwrap_or("nothing");
        used.split(" (").next().unwrap().to_owned()
    };
    let rank = |is, value: Value| all().only("rank", is, value);
    let done = |is, value: Value| all().only("done", is, value);
    let one_of = rank(Is::OneOf, json!([3, 4, 1000]));
    for (query, expected, count) in [
        (rank(Is::Equal, json!(7)).up("score"), "rank", 5),
        (one_of.clone().down("score"), "rank", 10),
        (one_of, "rank", 10),
        // Nearly the first ones it meets are done.
        (done(Is::Equal, json!(true)).up("score"), "score", 10),
        (done(Is::OneOf, json!([true])).up("score"), "score", 10),
        // Of several tests, the one that leaves the fewest. A range counts too.
        (
            done(Is::Equal, json!(true))
                .only("rank", Is::Equal, 7)
                .up("score"),
            "rank",
            2,
        ),
        (
            rank(Is::AtLeast, json!(0))
                .only("score", Is::Below, 20)
                .up("title"),
            "score",
            10,
        ),
        // It has to be sorted anyway, so there is nothing to walk along.
        (done(Is::Equal, json!(true)).up("title"), "done", 10),
    ] {
        let query = Query { limit: 10, ..query };
        assert_eq!(
            by_index(&query),
            format!("records by {expected}"),
            "{query:?}"
        );
        assert_eq!(
            store.records("list", &query).unwrap().it.len(),
            count,
            "{query:?}"
        );
    }
    // Letter case and type still matter.
    let ranks = json!(["3", true, 3.0]);
    let query = all().only("rank", Is::OneOf, ranks).up("score");
    assert_eq!(store.records("list", &query).unwrap().it.len(), 5);
}

#[test]
fn every_connection_of_a_store_asks_for_a_full_flush() {
    let (folder, store) = store();
    put(&store, Base::Whole(0), "", "a", json!({ "rank": 1 })).unwrap();
    store.records("list", &all()).unwrap();
    store.entry("list").unwrap();
    let opened = settings::all_safe(folder.path());
    for file in ["org.db", "list.db"] {
        // At least one that writes and one that reads.
        let of_it = opened.iter().filter(|o| o.file.ends_with(file)).count();
        assert!(of_it >= 2, "{file}: {opened:?}");
    }
}

#[test]
fn an_older_copy_of_a_file_counts_on_from_what_was_heard() {
    let (folder, store) = store();
    let file = folder.path().join("nodes/list.db");
    put(&store, Base::Whole(0), "", "a", json!({ "rank": 1 })).unwrap();
    drop(store);
    let old = std::fs::read(&file).unwrap();
    let store = Store::open(folder.path()).unwrap();
    for n in 2..5 {
        put(&store, Base::Whole(n - 1), "", "a", json!({ "rank": n })).unwrap();
    }
    drop(store);
    std::fs::write(&file, old).unwrap();

    let store = Store::open(folder.path()).unwrap();
    let held = store.put_blob("covers", &mut &b"new"[..]).unwrap();
    let changes = vec![Change::Patch(thing(
        "a",
        json!({ "cover": held.blob().id }),
    ))];
    let mut save = save("list", things(), by(5, ""), Base::Whole(4), changes);
    save.blobs = vec![held];
    let saved = store.save(save).unwrap();
    assert_eq!((saved.rev, saved.shown), (5, true));
    assert_eq!(store.entry("list").unwrap().inside, Some(5));
    assert_eq!(store.usage("list").unwrap()["covers"].now, 3);
    let last = store.changes(0, 1000).unwrap().pop().unwrap();
    assert_eq!((last.before, last.after), (4, 5));
}

#[test]
fn a_file_nobody_can_explain_is_never_removed() {
    let (folder, store) = store();
    put(&store, Base::Whole(0), "", "a", json!({})).unwrap();
    drop(store);
    // An older central database, from before the list was made.
    let nodes = folder.path().join("nodes");
    std::fs::rename(nodes.join("list.db"), nodes.join("lost.db")).unwrap();
    for _ in 0..2 {
        let store = Store::open(folder.path()).unwrap();
        for _ in 0..2 {
            let made = store.create(create("lost", Some("top"), things(), by(9, "")));
            assert!(matches!(made, Err(Error::Refused { .. })), "{made:?}");
        }
        assert!(nodes.join("lost.db").exists());
        // The one that has lost its file says so, and the rest still works.
        let missing = store.records("list", &all());
        assert!(matches!(missing, Err(Error::Missing { .. })), "{missing:?}");
        assert_eq!(store.children("top", None, 10).unwrap().len(), 2);
    }
}

#[test]
fn clear_answers_to_wrong_questions() {
    let (_folder, store) = store();
    let answer = |e: crate::Error| e.to_string();
    let missing = store.records("nobody", &all()).unwrap_err();
    assert_eq!(answer(missing), "node nobody was not found");
    let outside = store.records("../org", &all()).unwrap_err();
    assert_eq!(answer(outside), "node ../org was not found");
    // Any node may have records. This one has none yet.
    assert_eq!(store.records("page", &all()).unwrap(), Seen::default());
    for id in ["", "Ab", "../org", "a.b", "ü", &"a".repeat(65)] {
        let refused = store
            .create(create(id, Some("top"), page(), by(9, "")))
            .unwrap_err();
        assert!(answer(refused).contains("cannot be an ID"), "{id}");
    }
    let made_up = "0".repeat(64);
    let refused = put(
        &store,
        Base::Whole(0),
        "",
        "a",
        json!({ "files": [made_up] }),
    )
    .unwrap_err();
    assert!(answer(refused).contains("was never saved for this node"));
    // Another node's blob is as unknown here as one that was made up.
    let held = store.put_blob("text", &mut &b"private"[..]).unwrap();
    let id = held.blob().id.clone();
    write(&store, Base::Whole(1), "", "private").unwrap();
    let refused = put(&store, Base::Whole(0), "", "a", json!({ "cover": id })).unwrap_err();
    assert!(answer(refused).contains("was never saved for this node"));
    let wrong = save("list", page(), by(5, ""), Base::Whole(1), vec![]);
    assert_eq!(
        answer(store.save(wrong).unwrap_err()),
        "node list is a things, not a page"
    );
    let not_empty = Delete {
        node: "top".into(),
        by: by(9, ""),
        base: 1,
        said: vec![],
    };
    assert_eq!(
        answer(store.delete(not_empty).unwrap_err()),
        "node top is not empty"
    );
}

/// Another connection keeps the central database to itself, so every write to it
/// fails for real.
#[test]
fn when_the_central_database_cannot_be_told_nothing_is_lost() {
    let (folder, store) = store();
    let central = || rusqlite::Connection::open(folder.path().join("org.db")).unwrap();
    put(&store, Base::Whole(0), "r1", "a", json!({ "rank": 1 })).unwrap();
    let busy = central();
    busy.execute_batch("BEGIN IMMEDIATE").unwrap();

    // Safe in its file, so it counts, and says that nobody else has heard.
    let saved = put(&store, Base::Whole(1), "r2", "a", json!({ "rank": 2 })).unwrap();
    assert_eq!((saved.rev, saved.shown, saved.change), (2, false, None));
    assert_eq!(store.entry("list").unwrap().inside, Some(1));
    // The next change that works brings everything up to date.
    busy.execute_batch("ROLLBACK").unwrap();
    write(&store, Base::Whole(1), "", "something else").unwrap();
    assert_eq!(store.entry("list").unwrap().inside, Some(2));

    // A deletion fails, and could still turn up after a crash. Until it is clear
    // that it does not, no change to the node may count.
    busy.execute_batch("BEGIN IMMEDIATE").unwrap();
    let base = store.entry("list").unwrap().rev;
    let gone = Delete {
        node: "list".into(),
        by: by(9, ""),
        base,
        said: vec![],
    };
    let failed = store.delete(gone).unwrap_err();
    assert!(!failed.is_refusal(), "{failed}");
    let in_doubt = put(&store, Base::Whole(2), "r3", "a", json!({ "rank": 3 }));
    assert!(in_doubt.is_err_and(|e| !e.is_refusal()));
    busy.execute_batch("ROLLBACK").unwrap();
    let again = put(&store, Base::Whole(2), "r3", "a", json!({ "rank": 3 })).unwrap();
    assert_eq!((again.rev, again.repeated, again.shown), (3, true, true));
    drop(busy);
    assert_eq!(recount(folder.path()), Vec::<String>::new());
}
