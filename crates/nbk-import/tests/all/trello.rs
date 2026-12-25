//! A board of Trello.

use crate::stage::Stage;
use nbk_core::ImportState;
use nbk_demo::exports;
use nbk_driver::{Value, json};
use std::collections::BTreeSet;

const TABLE: &str = "/shared/Spring boat show";

/// The rows as people see them, by title.
async fn rows(stage: &Stage) -> Vec<Value> {
    let look = json!({ "ref": TABLE, "action": "look", "input": { "limit": 1000, "as_text": true, "archived": true, "fields": ["Title", "Status", "Labels", "Members", "Due", "Cost", "Size", "Archived"] } });
    let reply = stage.ok(&stage.dana, "call", look).await["reply"].clone();
    reply["rows"].as_array().unwrap().clone()
}

pub async fn a_board_becomes_a_table() {
    let stage = Stage::new().await;
    let file = stage
        .put(&stage.dana, "/shared", exports::TRELLO, exports::trello())
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    assert_eq!(seen.state, ImportState::Ready, "{seen:?}");
    assert_eq!(
        (seen.service.as_str(), seen.name.as_str()),
        ("Trello", "Spring boat show")
    );
    let holds: Vec<_> = seen
        .holds
        .iter()
        .map(|one| (one.what.as_str(), one.count))
        .collect();
    let expected = [
        ("lists", 4),
        ("cards", 8),
        ("checklists", 1),
        ("comments", 3),
        ("people", 4),
        ("files", 1),
    ];
    assert_eq!(holds, expected);
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (11, 11));

    let rows = stage.records(&stage.dana, TABLE, "row", "pos").await;
    let titles: Vec<_> = rows
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles[..3],
        [
            "Paint over the year on the banner",
            "Hotel for two nights",
            "Leaflet"
        ]
    );
    assert_eq!(rows.len(), 8);
    let archived = rows.iter().filter(|row| row["archived"] == true).count();
    assert_eq!(archived, 2, "the choir and everything from last year");

    let fields = stage.records(&stage.dana, TABLE, "field", "pos").await;
    let named = |name: &str| {
        fields
            .iter()
            .find(|field| field["name"] == name)
            .unwrap()
            .clone()
    };
    let choice = |field: &Value, id: &Value| {
        let all = field["options"].as_array().unwrap();
        all.iter().find(|one| one["id"] == *id).unwrap()["name"].clone()
    };
    let leaflet = &rows[2];
    assert_eq!(choice(&named("Status"), &leaflet["status"]), "Doing");
    let labels = named("Labels");
    let mine = |field: &Value| -> Vec<Value> {
        let id = field["id"].as_str().unwrap();
        leaflet[id]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| choice(field, one))
            .collect()
    };
    assert_eq!(mine(&labels), ["Green", "Print"]);
    // Names, and nobody's account.
    assert_eq!(mine(&named("Members")), ["Ama Mensah", "Dana Holt"]);
    assert!(fields.iter().all(|field| field["type"] != "person"));
    let due = named("Due");
    assert_eq!(leaflet[due["id"].as_str().unwrap()], 1_742_374_800_000_i64);
    let cost = named("Cost");
    assert_eq!(leaflet[cost["id"].as_str().unwrap()], 140);

    let text = leaflet["text"].as_str().unwrap();
    let prices = rows[3]["id"].as_str().unwrap();
    let node = &done.made[0].r#ref;
    assert!(
        text.contains(&format!("[Prices]({node}#row/{prices})")),
        "{text}"
    );
    assert!(
        text.contains("- [x] Prices checked\n- [ ] Second pair of eyes"),
        "{text}"
    );
    assert!(
        text.contains("[leaflet-v3.pdf](<https://trello.example.org/1/leaflet-v3.pdf>)"),
        "{text}"
    );

    let on = json!({ "ref": format!("{node}#row/{}", leaflet["id"].as_str().unwrap()) });
    let talk = stage.ok(&stage.dana, "comments", on).await;
    let said: Vec<_> = talk["items"][0]["remarks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["text"].as_str().unwrap())
        .collect();
    let expected = [
        "**Dana Holt** in Trello, 17 March 2025:\n\nIs **2,150** with or without oars?",
        "**Ama Mensah** in Trello, 18 March 2025:\n\nPrinter needs it by tomorrow noon.",
    ];
    assert_eq!(said, expected);

    let views = stage.records(&stage.dana, TABLE, "view", "pos").await;
    let views: Vec<_> = views
        .iter()
        .map(|view| view["name"].as_str().unwrap())
        .collect();
    assert_eq!(views, ["Board", "Table", "Calendar"]);
}

