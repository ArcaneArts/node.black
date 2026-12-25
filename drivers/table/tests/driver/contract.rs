//! What every driver has to keep to, and what everybody's tables have in common.

use crate::{DAY, NOON, Table};
use nbk_driver::*;
use nbk_driver_test::{Sample, problems};
use nbk_table::Tables;
use std::sync::Arc;

/// Uses every action once. An action on a column gets the last by ID, so that
/// one is called `zz`.
fn steps() -> Vec<(&'static str, Value)> {
    // The IDs the test kit gives out are always the same.
    let (first, second) = ("id000002", "id000004");
    vec![
        (
            "add",
            json!({ "title": "One", "text": "See node:abc#row/1." }),
        ),
        ("add", json!({ "title": "Two", "parent": first })),
        (
            "add_field",
            json!({ "name": "zz", "type": "text", "default": "3, 4" }),
        ),
        (
            "add_many",
            json!({ "rows": [{ "title": "Three" }, { "title": "Four", "zz": "x" }] }),
        ),
        ("change_field", json!({ "name": "Zz top", "note": "Sizes" })),
        ("change_type", json!({ "type": "one_of", "preview": true })),
        ("change_type", json!({ "type": "one_of" })),
        ("add_option", json!({ "name": "Huge" })),
        (
            "change_option",
            json!({ "option": "Huge", "name": "Giant", "after": "" }),
        ),
        ("remove_option", json!({ "option": "Giant" })),
        ("remove_field", Value::Null),
        ("restore_field", Value::Null),
        ("set", json!({ "title": "Renamed", "text": "Hello" })),
        (
            "change",
            json!({ "rows": [first, second], "set": { "title": "Same" } }),
        ),
        (
            "move",
            json!({ "rows": [second], "before": first, "parent": "" }),
        ),
        ("copy", json!({ "rows": [first] })),
        ("archive", json!({ "rows": [second] })),
        ("archive", json!({ "rows": [second], "back": true })),
        ("add_field", json!({ "name": "Status", "type": "status" })),
        ("done", Value::Null),
        (
            "paste",
            json!({ "text": "a\tx\nb\ty", "fields": ["title", "zz"], "rows": [first] }),
        ),
        ("save_template", json!({ "name": "Usual" })),
        ("remove_template", Value::Null),
        (
            "add_view",
            json!({ "name": "Zz", "type": "form", "questions": ["title"] }),
        ),
        (
            "change_view",
            json!({ "filter": { "field": "Status", "is": "is_not", "value": "Done" } }),
        ),
        (
            "add_my_view",
            json!({ "name": "Mine", "type": "board", "group": "status" }),
        ),
        ("change_my_view", json!({ "group_down": true })),
        (
            "look",
            json!({ "group": "status", "as_text": true, "totals": { "title": "filled" } }),
        ),
        ("remove_my_view", Value::Null),
        (
            "add_rule",
            json!({ "name": "Tell", "when": "added", "do": [{ "tell": "everyone" }] }),
        ),
        ("change_rule", json!({ "on": false })),
        ("remove_rule", Value::Null),
        ("read_csv", json!({ "text": "Name,Size\na,1\nb,2" })),
        ("import_csv", json!({ "text": "Name,Size\na,1\nb,2" })),
        ("show_form", json!({ "view": "Zz" })),
        (
            "fill_in",
            json!({ "view": "Zz", "values": { "title": "From a form" } }),
        ),
        ("remove_view", Value::Null),
        ("remove", json!({ "rows": [first] })),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_contract() {
    let mut sample = Sample {
        kind: "table",
        create: json!({ "template": "empty" }),
        steps: steps(),
    };
    let found = problems(Arc::new(Tables), vec![sample.clone()]).await;
    assert_eq!(found, Vec::<String>::new());
    // On the real core, without the steps that know the IDs of the test kit.
    let steps = sample.steps.into_iter();
    let fits = steps.filter(|(_, input)| !input.to_string().contains("id0000"));
    sample.steps = fits.collect();
    let found = nbk_tree_test::problems(Arc::new(Tables), vec![sample]).await;
    assert_eq!(found, Vec::<String>::new());
}

#[tokio::test]
async fn every_template_opens() {
    for template in ["empty", "tasks", "bugs", "content", "contacts"] {
        let table = Table::new(template).await;
        table.add(json!({ "title": "First" })).await;
        for view in table.rig.records("view") {
            if view.text("type") == "form" {
                continue;
            }
            let looked = table.look(json!({ "view": view.id })).await;
            let late = view.text("name") == "Late";
            assert_eq!(
                looked["count"],
                u64::from(!late),
                "{template}: {}",
                view.text("name")
            );
        }
    }
    let refused = Table::new("tasks")
        .await
        .try_act("add", json!({ "nonsense": 1 }))
        .await;
    assert_eq!(
        refused,
        Err(Error::bad_input("nonsense", "there is no such field"))
    );
}

#[tokio::test]
async fn an_ai_sees_the_columns_and_the_choices() {
    let table = Table::new("tasks").await;
    let kind = table.rig.kind().unwrap();
    let add = kind.action("add").unwrap();
    let status = add.input.iter().find(|f| f.id == "status").unwrap();
    let names = ["To do", "Doing", "Done", "to_do", "doing", "done"];
    assert_eq!(status.holds, Holds::OneOf(names.map(str::to_owned).into()));
    let ids: Vec<_> = add.input.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(
        ids[..6],
        ["title", "status", "who", "due", "priority", "blocked_by"]
    );
    let refused = table
        .try_act("add", json!({ "title": "x", "status": "Lost" }))
        .await;
    assert!(matches!(refused, Err(Error::BadInput { field, .. }) if field == "status"));
}

#[tokio::test]
async fn other_apps_find_what_they_look_for() {
    let table = Table::new("tasks").await;
    let kind = table.rig.kind().unwrap();
    let id = table
        .add(json!({ "title": "Launch", "status": "Doing", "who": ["dana"], "due": "2026-12-30" }))
        .await;
    let row = table.row(&id);
    let field = |shape: &str, field: &str| {
        let fits = kind.provides.iter().find(|p| p.shape == shape).unwrap();
        row.fields
            .get(&fits.fields[field])
            .cloned()
            .unwrap_or_default()
    };
    let shapes = async |table: &Table| {
        let kind = table.rig.kind().unwrap();
        kind.provides
            .into_iter()
            .map(|p| p.shape)
            .collect::<Vec<_>>()
    };
    assert_eq!(field("tasks", "title"), "Launch");
    assert_eq!(field("tasks", "done"), false);
    assert_eq!(field("tasks", "due"), "2026-12-30");
    assert_eq!(field("tasks", "who"), json!(["dana"]));
    assert_eq!(field("events", "start"), "2026-12-30");
    assert_eq!(field("events", "end"), "2026-12-30");
    // Contacts are not tasks, and an empty table is nothing in particular.
    assert_eq!(shapes(&table).await, ["events", "tasks"]);
    assert_eq!(shapes(&Table::new("contacts").await).await, ["people"]);
    assert_eq!(
        shapes(&Table::new("empty").await).await,
        Vec::<String>::new()
    );
    // Another date can be the one that counts.
    table
        .act(
            "add_field",
            json!({ "name": "Start", "type": "date", "range": true }),
        )
        .await;
    table
        .on("change_field", "start", json!({ "main": true }))
        .await;
    assert!(!table.field("due").yes("main"));
    let kind = table.rig.kind().unwrap();
    assert_eq!(kind.provides[0].fields["end"], "start__end");
}

#[tokio::test]
async fn search_finds_what_is_in_a_row() {
    let table = Table::new("tasks").await;
    let id = table
        .add(json!({ "title": "Launch", "status": "Doing", "text": "Ask about node:k29x, then go." }))
        .await;
    let cx = table.rig.cx("sam", Level::Read);
    let found = Tables
        .scrape(&cx, &Item::Record(table.row(&id)))
        .await
        .unwrap()
        .remove(0);
    assert_eq!(
        (found.title.as_str(), found.links),
        ("Launch", vec!["node:k29x".to_owned()])
    );
    assert!(found.text.contains("Doing") && found.text.contains("Ask about"));
    assert_eq!(found.facts["status"], "Doing");
}

#[tokio::test]
async fn a_change_from_a_device_is_put_right_and_not_refused() {
    let table = Table::new("tasks").await;
    let (one, two) = (
        table.add(json!({ "title": "One" })).await,
        table.add(json!({ "title": "Two" })).await,
    );
    let device = async |id: &str, field: &str, value: Value| {
        let patch = Record::new("row", id).with(field, value);
        table.rig.from_device(Change::Patch(patch)).await
    };
    // Only the status, only one side of a relation, and a choice nobody knows.
    device(&one, "status", "done".into()).await.unwrap();
    assert!(table.row(&one).yes("done"));
    device(&one, "done", false.into()).await.unwrap();
    assert_eq!(table.row(&one).text("status"), "to_do");
    device(&one, "blocked_by", json!([two])).await.unwrap();
    device(&two, "priority", "very_high".into()).await.unwrap();
    assert_eq!(table.row(&two).texts("blocks"), [one.as_str()]);
    let options = table.field("priority").fields["options"].clone();
    assert_eq!(options[4]["name"], "Very high");
    device(&one, "blocked_by", Value::Null).await.unwrap();
    assert_eq!(table.row(&two).fields.get("blocks"), None);
    // What would do damage is refused.
    device(&one, "parent", two.clone().into()).await.unwrap();
    assert!(device(&two, "parent", one.clone().into()).await.is_err());
    assert!(device(&two, "pos", "0".into()).await.is_err());
}

#[tokio::test]
async fn another_app_can_put_a_task_in() {
    let table = Table::new("bugs").await;
    table
        .on("change_field", "severity", json!({ "default": "Minor" }))
        .await;
    let first = table.add(json!({ "title": "First" })).await;
    // What mail knows about a task: the fields of the shape and nothing else.
    let kind = table.rig.kind().unwrap();
    let tasks = kind.provides.iter().find(|p| p.shape == "tasks").unwrap();
    let put = async |id: &str, done: bool| {
        let task = Record::new(&tasks.record, id)
            .with(&tasks.fields["title"], "From a mail")
            .with(&tasks.fields["done"], done);
        table.rig.from_device(Change::Put(task)).await.unwrap();
        table.row(id)
    };
    let row = put("mail1", false).await;
    assert!(row.text("pos") > table.row(&first).text("pos"));
    assert_eq!((row.text("status"), row.text("severity")), ("new", "minor"));
    assert_eq!(
        (row.number("number"), row.text("made_by")),
        (Some(2), "sam")
    );
    assert_eq!(row.number("made_at"), Some(NOON));
    let row = put("mail2", true).await;
    assert_eq!((row.text("status"), row.yes("done")), ("fixed", true));
    let all = ["First", "From a mail", "From a mail"];
    assert_eq!(table.titles(Value::Null).await, all);
}

#[tokio::test]
async fn numbers_about_a_table() {
    let table = Table::new("tasks").await;
    table
        .add(json!({ "title": "Late", "due": "2026-12-01" }))
        .await;
    table
        .add(json!({ "title": "Done", "due": "2026-12-01", "status": "Done" }))
        .await;
    let gone = table.add(json!({ "title": "Gone" })).await;
    table.act("archive", json!({ "rows": [gone] })).await;
    let stats = Tables
        .stats(&table.rig.cx("sam", Level::Read))
        .await
        .unwrap();
    let counts: Vec<_> = stats.iter().map(|s| (s.id.as_str(), s.count)).collect();
    assert_eq!(counts, [("rows", 2), ("open", 1), ("late", 1)]);
}

#[test]
fn the_tests_agree_on_the_time() {
    assert_eq!(NOON % DAY, DAY / 2);
}
