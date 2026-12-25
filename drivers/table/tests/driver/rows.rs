//! Adding, changing, moving and removing rows.

use crate::{DAY, NOON, Table};
use nbk_driver::*;

#[tokio::test]
async fn the_order_is_made_by_hand() {
    let table = Table::new("empty").await;
    let a = table.add(json!({ "title": "A" })).await;
    let b = table.add(json!({ "title": "B" })).await;
    let c = table.add(json!({ "title": "C", "after": a })).await;
    assert_eq!(table.titles(Value::Null).await, ["A", "C", "B"]);
    table
        .act("move", json!({ "rows": [b, c], "before": a }))
        .await;
    assert_eq!(table.titles(Value::Null).await, ["B", "C", "A"]);
    table.act("move", json!({ "rows": [b], "after": a })).await;
    assert_eq!(table.titles(Value::Null).await, ["C", "A", "B"]);
    assert!(
        table
            .try_act("move", json!({ "rows": [a], "after": a }))
            .await
            .is_err()
    );
    // Moving one row changes that row and no other.
    let others = || [table.row(&a), table.row(&c)];
    let before = others();
    table.act("move", json!({ "rows": [b], "before": c })).await;
    assert_eq!(others(), before);
    assert_eq!(table.last_line(), "moved B");
}

#[tokio::test]
async fn a_new_row_can_bring_its_own_id() {
    let table = Table::new("empty").await;
    let id = table.add(json!({ "id": "abcdef0123", "title": "A" })).await;
    assert_eq!(
        (id.as_str(), table.row(&id).text("title")),
        ("abcdef0123", "A")
    );
    for wrong in ["abcdef0123", "short", "with a space", "#row/1234567"] {
        let refused = table
            .try_act("add", json!({ "id": wrong, "title": "B" }))
            .await;
        assert!(
            matches!(refused, Err(Error::BadInput { field, .. }) if field == "id"),
            "{wrong}"
        );
    }
}

#[tokio::test]
async fn two_moves_at_the_same_time_both_count() {
    let table = Table::new("empty").await;
    let mut ids = Vec::new();
    for title in ["A", "B", "C", "D"] {
        ids.push(table.add(json!({ "title": title })).await);
    }
    // Both start from the same state, as two people offline would.
    let start = table.rig.records("row");
    let place = async |row: &str, after: &str| {
        table
            .act("move", json!({ "rows": [row], "after": after }))
            .await;
        let moved = table.row(row).fields["pos"].clone();
        table.undo();
        moved
    };
    let (d, c) = (place(&ids[3], &ids[0]).await, place(&ids[2], &ids[0]).await);
    assert_eq!(table.rig.records("row"), start);
    assert_ne!(d, c);
    for (id, pos) in [(&ids[3], d), (&ids[2], c)] {
        let patch = Record::new("row", id).with("pos", pos);
        table.rig.from_device(Change::Patch(patch)).await.unwrap();
    }
    let titles = table.titles(Value::Null).await;
    assert_eq!((titles[0].as_str(), titles[3].as_str()), ("A", "B"));
}

#[tokio::test]
async fn rows_in_exactly_the_same_place_can_still_be_split() {
    let table = Table::new("empty").await;
    let mut ids = Vec::new();
    for title in ["A", "B", "C"] {
        ids.push(table.add(json!({ "title": title })).await);
    }
    let pos = table.row(&ids[0]).fields["pos"].clone();
    for id in &ids {
        let patch = Record::new("row", id).with("pos", pos.clone());
        table.rig.from_device(Change::Patch(patch)).await.unwrap();
    }
    table.add(json!({ "title": "New", "after": ids[0] })).await;
    assert_eq!(table.titles(Value::Null).await, ["A", "New", "B", "C"]);
}