pub async fn it_goes_on_and_makes_nothing_twice() {
    let mut stage = Stage::new().await;
    let member = json!({ "id": "m", "fullName": "Kim Park" });
    let cards: Vec<_> = (0..450)
        .map(|n| json!({ "id": format!("c{n}"), "name": format!("card {n}"), "idList": "l", "pos": n }))
        .collect();
    let comments: Vec<_> = (0..100)
        .rev()
        .map(|n| {
            let data = json!({ "text": format!("words {n}"), "card": { "id": format!("c{}", n / 2) } });
            json!({ "type": "commentCard", "date": format!("2025-01-01T10:{:02}:00.000Z", n % 60), "data": data, "memberCreator": member })
        })
        .collect();
    let board = json!({ "id": "b", "name": "Spring boat show", "lists": [{ "id": "l", "name": "All", "pos": 1 }], "cards": cards, "actions": comments });
    let file = stage
        .put(
            &stage.dana,
            "/shared",
            "board.json",
            board.to_string().into_bytes(),
        )
        .await;
    let seen = stage.look(&stage.dana, &file).await;
    assert_eq!(seen.total, 550);
    let id = json!({ "id": seen.id });
    stage
        .ok(
            &stage.dana,
            "run_import",
            json!({ "id": seen.id, "to": "/shared" }),
        )
        .await;
    // Once among the rows and once among the comments.
    for more_than in [0, 460] {
        loop {
            let now = stage.import(&stage.dana, &seen.id).await;
            if now.done > more_than {
                break;
            }
            assert_eq!(now.state, ImportState::Running, "{:?}", now.why);
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        stage = stage.again().await;
        stage.ok(&stage.dana, "run_import", id.clone()).await;
    }
    let done = stage.wait(&stage.dana, &seen.id).await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    assert_eq!((done.done, done.total), (550, 550));
    let rows = stage.records(&stage.dana, TABLE, "row", "pos").await;
    let titles: Vec<_> = rows
        .iter()
        .map(|row| row["title"].as_str().unwrap().to_owned())
        .collect();
    let expected: Vec<_> = (0..450).map(|n| format!("card {n}")).collect();
    assert_eq!(titles, expected);
    let mut said = 0;
    let mut after = Value::Null;
    loop {
        let ask = json!({ "ref": TABLE, "after": after, "limit": 100 });
        let page = stage.ok(&stage.dana, "comments", ask).await;
        for talk in page["items"].as_array().unwrap() {
            said += talk["remarks"].as_array().unwrap().len();
        }
        after = page["next"].clone();
        if after.is_null() {
            break;
        }
    }
    assert_eq!(said, 100);
    let views = stage.records(&stage.dana, TABLE, "view", "pos").await;
    assert_eq!(views.len(), 2);
    assert_eq!(views[0]["name"], "Board");
    let ids: BTreeSet<_> = rows.iter().map(|row| row["id"].to_string()).collect();
    assert_eq!(ids.len(), rows.len());
}

/// A board can be made to say anything. It cannot call anybody here.
pub async fn words_from_outside_call_nobody() {
    let stage = Stage::new().await;
    let sam = stage.person("Sam").await;
    stage.share("/shared", "sam", "write").await;
    let hostile =
        "[@Sam](node:sam) @node:sam [x](node&colon;sam) <node:sam> <script>alert(1)</script>";
    let hostile = hostile.replace("sam", sam.user.as_str());
    let board = json!({
        "id": "b", "name": "Spring boat show", "desc": hostile, "lists": [{ "id": "l", "name": hostile }],
        "labels": [{ "id": "g", "name": hostile, "color": "é" }],
        "members": [{ "id": "m", "fullName": hostile }],
        "customFields": [{ "id": "f", "name": "Title", "type": "text" }, { "id": "s", "name": "Status", "type": "text" }],
        "cards": [{ "id": "c", "name": hostile, "desc": hostile, "idList": "l", "idLabels": ["g"], "idMembers": ["m"],
            "customFieldItems": [{ "idCustomField": "f", "value": { "text": hostile } }, { "idCustomField": "s", "value": { "text": "own" } }] }],
        "checklists": [{ "idCard": "c", "name": hostile, "checkItems": [{ "name": hostile, "state": "complete" }] }],
        "actions": [{ "type": "commentCard", "date": "2025-01-01T10:00:00.000Z", "data": { "text": hostile, "card": { "id": "c" } }, "memberCreator": { "id": "m", "fullName": hostile } }],
    });
    let file = stage
        .put(
            &stage.dana,
            "/shared",
            "board.json",
            board.to_string().into_bytes(),
        )
        .await;
    stage.ok(&sam, "see_notices", json!({})).await;
    let seen = stage.look(&stage.dana, &file).await;
    let done = stage
        .bring(&stage.dana, &seen.id, "/shared", json!({}))
        .await;
    assert_eq!((done.state, done.why.as_deref()), (ImportState::Done, None));
    let told = stage.ok(&sam, "notices", json!({ "unseen": true })).await;
    assert_eq!(told["items"], json!([]));
    let pointer = format!("node:{}", sam.user);
    let row = rows(&stage).await[0].to_string();
    assert!(!row.contains(&pointer), "{row}");
    let talk = stage
        .ok(&stage.dana, "comments", json!({ "ref": TABLE }))
        .await["items"]
        .to_string();
    assert!(
        talk.contains("alert(1)") && !talk.contains(&format!("](node:{}", sam.user)),
        "{talk}"
    );
    let fields = stage.records(&stage.dana, TABLE, "field", "pos").await;
    let names: Vec<_> = fields
        .iter()
        .map(|field| field["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"Title 2") && names.contains(&"Status 2"),
        "{names:?}"
    );
}
