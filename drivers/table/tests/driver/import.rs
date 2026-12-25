//! CSV in and out, and pasting.

use crate::Table;
use nbk_driver::*;

const PLAN: &str = "Task,Status,Owner,Deadline,Budget,Share,Done?,Mail,Site,Area,Notes\r\n\
    Design,In progress,Dana,24/12/2026,\"€1.250,50\",25%,no,a@example.com,example.com/a,Web,\"Two\nlines, here\"\r\n\
    Build,To do,Lee,5/1/2027,\"€80,00\",50%,yes,b@example.com,https://example.com/b,Web,\r\n\
    Ship,Done,Nobody,,\"€0,00\",100%,no,,,App,=SUM(A1)\r\n\
    Tell,Done,Dana,1/2/2027,\"€3,10\",5%,no,,,Web,x\r\n\
    Rest,To do,Dana,2/2/2027,\"€3,10\",5%,no,,,App,x\r\n\
    More,To do,Dana,2/2/2027,\"€3,10\",5%,no,,,App,x\r\n";

#[tokio::test]
async fn a_file_is_shown_before_it_comes_in() {
    let table = Table::new("empty").await;
    let read = table
        .rig
        .act(Level::Read, "read_csv", None, json!({ "text": PLAN }))
        .await
        .unwrap();
    let columns = read["columns"].as_array().unwrap();
    let types: Vec<_> = columns
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "text",
            "status",
            "text",
            "date",
            "money",
            "percent",
            "checkbox",
            "email",
            "web",
            "one_of",
            "long_text",
        ]
    );
    assert_eq!(
        (&columns[0]["field"], &read["rows"]),
        (&json!("title"), &json!(6))
    );
    assert_eq!(
        (&columns[4]["currency"], &columns[4]["comma"]),
        (&json!("EUR"), &json!(true))
    );
    assert_eq!(table.rig.records("field").len(), 1);

    let done = table.act("import_csv", json!({ "text": PLAN })).await;
    assert_eq!(
        (&done["added"], &done["refused_count"]),
        (&json!(6), &json!(0))
    );
    assert_eq!(table.last_line(), "imported 6 rows");
    let rows = table.look(Value::Null).await["rows"].clone();
    let first = &rows[0]["values"];
    assert_eq!(first["title"], "Design");
    assert_eq!(
        (&first["deadline"], &first["budget"]),
        (&json!("2026-12-24"), &json!(1250.5))
    );
    assert_eq!(
        (&first["share"], &first["notes"]),
        (&json!(0.25), &json!("Two\nlines, here"))
    );
    assert_eq!(
        (&rows[1]["values"]["deadline"], &rows[2]["done"]),
        (&json!("2027-01-05"), &json!(true))
    );
    let options = table.field("status").fields["options"].clone();
    assert_eq!(
        (&options[0]["name"], &options[0]["group"]),
        (&json!("In progress"), &json!("doing"))
    );
    // One step back and nothing of it is left.
    table.undo();
    assert_eq!(
        (
            table.rig.records("row").len(),
            table.rig.records("field").len()
        ),
        (0, 1)
    );
}

#[tokio::test]
async fn what_was_guessed_can_be_changed() {
    let table = Table::new("tasks").await;
    let mut columns = table.act("read_csv", json!({ "text": PLAN })).await["columns"].clone();
    // The table has a status already, and that is where it goes.
    assert_eq!(columns[1]["field"], "status");
    columns[2] = json!({ "field": "who" });
    columns[3] = json!({ "field": "due" });
    for n in 4..11 {
        columns[n] = json!({ "skip": true });
    }
    let done = table
        .act("import_csv", json!({ "text": PLAN, "columns": columns }))
        .await;
    assert_eq!(done["refused_count"], 1);
    assert_eq!(done["refused"][0]["why"], "there is nobody called Nobody");
    let rows = table.rig.records("row");
    let build = rows.iter().find(|r| r.text("title") == "Build").unwrap();
    assert_eq!(
        (build.texts("who"), build.text("status")),
        (vec!["lee"], "to_do")
    );
    let twice = json!({ "text": "a,b\n1,2", "columns": [{ "field": "due" }, { "field": "due" }] });
    assert!(table.try_act("import_csv", twice).await.is_err());
}