#[tokio::test]
async fn subtasks_go_where_their_task_goes() {
    let table = Table::new("tasks").await;
    let top = table.add(json!({ "title": "Top" })).await;
    let mid = table.add(json!({ "title": "Mid", "parent": top })).await;
    let low = table
        .add(json!({ "title": "Low", "parent": mid, "status": "Done" }))
        .await;
    let looked = table.look(Value::Null).await;
    assert_eq!(
        looked["rows"][0]["subtasks"],
        json!({ "count": 1, "done": 0 })
    );
    assert_eq!(
        looked["rows"][1]["subtasks"],
        json!({ "count": 1, "done": 1 })
    );
    let inside = table
        .try_act("move", json!({ "rows": [top], "parent": low }))
        .await;
    assert_eq!(
        inside.unwrap_err().to_string(),
        "parent: is inside this row already, so this row cannot go in there"
    );

    table.act("archive", json!({ "rows": [top] })).await;
    assert_eq!(table.look(Value::Null).await["count"], 0);
    table
        .act("archive", json!({ "rows": [top], "back": true }))
        .await;
    assert_eq!(table.look(Value::Null).await["count"], 3);

    let copies = table.act("copy", json!({ "rows": [top] })).await;
    let copy = copies["ids"][0].as_str().unwrap();
    let all = table.rig.records("row");
    let below = all.iter().find(|r| r.text("parent") == copy).unwrap();
    assert_eq!((all.len(), below.text("title")), (6, "Mid"));

    let before = table.rig.records("row");
    table.act("remove", json!({ "rows": [top] })).await;
    assert_eq!(table.rig.records("row").len(), 3);
    table.undo();
    assert_eq!(table.rig.records("row"), before);
}

#[tokio::test]
async fn many_rows_change_in_one_step() {
    let table = Table::new("tasks").await;
    let rows: Vec<_> = (0..40)
        .map(|n| json!({ "title": format!("Task {n}") }))
        .collect();
    let ids = table.act("add_many", json!({ "rows": rows })).await["ids"].clone();
    assert_eq!(table.last_line(), "added 40 rows");
    table
        .act(
            "change",
            json!({ "rows": ids, "set": { "Status": "Doing" } }),
        )
        .await;
    assert_eq!(table.last_line(), "changed 40 rows");
    let by_filter = json!({
        "filter": { "field": "title", "is": "has", "value": "task 1" },
        "set": { "priority": "High", "due": "2027-01-04" },
    });
    assert_eq!(table.act("change", by_filter).await["changed"], 11);
    let high = json!({ "filter": { "field": "priority", "is": "is", "value": "high" } });
    assert_eq!(table.look(high.clone()).await["count"], 11);
    // One step back is all of it.
    table.undo();
    assert_eq!(table.look(high).await["count"], 0);
    // One wrong value and nothing changes.
    let before = table.rig.records("row");
    let cells = json!([
        { "row": ids[0], "set": { "priority": "Low" } },
        { "row": ids[1], "set": { "due": "someday" } },
    ]);
    assert!(
        table
            .try_act("change", json!({ "cells": cells }))
            .await
            .is_err()
    );
    assert_eq!(table.rig.records("row"), before);
}

#[tokio::test]
async fn status_and_done_are_the_same_thing() {
    let table = Table::new("tasks").await;
    let id = table.add(json!({ "title": "Login" })).await;
    let state = || {
        let row = table.row(&id);
        (row.text("status").to_owned(), row.yes("done"))
    };
    assert_eq!(state(), ("to_do".into(), false));
    table.on("set", &id, json!({ "status": "Done" })).await;
    assert_eq!(state(), ("done".into(), true));
    assert_eq!(table.last_line(), "set Status of Login to Done");
    table.on("done", &id, Value::Null).await;
    assert_eq!(state(), ("to_do".into(), false));
    assert_eq!(table.last_line(), "reopened Login");
    table.on("done", &id, Value::Null).await;
    assert_eq!(state(), ("done".into(), true));
}

