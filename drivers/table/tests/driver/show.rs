//! Showing rows: filters, sorting, groups, what is worked out, other tables.

use crate::{DAY, NOON, Table};
use nbk_driver::*;

async fn plan() -> Table {
    let table = Table::new("tasks").await;
    let rows = json!([
        { "title": "Late", "due": "2026-12-20", "who": ["sam"], "priority": "Low" },
        { "title": "Today", "due": "2026-12-24", "who": ["dana", "sam"], "status": "Doing" },
        { "title": "Next week", "due": "2026-12-29", "priority": "Urgent" },
        { "title": "Someday", "who": ["dana"] },
        { "title": "Finished", "due": "2026-12-19", "status": "Done", "priority": "High" },
    ]);
    table.act("add_many", json!({ "rows": rows })).await;
    table
}

#[tokio::test]
async fn filters() {
    let table = plan().await;
    let test =
        |field: &str, is: &str, value: Value| json!({ "field": field, "is": is, "value": value });
    let open = test("done", "is", false.into());
    for (filter, found) in [
        (
            test("due", "before", "today".into()),
            vec!["Late", "Finished"],
        ),
        (
            test("due", "at_most", "today".into()),
            vec!["Late", "Today", "Finished"],
        ),
        (test("due", "on", "today".into()), vec!["Today"]),
        (
            test("due", "is_not", "today".into()),
            vec!["Late", "Next week", "Someday", "Finished"],
        ),
        (test("due", "in", "week+1".into()), vec!["Next week"]),
        (test("due", "after", "in 2 days".into()), vec!["Next week"]),
        (test("due", "empty", Value::Null), vec!["Someday"]),
        (test("who", "has", "me".into()), vec!["Late", "Today"]),
        (
            test("who", "none_of", json!(["Dana"])),
            vec!["Late", "Next week", "Finished"],
        ),
        (
            test("status", "any_of", json!(["Doing", "Done"])),
            vec!["Today", "Finished"],
        ),
        (
            test("status", "is_not", "To do".into()),
            vec!["Today", "Finished"],
        ),
        (test("title", "has", "DAY".into()), vec!["Today", "Someday"]),
        (test("title", "is", "today".into()), vec!["Today"]),
        (
            json!({ "all": [test("due", "before", "today".into()), open] }),
            vec!["Late"],
        ),
        (
            json!({ "any": [
                test("priority", "is", "Urgent".into()),
                { "all": [test("due", "empty", Value::Null), { "not": test("done", "is", true.into()) }] },
            ] }),
            vec!["Next week", "Someday"],
        ),
        // Still being put together.
        (
            json!({ "any": [] }),
            vec!["Late", "Today", "Next week", "Someday", "Finished"],
        ),
    ] {
        assert_eq!(
            table.titles(json!({ "filter": filter })).await,
            found,
            "{filter}"
        );
    }
    let refused = |filter: Value| {
        table
            .rig
            .act(Level::Read, "look", None, json!({ "filter": filter }))
    };
    assert!(refused(test("due", "has", "x".into())).await.is_err());
    assert!(
        refused(test("priority", "is", "Urgnt".into()))
            .await
            .unwrap_err()
            .to_string()
            .contains("Did you mean Urgent?")
    );
    let mut deep = test("title", "empty", Value::Null);
    for _ in 0..50 {
        deep = json!({ "not": deep });
    }
    assert!(refused(deep).await.is_err());
}

