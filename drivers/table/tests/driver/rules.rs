//! "When this happens, do that", and forms.

use crate::{DAY, HOUR, NOON, Table};
use nbk_driver::*;

async fn tasks() -> Table {
    let table = Table::new("tasks").await;
    // Only the rules of the test.
    let due = table.rig.records("rule")[0].id.clone();
    table.on("remove_rule", &due, Value::Null).await;
    table
}

#[tokio::test]
async fn when_status_becomes_done_tell_dana() {
    let table = tasks().await;
    let rule = json!({
        "name": "Tell Dana", "when": "changed", "field": "Status", "value": "Done",
        "do": [{ "tell": { "user": "dana" }, "text": "{Title} is done, due {Due}" }],
    });
    table.act("add_rule", rule).await;
    let id = table
        .add(json!({ "title": "Login", "due": "2026-12-24" }))
        .await;
    table.on("set", &id, json!({ "status": "Doing" })).await;
    assert_eq!(table.rig.told("dana"), Vec::<String>::new());
    table.on("set", &id, json!({ "status": "Done" })).await;
    assert_eq!(table.rig.told("dana"), ["Login is done, due 2026-12-24"]);
    // Renaming what it is about changes nothing.
    table
        .on("change_field", "status", json!({ "name": "Stage" }))
        .await;
    table
        .on(
            "change_option",
            "status",
            json!({ "option": "Done", "name": "Finished" }),
        )
        .await;
    table.on("done", &id, Value::Null).await;
    table.on("done", &id, Value::Null).await;
    assert_eq!(table.rig.told("dana").len(), 2);
    // And neither does being offline.
    let back = Record::new("row", &id).with("status", "to_do");
    table.rig.from_device(Change::Patch(back)).await.unwrap();
    let done = Record::new("row", &id).with("status", "done");
    table.rig.from_device(Change::Patch(done)).await.unwrap();
    assert_eq!(table.rig.told("dana").len(), 3);
    // One step, undone in one step.
    let rules = table.rig.records("rule");
    table
        .on("change_rule", &rules[0].id, json!({ "on": false }))
        .await;
    table.on("done", &id, Value::Null).await;
    table.on("done", &id, Value::Null).await;
    assert_eq!(table.rig.told("dana").len(), 3);
}

#[tokio::test]
async fn rules_cannot_chase_each_other() {
    let table = tasks().await;
    for (from, to) in [("Doing", "Done"), ("Done", "To do"), ("To do", "Doing")] {
        let rule = json!({
            "name": from, "when": "changed", "field": "status", "value": from,
            "do": [{ "set": "status", "to": to }, { "add": { "title": "Again {Title}" } }],
        });
        table.act("add_rule", rule).await;
    }
    let more = json!({ "name": "More", "when": "added", "do": [{ "add": { "title": "Below" }, "under": true }] });
    table.act("add_rule", more).await;
    let id = table.add(json!({ "title": "Start" })).await;
    assert_eq!(table.rig.records("row").len(), 2);
    let before = table.rig.records("row");
    table.on("set", &id, json!({ "status": "Doing" })).await;
    // Doing became Done, which became To do. That is where it started, so the
    // third one has nothing to do, and all of it was one step.
    assert_eq!(table.rig.records("row").len(), 4);
    assert_eq!(table.row(&id).text("status"), "to_do");
    table.undo();
    assert_eq!(table.rig.records("row"), before);
}

#[tokio::test]
async fn a_row_enters_a_view() {
    let table = tasks().await;
    let view = json!({
        "name": "On fire", "type": "list",
        "filter": { "all": [
            { "field": "priority", "is": "is", "value": "Urgent" },
            { "field": "due", "is": "at_most", "value": "today" },
        ] },
    });
    let view = table.act("add_view", view).await["id"].clone();
    let rule = json!({
        "name": "Fire", "when": "enters", "view": view, "only": { "field": "who", "is": "empty" },
        "do": [{ "set": "who", "to": "Dana" }, { "tell": "admins", "text": "{Title} is on fire" }],
    });
    table.act("add_rule", rule).await;
    let id = table
        .add(json!({ "title": "Server", "priority": "Urgent" }))
        .await;
    assert_eq!(table.row(&id).fields.get("who"), None);
    table.on("set", &id, json!({ "due": "2026-12-23" })).await;
    assert_eq!(table.row(&id).texts("who"), ["dana"]);
    let told = table.rig.notices();
    assert!(
        told.contains(&(To::Admins, "Server is on fire".into())),
        "{told:?}"
    );
    // It is in there already, so this is not news.
    let count = told.len();
    table
        .on("set", &id, json!({ "title": "Servers", "who": [] }))
        .await;
    assert_eq!(table.rig.notices().len(), count);
}