#[tokio::test]
async fn relations_have_two_sides() {
    let table = Table::new("tasks").await;
    let mut ids = Vec::new();
    for title in ["Design", "Build", "Ship"] {
        ids.push(table.add(json!({ "title": title, "who": ["dana"] })).await);
    }
    let blocks = |id: &str| table.row(id).texts("blocks").join(" ");
    // By title too, the way it is pasted.
    let both = json!({ "cells": [{ "row": ids[2], "set": { "Blocked by": ["Design", ids[1]] } }] });
    table.act("change", both).await;
    assert_eq!(
        (blocks(&ids[0]), blocks(&ids[1])),
        (ids[2].clone(), ids[2].clone())
    );
    table.on("set", &ids[0], json!({ "blocks": [] })).await;
    assert_eq!(table.row(&ids[2]).texts("blocked_by"), [ids[1].as_str()]);
    assert!(
        table
            .try_on("set", &ids[0], json!({ "blocks": [ids[0]] }))
            .await
            .is_err()
    );

    table.on("done", &ids[1], Value::Null).await;
    let told = table.rig.notices().pop().unwrap();
    let free = "Nothing is in the way of Ship any more".to_owned();
    assert_eq!(told, (To::User("dana".into()), free));

    // A row that is gone is left out, and undo brings the link back.
    table.act("remove", json!({ "rows": [ids[1]] })).await;
    assert_eq!(table.cell(&ids[2], "blocked_by").await, json!([ids[1]]));
    let looked = table
        .look(json!({ "fields": ["Blocked by"], "as_text": true }))
        .await;
    assert_eq!(looked["rows"][1]["values"], json!({}));
}

#[tokio::test]
async fn a_relation_that_holds_one_row_lets_go_of_the_other() {
    let field = json!({ "name": "Seat of", "type": "relation", "back_name": "Seat" });
    let table = Table::with(&[field]).await;
    table
        .on("change_field", "seat", json!({ "many": false }))
        .await;
    let mut ids = Vec::new();
    for title in ["Seat 1", "Dana", "Lee"] {
        ids.push(table.add(json!({ "title": title })).await);
    }
    table
        .on("set", &ids[0], json!({ "seat_of": [ids[1]] }))
        .await;
    table.on("set", &ids[2], json!({ "seat": [ids[0]] })).await;
    assert_eq!(table.row(&ids[0]).texts("seat_of"), [ids[2].as_str()]);
    assert_eq!(table.row(&ids[1]).texts("seat"), Vec::<&str>::new());
}

#[tokio::test]
async fn people_hear_that_something_is_theirs() {
    let table = Table::new("tasks").await;
    let id = table
        .add(json!({ "title": "Login", "who": ["dana", "sam"] }))
        .await;
    // Sam did it, so Sam knows.
    assert_eq!(table.rig.told("dana"), ["Login is yours now"]);
    assert_eq!(table.rig.told("sam"), Vec::<String>::new());
    table.on("set", &id, json!({ "title": "Sign-in" })).await;
    assert_eq!(table.rig.told("dana").len(), 1);
    // By name, the way it is pasted.
    let rows: Vec<_> = (0..50).map(|_| json!({ "who": "Lee" })).collect();
    table.act("add_many", json!({ "rows": rows })).await;
    assert_eq!(table.rig.told("lee"), ["50 rows are yours now"]);
    let nobody = table.try_on("set", &id, json!({ "who": ["Zoe"] })).await;
    assert_eq!(
        nobody,
        Err(Error::bad_input("who", "there is nobody called Zoe"))
    );
}