#[tokio::test]
async fn sorting_and_groups() {
    let table = plan().await;
    let by = |sort: Value| json!({ "sort": sort });
    assert_eq!(
        table.titles(by(json!(["due"]))).await,
        ["Finished", "Late", "Today", "Next week", "Someday"]
    );
    // What has no date is last either way.
    assert_eq!(
        table
            .titles(by(json!([{ "field": "due", "down": true }])))
            .await,
        ["Next week", "Today", "Late", "Finished", "Someday"]
    );
    // Choices are in their own order, and not by letter.
    assert_eq!(
        table.titles(by(json!(["priority", "title"]))).await,
        ["Next week", "Finished", "Late", "Someday", "Today"]
    );
    let looked = table
        .look(json!({ "group": "status", "sort": ["due"], "totals": { "due": "earliest" } }))
        .await;
    let groups = looked["groups"].as_array().unwrap();
    let seen: Vec<_> = groups
        .iter()
        .map(|g| (g["name"].as_str().unwrap(), g["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(seen, [("To do", 3), ("Doing", 1), ("Done", 1)]);
    assert_eq!(groups[0]["totals"]["due"], "2026-12-20");
    assert_eq!(looked["totals"]["due"], "2026-12-19");
    // By name, and not by whatever the IDs of people are.
    let looked = table.look(json!({ "group": "who" })).await;
    assert_eq!(looked["people"], json!({ "sam": "sam", "dana": "Dana" }));
}

#[tokio::test]
async fn page_by_page_is_the_same_as_all_at_once() {
    let table = plan().await;
    let rows: Vec<_> = (0..60)
        .map(|n| json!({ "title": format!("Row {}", n % 7), "priority": (["Low", "High", ""][n % 3]) }))
        .collect();
    table.act("add_many", json!({ "rows": rows })).await;
    table
        .act(
            "add_field",
            json!({ "name": "Long", "type": "formula", "formula": "length({Title})" }),
        )
        .await;
    for input in [
        json!({}),
        json!({ "sort": ["title"] }),
        json!({ "group": "priority", "sort": [{ "field": "title", "down": true }] }),
        // This one the store cannot sort.
        json!({ "sort": ["long", "priority"] }),
    ] {
        let ids = |looked: &Value| -> Vec<String> {
            let rows = looked["rows"].as_array().unwrap().iter();
            rows.map(|r| r["id"].as_str().unwrap().to_owned()).collect()
        };
        let mut whole = input.clone();
        whole["limit"] = 1000.into();
        let whole = ids(&table.look(whole).await);
        assert_eq!(whole.len(), 65);
        let (mut paged, mut after) = (Vec::new(), Value::Null);
        loop {
            let mut page = input.clone();
            (page["limit"], page["after"]) = (7.into(), after);
            let page = table.look(page).await;
            paged.extend(ids(&page));
            after = page["next"].clone();
            if after.is_null() {
                break;
            }
        }
        assert_eq!(paged, whole, "{input}");
    }
}

#[tokio::test]
async fn the_order_by_itself_and_rows_by_themselves() {
    let table = plan().await;
    let ids = |rows: &Value| -> Vec<String> {
        let rows = rows.as_array().unwrap().iter();
        rows.map(|r| r["id"].as_str().or(r.as_str()).unwrap().to_owned())
            .collect()
    };
    for input in [
        json!({}),
        json!({ "sort": ["due"] }),
        json!({ "group": "priority", "sort": [{ "field": "title", "down": true }] }),
        json!({ "filter": { "field": "who", "is": "has", "value": "dana" }, "group": "status" }),
    ] {
        let whole = table.look(input.clone()).await;
        let mut asked = input.clone();
        asked["order"] = true.into();
        let order = table.look(asked).await;
        assert_eq!(ids(&order["order"]), ids(&whole["rows"]), "{input}");
        assert_eq!(order["count"], whole["count"], "{input}");
        assert_eq!(order["fields"], whole["fields"], "{input}");
        assert!(order["rows"].is_null());
        // The groups say how many rows of the list belong to each.
        let names = |looked: &Value| -> Vec<Value> {
            let groups = looked["groups"].as_array().cloned().unwrap_or_default();
            groups
                .iter()
                .map(|g| json!([g["name"], g["count"]]))
                .collect()
        };
        assert_eq!(names(&order), names(&whole), "{input}");
        assert_eq!(order.get("groups").is_some(), input.get("group").is_some());
        let groups = order["groups"].as_array().cloned().unwrap_or_default();
        for group in groups {
            assert_eq!(group["rows"], group["count"], "{input}");
        }
    }
    // A few rows, in the order they were asked for. One that is gone is left out.
    let all = ids(&table.look(json!({})).await["rows"]);
    let some = json!([all[3], "gone", all[0]]);
    let input = json!({ "rows": some, "fields": ["title"] });
    let looked = table.look(input).await;
    assert_eq!(ids(&looked["rows"]), [all[3].clone(), all[0].clone()]);
    assert!(looked["count"].is_null());

    // Subtasks stand under their task, unless the view says otherwise, or the
    // task is not in the list.
    let sub = table
        .add(json!({ "title": "Sub", "parent": all[0], "who": ["lee"] }))
        .await;
    let order = table.look(json!({ "order": true })).await;
    assert_eq!(ids(&order["order"]), all);
    assert_eq!(order["under"][&all[0]], json!([sub]));
    let lee = json!({ "field": "who", "is": "has", "value": "lee" });
    let order = table.look(json!({ "order": true, "filter": lee })).await;
    assert_eq!(
        (ids(&order["order"]), &order["under"]),
        (vec![sub.clone()], &json!({}))
    );
    let flat = json!({ "name": "Flat", "type": "grid", "subtasks": "flat" });
    let flat = table.act("add_view", flat).await["id"].clone();
    let order = table.look(json!({ "order": true, "view": flat })).await;
    assert_eq!(ids(&order["order"]).len(), 6);
}

#[tokio::test]
async fn views_for_everyone_and_for_you() {
    let table = plan().await;
    let view = json!({
        "name": "Mine", "type": "board", "group": "Status",
        "filter": { "field": "Who", "is": "has", "value": "me" },
        "columns": ["Title", { "field": "Due", "width": 9000, "hidden": true }],
    });
    let shared = table.act("add_view", view.clone()).await["id"].clone();
    // "Me" is whoever looks.
    let seen = async |user: &str| {
        let looked = table
            .rig
            .act_as(user, Level::Read, "look", None, json!({ "view": shared }))
            .await
            .unwrap();
        looked["count"].clone()
    };
    assert_eq!(
        (seen("sam").await, seen("dana").await, seen("lee").await),
        (2.into(), 2.into(), 0.into())
    );
    let looked = table.look(json!({ "view": "mine" })).await;
    let names: Vec<_> = looked["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].clone())
        .collect();
    assert!(
        names.contains(&"title".into())
            && names.contains(&"status".into())
            && !names.contains(&"due".into())
    );
    assert_eq!(table.last_line(), "added the view Mine");

    // One of your own takes no more than Read, and is nobody else's business.
    let lines = table.rig.activity().len();
    let own = table
        .rig
        .act_as("lee", Level::Read, "add_my_view", None, view)
        .await
        .unwrap()["id"]
        .clone();
    let theirs = table
        .rig
        .act_as("sam", Level::Admin, "look", None, json!({ "view": own }))
        .await;
    assert_eq!(
        theirs,
        Err(Error::not_found(format!("view {}", own.as_str().unwrap())))
    );
    assert_eq!(table.rig.activity().len(), lines);
    let refused = table
        .rig
        .act_as(
            "lee",
            Level::Read,
            "add_view",
            None,
            json!({ "name": "x", "type": "grid" }),
        )
        .await;
    assert_eq!(
        refused,
        Err(Error::NoAccess {
            needs: Level::Write
        })
    );

    // A view still opens after what it looked at is gone.
    table.on("remove_field", "who", Value::Null).await;
    table.on("remove_field", "status", Value::Null).await;
    assert_eq!(table.look(json!({ "view": shared })).await["count"], 5);
}

#[tokio::test]
async fn formulas() {
    let table = Table::with(&[
        json!({ "name": "Price", "type": "money", "currency": "EUR" }),
        json!({ "name": "Count", "type": "number" }),
        json!({ "name": "Due", "type": "date" }),
        json!({ "name": "Tags", "type": "several_of", "options": ["Red", "Blue"] }),
        json!({ "name": "Who", "type": "person" }),
        json!({ "name": "Trip", "type": "date", "range": true }),
        json!({ "name": "F", "type": "formula", "formula": "1" }),
    ])
    .await;
    let full = json!({
        "title": "Ann’s \"trip\"", "price": 2.5, "count": 4, "due": "2026-12-31", "tags": ["Red"],
        "who": ["dana"], "trip": "2026-12-24", "trip__end": "2026-12-27",
    });
    let (full, bare) = (table.add(full).await, table.add(Value::Null).await);
    for (formula, gives, empty) in [
        ("{Price} * {Count}", json!(10), Value::Null),
        ("Price * Count + 1", json!(11), json!(1)),
        ("2 + 3 * 2 ^ 2 ^ 0 - -1", json!(9), json!(9)),
        ("7 % 3 & \"/\" & 10 / 4", json!("1/2.5"), json!("1/2.5")),
        (
            "0.1 + 0.2 = 0.3 or round(0.1 + 0.2, 2) = 0.3",
            json!(true),
            json!(true),
        ),
        (
            "{Count} / 0",
            json!({ "error": "divides by 0" }),
            Value::Null,
        ),
        (
            "default({Count} / 0, \"none\")",
            json!("none"),
            json!("none"),
        ),
        (
            "if({Count} > 3, \"many\", {Count} > 0, \"some\", \"none\")",
            json!("many"),
            json!("none"),
        ),
        (
            "not empty({Price}) and {Count} >= 4",
            json!(true),
            json!(false),
        ),
        ("{Due} - today()", json!(7), Value::Null),
        ("{Due} + 1", json!("2027-01-01"), Value::Null),
        (
            "add({Due}, 2, \"months\")",
            json!("2027-02-28"),
            Value::Null,
        ),
        ("3 + {Due} - 1", json!("2027-01-02"), Value::Null),
        ("{Due} + \"!\"", json!("2026-12-31!"), json!("!")),
        ("between(today(), {Due}, \"weeks\")", json!(1), Value::Null),
        ("{Due} < today()", json!(false), json!(false)),
        ("{Trip.end} - {Trip}", json!(3), Value::Null),
        (
            "format({Due}, \"DDD D MMM YYYY\")",
            json!("Thu 31 Dec 2026"),
            Value::Null,
        ),
        (
            "start({Due}, \"month\") & \" \" & weekday({Due})",
            json!("2026-12-01 4"),
            json!(" "),
        ),
        ("has({Tags}, \"red\")", json!(true), json!(false)),
        (
            "upper(left({Title}, 3)) & length({Title})",
            json!("ANN12"),
            json!("0"),
        ),
        (
            "replace({Title}, \"\"\"\", \"\")",
            json!("Ann’s trip"),
            Value::Null,
        ),
        ("max({Price}, {Count}, 3)", json!(4), json!(3)),
        ("average({Price}, {Count})", json!(3.25), Value::Null),
        (
            "join(\" & \", {Who}, {Tags})",
            json!("Dana & Red"),
            Value::Null,
        ),
        ("number(\"1,234.5\") + 1", json!(1235.5), json!(1235.5)),
    ] {
        table
            .on("change_field", "f", json!({ "formula": formula }))
            .await;
        assert_eq!(table.cell(&full, "F").await, gives, "{formula}");
        let found = table.cell(&bare, "F").await;
        let found = found
            .as_str()
            .map(str::trim_end)
            .map_or(found.clone(), Value::from);
        let empty = empty
            .as_str()
            .map(str::trim_end)
            .map_or(empty.clone(), Value::from);
        assert_eq!(found, empty, "{formula} on an empty row");
    }
}

#[tokio::test]
async fn results_follow_what_they_depend_on() {
    let table = Table::with(&[
        json!({ "name": "Hours", "type": "number" }),
        json!({ "name": "Rate", "type": "number", "default": 10 }),
        json!({ "name": "Cost", "type": "formula", "formula": "{Hours} * {Rate}", "show": "money", "currency": "EUR" }),
        json!({ "name": "Below", "type": "rollup", "over": "subtasks", "how": "sum", "what": "Cost" }),
        json!({ "name": "Done", "type": "checkbox" }),
        json!({ "name": "Share", "type": "rollup", "over": "subtasks", "how": "done" }),
        json!({ "name": "Needs", "type": "relation", "many": true, "back_name": "Needed by" }),
        json!({ "name": "Longest", "type": "rollup", "over": "Needs", "how": "highest", "what": "Below" }),
    ])
    .await;
    let top = table.add(json!({ "title": "Top" })).await;
    let one = table
        .add(json!({ "title": "One", "hours": 2, "parent": top }))
        .await;
    table
        .add(json!({ "title": "Two", "hours": 3, "parent": top }))
        .await;
    let user = table.add(json!({ "title": "User", "needs": [top] })).await;
    assert_eq!(table.cell(&top, "Below").await, 50);
    assert_eq!(table.cell(&user, "Longest").await, 50);
    table
        .on("set", &one, json!({ "hours": 4, "done": true }))
        .await;
    assert_eq!(table.cell(&user, "Longest").await, 70);
    assert_eq!(table.cell(&top, "Share").await, 0.5);
    table.act("archive", json!({ "rows": [one] })).await;
    assert_eq!(table.cell(&top, "Below").await, 30);
    // Sorted and filtered by it, and as people read it.
    let input = json!({
        "sort": [{ "field": "below", "down": true }], "as_text": true, "fields": ["title", "cost", "below"],
        "filter": { "field": "Longest", "is": "empty" },
    });
    let looked = table.look(input).await;
    assert_eq!(
        looked["rows"][0]["values"],
        json!({ "title": "Top", "below": "30" })
    );
    assert_eq!(
        looked["rows"][1]["values"],
        json!({ "title": "Two", "cost": "30 EUR", "below": "0" })
    );

    // Everybody who asks for rows gets the results, and nobody can write them.
    let shown = table.rig.shown("lee", &Query::of("row", 10)).await.unwrap();
    let found = shown.iter().find(|r| r.id == user).unwrap();
    assert_eq!(found.fields["longest"], 30);
    let patch = Record::new("row", &user).with("longest", 1);
    assert!(table.rig.from_device(Change::Patch(patch)).await.is_err());
    // Nothing of it is stored.
    assert_eq!(table.row(&user).fields.get("longest"), None);
}

/// Projects in one table and their tasks in another. The test kit gives every
/// node the ID `node1`, so that is the projects, and the tasks are `tasks`.
async fn two_tables() -> (Table, Table) {
    let (projects, tasks) = (Table::new("empty").await, Table::new("tasks").await);
    tasks
        .act("add_field", json!({ "name": "Hours", "type": "number" }))
        .await;
    // From a device, because the action would take `node1` for this very table.
    let field = Record::new("field", "project")
        .with("name", "Project")
        .with("type", "relation")
        .with("to", "node:node1")
        .with("pos", "z");
    tasks.rig.from_device(Change::Put(field)).await.unwrap();
    projects
        .act(
            "add_field",
            json!({ "name": "Budget", "type": "money", "currency": "EUR" }),
        )
        .await;
    projects.rig.next_to("tasks", &tasks.rig);
    tasks.rig.next_to("node1", &projects.rig);
    (projects, tasks)
}

#[tokio::test]
async fn relations_between_two_tables() {
    let (projects, tasks) = two_tables().await;
    let site = projects
        .add(json!({ "title": "Website", "budget": 500 }))
        .await;
    let empty = projects.add(json!({ "title": "Nothing" })).await;
    let to = format!("node:node1#row/{site}");
    for (title, hours, status) in [("Design", 3, "Done"), ("Build", 5, "To do")] {
        tasks
            .add(json!({ "title": title, "hours": hours, "status": status, "project": [to] }))
            .await;
    }
    let other = tasks
        .try_act("add", json!({ "project": ["node:elsewhere#row/1"] }))
        .await;
    assert!(
        other
            .unwrap_err()
            .to_string()
            .contains("is not a row of the other table")
    );

    // What it leads to is an ID, which says nothing to whoever reads the history.
    let free = tasks.add(json!({ "title": "Paint" })).await;
    let cells = json!([{ "row": free, "set": { "project": [to] } }]);
    tasks.act("change", json!({ "cells": cells })).await;
    assert_eq!(tasks.last_line(), "changed Project of Paint");
    tasks.act("remove", json!({ "rows": [free] })).await;

    // From the tasks to the project.
    let budget = json!({ "name": "Budget", "type": "rollup", "over": "Project", "how": "sum", "what": "Budget" });
    tasks.act("add_field", budget).await;
    let looked = tasks.look(json!({ "fields": ["Project", "Budget"] })).await;
    assert_eq!(looked["titles"][&to], "Website");
    assert_eq!(looked["rows"][1]["values"]["budget"], 500);

    // And the other way round, where nothing is stored.
    for field in [
        json!({ "name": "Tasks", "type": "relation", "to": "node:tasks", "back": "project" }),
        json!({ "name": "Hours", "type": "rollup", "over": "Tasks", "how": "sum", "what": "Hours" }),
        json!({ "name": "Ready", "type": "rollup", "over": "Tasks", "how": "done" }),
        json!({ "name": "What", "type": "formula", "formula": "join(\" + \", {Tasks})" }),
    ] {
        projects.act("add_field", field).await;
    }
    let wrong =
        json!({ "name": "X", "type": "rollup", "over": "Tasks", "how": "sum", "what": "Hous" });
    let wrong = projects
        .try_act("add_field", wrong)
        .await
        .unwrap_err()
        .to_string();
    assert_eq!(
        wrong,
        "what: in the other table, there is no field called Hous. Did you mean Hours?"
    );
    let looked = projects
        .look(json!({ "sort": [{ "field": "hours", "down": true }] }))
        .await;
    let first = &looked["rows"][0]["values"];
    assert_eq!(
        (&first["hours"], &first["ready"], &first["what"]),
        (&json!(8), &json!(0.5), &json!("Design + Build"))
    );
    assert_eq!(first["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(projects.cell(&empty, "Hours").await, 0);
    let typed = projects
        .try_act(
            "change",
            json!({ "rows": [site], "set": { "Tasks": ["x"] } }),
        )
        .await;
    assert!(
        typed
            .unwrap_err()
            .to_string()
            .contains("cannot be typed in")
    );
    assert_eq!(projects.row(&site).fields.get("hours"), None);

    // A rule cannot carry anything over here, whoever sets it off. Sam can open
    // both tables, and everybody can read what the rule writes in this one.
    let rule = json!({
        "name": "Copy", "when": "changed", "field": "title", "do": [
            { "set": "text", "to": "Hours {Hours}, what {What}, tasks {Tasks}" },
            { "tell": "everyone", "text": "Hours {Hours}, what {What}" },
        ],
    });
    projects.act("add_rule", rule).await;
    projects
        .act(
            "change",
            json!({ "rows": [site], "set": { "title": "Site" } }),
        )
        .await;
    assert_eq!(projects.row(&site).text("text"), "Hours , what , tasks ");
    assert_eq!(projects.rig.told("lee"), ["Hours , what "]);

    // Somebody who cannot open the other table sees that, and no numbers.
    tasks.rig.give("lee", None);
    projects.rig.next_to("tasks", &tasks.rig);
    let input = json!({ "fields": ["Tasks", "Hours"] });
    let looked = projects
        .rig
        .act_as("lee", Level::Read, "look", None, input)
        .await
        .unwrap();
    let closed = json!({ "error": "is in a table you cannot open" });
    assert_eq!(looked["rows"][0]["values"], json!({ "hours": closed }));
    let shown = projects
        .rig
        .shown("lee", &Query::of("row", 10))
        .await
        .unwrap();
    assert!(
        shown
            .iter()
            .all(|r| !r.fields.contains_key("hours") && !r.fields.contains_key("tasks"))
    );
}

#[tokio::test]
async fn today_is_where_you_are() {
    let table = plan().await;
    // Two in the morning on the 25th in Tokyo is still the 24th in UTC.
    table.rig.wait(5 * DAY / 24);
    let filter = json!({ "filter": { "field": "due", "is": "before", "value": "today" } });
    assert_eq!(table.titles(filter.clone()).await, ["Late", "Finished"]);
    let caller = Caller {
        user: Some("sam".into()),
        zone: "Asia/Tokyo".into(),
        level: Level::Read,
        ..Caller::nobody()
    };
    let call = Call {
        action: "look".into(),
        input: filter.as_object().unwrap().clone(),
        ..Call::default()
    };
    let looked = nbk_table::Tables
        .act(&table.rig.cx_for(caller), &call)
        .await
        .unwrap()
        .reply;
    assert_eq!(looked["count"], 3);
    assert_eq!(table.rig.now(), NOON + 5 * DAY / 24);
}