#[tokio::test]
async fn a_date_is_reached_once() {
    let table = Table::new("tasks").await;
    // The rule every list of tasks starts with: nine in the morning, UTC here.
    let id = table
        .add(json!({ "title": "Taxes", "due": "2026-12-26", "who": ["dana"] }))
        .await;
    table
        .add(json!({ "title": "Old", "due": "2026-12-01", "who": ["dana"] }))
        .await;
    table
        .add(json!({ "title": "Done", "due": "2026-12-26", "who": ["dana"], "status": "Done" }))
        .await;
    let told = || {
        let all = table.rig.told("dana");
        all.into_iter()
            .filter(|t| t.starts_with("Due"))
            .collect::<Vec<_>>()
    };
    let nine = NOON + 2 * DAY - 3 * HOUR;
    assert_eq!(table.rig.wakes()["dates"], nine);
    table.rig.wake_until(nine - 1).await.unwrap();
    assert_eq!(told(), Vec::<String>::new());
    table.rig.wake_until(nine + 5 * DAY).await.unwrap();
    assert_eq!(told(), ["Due today: Taxes"]);
    // Put off, it comes again on the new day.
    table.on("set", &id, json!({ "due": "2027-01-04" })).await;
    table.rig.wake_until(NOON + 30 * DAY).await.unwrap();
    assert_eq!(told().len(), 2);
}

/// The server was off at nine, and on for the first time days later. Everybody
/// still hears about it, and nobody is told that it is today.
#[tokio::test]
async fn a_rule_that_runs_late_says_the_day() {
    let table = Table::new("tasks").await;
    for (title, due) in [("Taxes", "2026-12-25"), ("Rent", "2026-12-28")] {
        table
            .add(json!({ "title": title, "due": due, "who": ["dana"] }))
            .await;
    }
    table.rig.wait(5 * DAY);
    table.rig.wake_until(NOON + 5 * DAY).await.unwrap();
    let mut told = table.rig.told("dana");
    told.retain(|t| t.starts_with("Due"));
    assert_eq!(told, ["Due 25 Dec: Taxes", "Due yesterday: Rent"]);
}

#[tokio::test]
async fn before_a_meeting_starts() {
    let when = json!({ "name": "When", "type": "date", "time": true, "range": true });
    let table = Table::with(&[when]).await;
    let rule = json!({
        "name": "Soon", "when": "date", "field": "When", "minutes": -10,
        "do": [{ "tell": "everyone", "text": "{Title} starts soon" }],
    });
    table.act("add_rule", rule).await;
    for (title, start) in [("Lunch", NOON + HOUR), ("Dinner", NOON + 7 * HOUR)] {
        table
            .add(json!({ "title": title, "when": start, "when__end": start + HOUR }))
            .await;
    }
    table.rig.wake_until(NOON + 50 * 60_000).await.unwrap();
    assert_eq!(table.rig.told("lee"), ["Lunch starts soon"]);
    table.rig.wake_until(NOON + DAY).await.unwrap();
    assert_eq!(
        table.rig.told("lee"),
        ["Lunch starts soon", "Dinner starts soon"]
    );
}