#[tokio::test]
async fn a_task_that_repeats_comes_back() {
    let table = Table::new("tasks").await;
    let id = table
        .add(json!({ "title": "Water", "due": "2026-12-21", "repeats": "weekly", "status": "Doing" }))
        .await;
    table
        .add(json!({ "title": "Fill the can", "parent": id, "status": "Done" }))
        .await;
    table.on("set", &id, json!({ "status": "Done" })).await;
    let all = table.rig.records("row");
    let next = all
        .iter()
        .find(|r| r.text("title") == "Water" && !r.yes("done"))
        .unwrap();
    assert_eq!(next.text("due"), "2026-12-28");
    assert_eq!(
        (next.text("status"), next.text("repeats")),
        ("to_do", "FREQ=WEEKLY")
    );
    let below = all.iter().find(|r| r.text("parent") == next.id).unwrap();
    assert!(!below.yes("done"));
    // The old one is over, and does not come back twice.
    assert_eq!(table.row(&id).text("repeats"), "");
    table.on("done", &id, Value::Null).await;
    table.on("done", &id, Value::Null).await;
    assert_eq!(table.rig.records("row").len(), 4);
    assert!(
        table
            .try_on("set", &id, json!({ "repeats": "sometimes" }))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_meeting_that_repeats_keeps_its_time_and_length() {
    let field = json!({ "name": "When", "type": "date", "time": true, "range": true });
    let table = Table::with(&[field, json!({ "name": "Done", "type": "checkbox" })]).await;
    let when = json!({ "start": NOON, "end": NOON + DAY / 24 });
    table
        .act(
            "add_many",
            json!({ "rows": [{ "title": "Standup", "when": when, "repeats": "daily" }] }),
        )
        .await;
    let id = table.rig.records("row")[0].id.clone();
    table.on("done", &id, Value::Null).await;
    let all = table.rig.records("row");
    let next = all.iter().find(|r| !r.yes("done")).unwrap();
    assert_eq!(next.number("when"), Some(NOON + DAY));
    assert_eq!(next.number("when__end"), Some(NOON + DAY + DAY / 24));
}

#[tokio::test]
async fn moving_a_range_keeps_its_length() {
    let table = Table::with(&[json!({ "name": "Trip", "type": "date", "range": true })]).await;
    let id = table
        .add(json!({ "trip": "2026-12-24", "trip__end": "2026-12-27" }))
        .await;
    table.on("set", &id, json!({ "trip": "2027-01-01" })).await;
    assert_eq!(table.row(&id).text("trip__end"), "2027-01-04");
    let early = table
        .try_on("set", &id, json!({ "trip__end": "2026-12-31" }))
        .await;
    assert_eq!(
        early,
        Err(Error::bad_input("trip__end", "is before the start"))
    );
}

#[tokio::test]
async fn templates_of_rows() {
    let table = Table::new("bugs").await;
    let id = table
        .add(json!({ "title": "Release", "severity": "Minor", "area": [] }))
        .await;
    let sub = table
        .add(json!({ "title": "Write notes", "parent": id, "status": "Fixed" }))
        .await;
    table
        .add(json!({ "title": "Check them", "parent": sub }))
        .await;
    let made = table
        .on("save_template", &id, json!({ "name": "Release" }))
        .await;
    let new = table
        .add(json!({ "template": made["id"], "title": "Release 2" }))
        .await;
    assert_eq!(table.row(&new).text("severity"), "minor");
    let all = table.rig.records("row");
    let below = all.iter().find(|r| r.text("parent") == new).unwrap();
    assert_eq!(below.text("title"), "Write notes");
    assert_eq!(
        all.iter()
            .find(|r| r.text("parent") == below.id)
            .unwrap()
            .text("title"),
        "Check them"
    );
    // Everything has a number of its own.
    let mut numbers: Vec<_> = all.iter().filter_map(|r| r.number("number")).collect();
    numbers.sort_unstable();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6]);
}

#[tokio::test]
async fn who_and_when() {
    let table = Table::new("bugs").await;
    let id = table.add(json!({ "title": "Crash" })).await;
    table.rig.wait(DAY);
    let input = json!({ "title": "Crash on start" });
    table
        .rig
        .act_as("dana", Level::Write, "set", Some(&id), input)
        .await
        .unwrap();
    let row = table.row(&id);
    assert_eq!(
        (row.text("made_by"), row.text("changed_by")),
        ("sam", "dana")
    );
    assert_eq!(
        (row.number("made_at"), row.number("changed_at")),
        (Some(NOON), Some(NOON + DAY))
    );
    assert_eq!(table.cell(&id, "Reported by").await, "sam");
    let refused = table
        .act("change", json!({ "rows": [id], "set": { "title": "x" } }))
        .await;
    assert_eq!(refused["changed"], 1);
    let refused = table
        .try_act(
            "change",
            json!({ "rows": [id], "set": { "Reported by": "lee" } }),
        )
        .await;
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("cannot be typed in")
    );
}
