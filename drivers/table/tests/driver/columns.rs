//! Adding, changing and removing columns.

use crate::Table;
use nbk_driver::*;

#[tokio::test]
async fn renaming_breaks_nothing() {
    let table = Table::with(&[
        json!({ "name": "Price", "type": "money", "currency": "EUR" }),
        json!({ "name": "Count", "type": "number" }),
        json!({ "name": "Total", "type": "formula", "formula": "{Price} * Count" }),
        json!({ "name": "Kind", "type": "one_of", "options": ["Old", "New"] }),
    ])
    .await;
    let id = table
        .add(json!({ "price": 2.5, "count": 4, "kind": "Old" }))
        .await;
    let view = json!({ "name": "Old ones", "type": "grid", "filter": { "field": "Kind", "is": "is", "value": "Old" } });
    let view = table.act("add_view", view).await["id"].clone();
    table
        .on("change_field", "price", json!({ "name": "Cost" }))
        .await;
    assert_eq!(table.last_line(), "renamed the field Price to Cost");
    table
        .on("change_field", "kind", json!({ "name": "Age" }))
        .await;
    table
        .on(
            "change_option",
            "kind",
            json!({ "option": "Old", "name": "Ancient" }),
        )
        .await;
    assert_eq!(table.cell(&id, "Total").await, 10);
    assert_eq!(table.field("total").text("formula"), "{price} * {count}");
    let looked = table.look(json!({ "view": view, "as_text": true })).await;
    assert_eq!(
        (&looked["count"], &looked["rows"][0]["values"]["kind"]),
        (&json!(1), &json!("Ancient"))
    );
    // A name can be used once.
    let twice = table
        .try_on("change_field", "count", json!({ "name": "cost" }))
        .await;
    assert_eq!(
        twice,
        Err(Error::bad_input(
            "name",
            "there is a field called cost already"
        ))
    );
}