#[tokio::test]
async fn a_rule_that_stops_working_says_so() {
    let table = tasks().await;
    let rule = json!({
        "name": "Sort out", "when": "added",
        "do": [{ "set": "priority", "to": "High" }],
    });
    table.act("add_rule", rule.clone()).await;
    let health = async || {
        nbk_table::Tables
            .health(&table.rig.cx("sam", Level::Read))
            .await
            .unwrap()
    };
    assert_eq!(health().await, Health::Fine);
    table.on("remove_field", "priority", Value::Null).await;
    // People can still work.
    table.add(json!({ "title": "Still fine" })).await;
    let Health::Stuck { why, .. } = health().await else {
        panic!("nobody noticed");
    };
    assert_eq!(
        why,
        "The rule Sort out does not work: priority: there is no field called priority"
    );
    let mut wrong = rule;
    wrong["do"] = json!([{ "set": "Due", "to": "no date" }]);
    assert!(table.try_act("add_rule", wrong).await.is_err());
    let chasing = json!({
        "name": "Later", "when": "date", "field": "due", "do": [{ "set": "due", "to": "tomorrow" }],
    });
    let refused = table.try_act("add_rule", chasing).await;
    assert_eq!(
        refused,
        Err(Error::bad_input(
            "do",
            "cannot change the date it waits for"
        ))
    );
}

#[tokio::test]
async fn many_rows_do_not_send_many_notices() {
    let table = tasks().await;
    let rule = json!({ "name": "All", "when": "added", "do": [{ "tell": "everyone", "text": "New: {Title}" }] });
    table.act("add_rule", rule).await;
    let rows: Vec<_> = (0..300)
        .map(|n| json!({ "title": format!("Row {n}") }))
        .collect();
    table.act("add_many", json!({ "rows": rows })).await;
    assert_eq!(table.rig.told("lee").len(), 20);
}

#[tokio::test]
async fn a_form_others_can_fill_in() {
    let table = Table::new("bugs").await;
    let form = table
        .rig
        .records("view")
        .into_iter()
        .find(|v| v.text("type") == "form")
        .unwrap();
    // One rule for the new row, and one that goes wrong and would note that on
    // itself. From a form, only the new rows are saved.
    let minor =
        json!({ "name": "Minor", "when": "added", "do": [{ "set": "Severity", "to": "Minor" }] });
    table.act("add_rule", minor).await;
    let wrong = json!({
        "name": "Follow up", "when": "added",
        "do": [{ "add": { "title": "Look at {Title}", "who": "{Title}" } }],
    });
    table.act("add_rule", wrong).await;
    let ask =
        |action: &'static str, input: Value| table.rig.act_from_outside("claude", action, input);
    let shown = ask("show_form", json!({ "view": form.id })).await.unwrap();
    assert_eq!(shown["questions"][0]["label"], "What happens?");
    assert_eq!(shown["questions"][2]["options"][0]["name"], "Critical");
    let answer = |values: Value| json!({ "view": form.id, "values": values });
    let made = ask(
        "fill_in",
        answer(json!({ "title": "It crashes", "found_in": "1.2" })),
    )
    .await
    .unwrap();
    let row = table.row(made["id"].as_str().unwrap());
    assert_eq!(
        (row.text("title"), row.text("status"), row.number("number")),
        ("It crashes", "new", Some(1))
    );
    assert_eq!(made["thanks"], "Thank you. We will have a look.");
    assert_eq!(row.text("severity"), "minor");
    let rows = table.rig.records("row");
    assert!(rows.iter().any(|r| r.text("title") == "Look at It crashes"));
    let rules = table.rig.records("rule");
    assert!(rules.iter().all(|r| r.text("trouble").is_empty()));
    assert_eq!(table.last_line(), "filled in Report a bug: It crashes");
    let refused = async |values: Value| {
        ask("fill_in", answer(values))
            .await
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        refused(json!({ "found_in": "1.2" })).await,
        "title: Title needs an answer"
    );
    assert_eq!(
        refused(json!({ "title": "x", "status": "Fixed" })).await,
        "status: is not asked for in this form"
    );
    // Nobody from outside gets anywhere else.
    assert!(ask("look", Value::Null).await.is_err());
    let grid = table
        .rig
        .records("view")
        .into_iter()
        .find(|v| v.text("type") == "grid")
        .unwrap();
    assert!(ask("show_form", json!({ "view": grid.id })).await.is_err());
    table
        .on("change_view", &form.id, json!({ "closed": true }))
        .await;
    assert_eq!(
        refused(json!({ "title": "x" })).await,
        "view: this form is closed"
    );
}