#[tokio::test]
async fn months_first_and_numbers_that_are_names() {
    let table = Table::new("empty").await;
    let text =
        "Item;When;Code;Phone\nA;12/24/2026;007;+49 30 123456\nB;1/2/2026;012;+1 555 0100 200\n";
    let read = table.act("read_csv", json!({ "text": text })).await;
    let types: Vec<_> = read["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["text", "date", "text", "phone"]);
    table.act("import_csv", json!({ "text": text })).await;
    let mut days: Vec<_> = table
        .rig
        .records("row")
        .iter()
        .map(|r| r.text("when").to_owned())
        .collect();
    days.sort();
    assert_eq!(days, ["2026-01-02", "2026-12-24"]);
}

#[tokio::test]
async fn a_block_from_a_spreadsheet() {
    let table = Table::new("tasks").await;
    let a = table.add(json!({ "title": "A" })).await;
    let b = table.add(json!({ "title": "B" })).await;
    let block = "Doing\tHigh\t24.12.2026\nDone\tSuper high\tsomeday\nTo do\tLow\t\n";
    let input = json!({ "text": block, "fields": ["status", "priority", "due"], "rows": [a, b] });
    let done = table.act("paste", input).await;
    assert_eq!(
        (&done["changed"], &done["refused_count"]),
        (&json!(8), &json!(1))
    );
    assert_eq!(done["refused"][0]["why"], "someday is not a date");
    let row = table.row(&a);
    assert_eq!(
        (row.text("status"), row.text("priority"), row.text("due")),
        ("doing", "high", "2026-12-24")
    );
    // A choice nobody had yet is made, and the third line is a new row.
    assert_eq!(table.row(&b).text("priority"), "super_high");
    let new = table.row(done["added"][0].as_str().unwrap());
    assert_eq!((new.text("status"), new.text("priority")), ("to_do", "low"));
    // One cell fills everything that is selected.
    let fill = json!({ "text": "Low", "fields": ["priority"], "rows": [a, b], "fill": true });
    table.act("paste", fill).await;
    assert_eq!(
        (
            table.row(&a).text("priority"),
            table.row(&b).text("priority")
        ),
        ("low", "low")
    );
}

#[tokio::test]
async fn every_view_is_a_file() {
    let table = Table::new("tasks").await;
    table
        .act(
            "add_field",
            json!({ "name": "Cost", "type": "money", "currency": "EUR" }),
        )
        .await;
    table.act("add_field", json!({ "name": "Twice", "type": "formula", "formula": "{Cost} * 2", "show": "money", "currency": "EUR" })).await;
    let first = table
        .add(json!({ "title": "=1+1", "who": ["dana"], "cost": 2.5, "due": "2026-12-24" }))
        .await;
    table
        .add(json!({ "title": "Say \"hi\", all", "status": "Done", "blocks": [first] }))
        .await;
    let gone = table.add(json!({ "title": "Gone" })).await;
    table.act("archive", json!({ "rows": [gone] })).await;
    let text = table.file("Table.csv").await.unwrap();
    let lines: Vec<_> = text.trim_start_matches('\u{feff}').lines().collect();
    assert_eq!(
        lines,
        [
            "Title,Status,Who,Due,Priority,Blocked by,Blocks,Links,Cost,Twice",
            "'=1+1,To do,Dana,2026-12-24,,\"Say \"\"hi\"\", all\",,,2.50 EUR,5 EUR",
            "\"Say \"\"hi\"\", all\",Done,,,,,'=1+1,,,",
        ]
    );
    assert_eq!(
        table.file("everything.csv").await.unwrap().lines().count(),
        4
    );
    assert!(table.file("Nothing.csv").await.is_err());

    // It comes back the way it was.
    let again = Table::new("tasks").await;
    again
        .act(
            "add_field",
            json!({ "name": "Cost", "type": "money", "currency": "EUR" }),
        )
        .await;
    let done = again.act("import_csv", json!({ "text": text })).await;
    let row = again
        .rig
        .records("row")
        .into_iter()
        .find(|r| r.text("title") == "=1+1")
        .unwrap();
    assert_eq!(
        (
            row.fields["cost"].clone(),
            row.text("due"),
            row.texts("who")
        ),
        (json!(2.5), "2026-12-24", vec!["dana"])
    );
    assert_eq!(done["added"], 2);
}

#[tokio::test]
async fn files_that_make_no_sense() {
    let table = Table::new("empty").await;
    for text in ["", "\n\n", "\"", ",,,\n,,,", "a\0b,c\n1", "{x},{x}\n1,2"] {
        for action in ["read_csv", "import_csv"] {
            let _ = table.try_act(action, json!({ "text": text })).await;
        }
    }
    // Half of a file, cut anywhere.
    for cut in (0..PLAN.len())
        .filter(|cut| PLAN.is_char_boundary(*cut))
        .step_by(37)
    {
        let _ = table
            .try_act("read_csv", json!({ "text": PLAN[..cut] }))
            .await;
    }
    let old = table
        .rig
        .cx("sam", Level::Write)
        .put_blob("import", b"Name\nM\xfcller".into())
        .await
        .unwrap();
    table.act("import_csv", json!({ "file": old.id })).await;
    assert!(
        table
            .titles(Value::Null)
            .await
            .contains(&"Müller".to_owned())
    );
}