#[tokio::test]
async fn removing_hides_and_undo_brings_back() {
    let table = Table::with(&[json!({ "name": "Size", "type": "number" })]).await;
    let id = table.add(json!({ "title": "A", "size": 3 })).await;
    table.on("remove_field", "size", Value::Null).await;
    let looked = table.look(Value::Null).await;
    assert_eq!(looked["rows"][0]["values"], json!({ "title": "A" }));
    // The row can still be changed, and keeps what is hidden.
    table.on("set", &id, json!({ "title": "B" })).await;
    table.undo();
    table.undo();
    assert_eq!(table.cell(&id, "size").await, 3);
    // Much later, with the name taken by another one.
    table.on("remove_field", "size", Value::Null).await;
    table
        .act("add_field", json!({ "name": "Size", "type": "text" }))
        .await;
    table.on("restore_field", "size", Value::Null).await;
    assert_eq!(table.field("size").text("name"), "Size 2");
    assert_eq!(table.cell(&id, "Size 2").await, 3);
    assert!(
        table
            .try_on("remove_field", "title", Value::Null)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_new_type_keeps_what_fits_and_shows_what_does_not() {
    let table = Table::with(&[json!({ "name": "Size", "type": "text" })]).await;
    let mut ids = Vec::new();
    for size in ["12", "1,5", "about 3", ""] {
        ids.push(table.add(json!({ "title": "T", "size": size })).await);
    }
    let before = (table.rig.records("row"), table.rig.records("field"));
    let first = table
        .on(
            "change_type",
            "size",
            json!({ "type": "number", "preview": true }),
        )
        .await;
    assert_eq!((&first["kept"], &first["lost"]), (&json!(2), &json!(1)));
    assert_eq!(first["examples"][0]["was"], "about 3");
    assert_eq!(
        (table.rig.records("row"), table.rig.records("field")),
        before
    );

    table
        .on("change_type", "size", json!({ "type": "number" }))
        .await;
    assert_eq!(table.last_line(), "made the field Size a number");
    assert_eq!(table.cell(&ids[1], "size").await, 1.5);
    let looked = table.look(json!({ "fields": ["size"] })).await;
    assert_eq!(
        looked["rows"][2]["values"],
        json!({ "size__was": "about 3" })
    );
    // It stays until somebody types something there.
    table.on("set", &ids[2], json!({ "title": "U" })).await;
    assert_eq!(table.row(&ids[2]).text("size__was"), "about 3");
    // Going back brings it back.
    table
        .on("change_type", "size", json!({ "type": "text" }))
        .await;
    assert_eq!(table.cell(&ids[2], "size").await, "about 3");
    table.undo();
    table.on("set", &ids[2], json!({ "size": 3 })).await;
    assert_eq!(table.row(&ids[2]).fields.get("size__was"), None);
}

#[tokio::test]
async fn types_that_know_each_other() {
    let table = Table::with(&[json!({ "name": "Share", "type": "number" })]).await;
    let id = table.add(json!({ "share": 0.25 })).await;
    let to = async |kind: &str| {
        table
            .on("change_type", "share", json!({ "type": kind }))
            .await;
        table.cell(&id, "share").await
    };
    assert_eq!(to("percent").await, 0.25);
    assert_eq!(to("text").await, "25%");
    assert_eq!(to("percent").await, 0.25);
    assert_eq!(to("one_of").await, "25");
    let options = table.field("share").fields["options"].clone();
    assert_eq!(options[0]["name"], "25%");
    assert_eq!(to("several_of").await, json!(["25"]));
    assert_eq!(to("text").await, "25%");
}

#[tokio::test]
async fn dates_get_a_time_and_lose_it() {
    let table = Table::new("tasks").await;
    let id = table.add(json!({ "due": "2026-12-24" })).await;
    table
        .on("change_field", "due", json!({ "time": true }))
        .await;
    assert_eq!(
        table.row(&id).number("due"),
        Some(crate::NOON - 12 * crate::HOUR)
    );
    table
        .on("change_field", "due", json!({ "time": false }))
        .await;
    assert_eq!(table.row(&id).text("due"), "2026-12-24");
    table
        .on("change_type", "due", json!({ "type": "text" }))
        .await;
    assert_eq!(table.cell(&id, "due").await, "2026-12-24");
    let refused = table
        .try_on("change_type", "status", json!({ "type": "text" }))
        .await;
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("Add another field instead")
    );
}

#[tokio::test]
async fn choices_can_go_and_change_what_is_done() {
    let table = Table::new("tasks").await;
    let a = table
        .add(json!({ "title": "A", "status": "Doing", "priority": "High" }))
        .await;
    let b = table
        .add(json!({ "title": "B", "status": "Done", "priority": "Low" }))
        .await;
    table
        .on(
            "remove_option",
            "priority",
            json!({ "option": "High", "to": "Low" }),
        )
        .await;
    table
        .on("remove_option", "priority", json!({ "option": "Low" }))
        .await;
    assert_eq!(table.row(&a).fields.get("priority"), None);
    // From now on "Doing" counts as done.
    table
        .on(
            "change_option",
            "status",
            json!({ "option": "Doing", "group": "done" }),
        )
        .await;
    assert!(table.row(&a).yes("done"));
    table
        .on(
            "remove_option",
            "status",
            json!({ "option": "Done", "to": "To do" }),
        )
        .await;
    let row = table.row(&b);
    assert_eq!((row.text("status"), row.yes("done")), ("to_do", false));
    let added = table
        .on(
            "add_option",
            "status",
            json!({ "name": "Waiting", "group": "on hold", "after": "To do" }),
        )
        .await;
    assert_eq!(added["option"], "waiting");
    let options = table.field("status").fields["options"].clone();
    assert_eq!(
        (&options[1]["name"], &options[1]["group"]),
        (&json!("Waiting"), &json!("on hold"))
    );
}

#[tokio::test]
async fn formulas_say_what_is_wrong_with_them() {
    let table = Table::with(&[
        json!({ "name": "Price", "type": "number" }),
        json!({ "name": "Due", "type": "date" }),
        json!({ "name": "Tags", "type": "several_of", "options": ["a"] }),
    ])
    .await;
    let why = async |formula: &str| {
        let field = json!({ "name": "F", "type": "formula", "formula": formula });
        table
            .try_act("add_field", field)
            .await
            .unwrap_err()
            .to_string()
    };
    for (formula, says) in [
        (
            "{Pirce} * 2",
            "formula: there is no field called Pirce. Did you mean Price? (at character 1: {Pirce})",
        ),
        (
            "{Price} *",
            "formula: stops in the middle (at character 10)",
        ),
        ("({Price}", "formula: is missing a ) here (at character 9)"),
        (
            "ruond({Price})",
            "formula: there is no function called ruond. Did you mean round? (at character 1: ruond)",
        ),
        (
            "round()",
            "formula: is used like this: round(number, digits) (at character 1: round)",
        ),
        (
            "{Due} * 2",
            "formula: cannot multiply a date and a number (at character 7: *)",
        ),
        (
            "{Tags} = \"a\"",
            "formula: compares a list with one thing. Use has(list, value) (at character 8: =)",
        ),
        (
            "if({Price}, 1, 2)",
            "formula: a condition needs a yes or no and gets a number (at character 4: {Price})",
        ),
        (
            "\"open",
            "formula: is missing a closing \" (at character 1: \"open)",
        ),
        ("", "formula: is empty"),
    ] {
        assert_eq!(why(formula).await, says, "{formula}");
    }
}

#[tokio::test]
async fn no_way_to_run_forever() {
    let table = Table::with(&[
        json!({ "name": "A", "type": "number" }),
        json!({ "name": "B", "type": "formula", "formula": "{A} + 1" }),
        json!({ "name": "C", "type": "formula", "formula": "{B} + 1" }),
    ])
    .await;
    let round = table
        .try_on("change_field", "b", json!({ "formula": "{C} + 1" }))
        .await;
    assert_eq!(
        round.unwrap_err().to_string(),
        "formula: depends on C, which leads back to it"
    );
    // Two devices can still make one. Then the cells say so, and nothing hangs.
    let patch = Record::new("field", "b").with("formula", "{c} + 1");
    table.rig.from_device(Change::Patch(patch)).await.unwrap();
    let id = table.add(json!({ "a": 1 })).await;
    assert!(
        table.cell(&id, "B").await["error"]
            .as_str()
            .unwrap()
            .contains("leads back")
    );
    // Very deep and very long ones are refused.
    let deep = format!("{}1{}", "(".repeat(400), ")".repeat(400));
    let long = vec!["1"; 900].join("+");
    for formula in [deep, long, "-".repeat(3000) + "1"] {
        let field = json!({ "name": "D", "type": "formula", "formula": formula });
        assert!(table.try_act("add_field", field).await.is_err());
    }
}

#[tokio::test]
async fn results_and_titles_can_be_kept() {
    let table = Table::with(&[
        json!({ "name": "Hours", "type": "number" }),
        json!({ "name": "Cost", "type": "formula", "formula": "{Hours} * 10", "show": "money", "currency": "EUR" }),
        json!({ "name": "Needs", "type": "relation", "many": true, "back_name": "Needed by" }),
    ])
    .await;
    let one = table.add(json!({ "title": "One", "hours": 2 })).await;
    let two = table.add(json!({ "title": "Two", "needs": [one] })).await;
    // From now on somebody types it.
    table
        .on(
            "change_type",
            "cost",
            json!({ "type": "money", "currency": "EUR" }),
        )
        .await;
    table.on("set", &one, json!({ "hours": 5 })).await;
    assert_eq!(table.cell(&one, "cost").await, 20);
    table
        .on("change_type", "needs", json!({ "type": "text" }))
        .await;
    assert_eq!(table.cell(&two, "needs").await, "One");
    // And back again, by title.
    table
        .on("change_type", "needs", json!({ "type": "relation" }))
        .await;
    assert_eq!(table.cell(&two, "needs").await, json!([one]));
}

#[tokio::test]
async fn a_range_becomes_a_day_and_a_text() {
    let table = Table::with(&[json!({ "name": "Trip", "type": "date", "range": true })]).await;
    let id = table
        .add(json!({ "trip": "2026-12-24", "trip__end": "2026-12-27" }))
        .await;
    table
        .on("change_type", "trip", json!({ "type": "text" }))
        .await;
    assert_eq!(table.cell(&id, "trip").await, "2026-12-24 – 2026-12-27");
    table
        .on(
            "change_type",
            "trip",
            json!({ "type": "date", "range": true }),
        )
        .await;
    assert_eq!(table.row(&id).text("trip__end"), "2026-12-27");
    table
        .on("change_field", "trip", json!({ "range": false }))
        .await;
    assert_eq!(table.row(&id).fields.get("trip__end"), None);
    table
        .on("change_field", "trip", json!({ "range": true }))
        .await;
    assert_eq!(table.row(&id).text("trip__end"), "2026-12-24");
    // Worked out for a while, and then not.
    table
        .on(
            "change_type",
            "trip",
            json!({ "type": "formula", "formula": "1 + 1" }),
        )
        .await;
    assert_eq!(table.cell(&id, "trip").await, 2);
    table.undo();
    assert_eq!(table.row(&id).text("trip"), "2026-12-24");
}
