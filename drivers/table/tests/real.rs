//! Tables on the real tree, with real storage. What the test kit only plays:
//! access between two tables, undo, a restart, and rows as every program gets
//! them.

use nbk_core::{Accounts, Admit, Caller, ConnectionKind, Core, Limits, Op};
use nbk_driver::*;
use nbk_store::Store;
use nbk_table::Tables;
use nbk_tree::{Kinds, Setup, Tree};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Folders, people and files.
struct Basics;

impl Driver for Basics {
    fn manifest(&self) -> Manifest {
        let holds = |id: &str| Kind {
            holds_nodes: true,
            ..Kind::records(id, id)
        };
        Manifest {
            id: "basics".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![holds("folder"), holds("person"), Kind::file("file", "File")],
        }
    }
}

static NOW: AtomicI64 = AtomicI64::new(1_798_113_600_000);

type Trouble = Arc<Mutex<Vec<String>>>;

fn open(folder: &Path, trouble: &Trouble) -> Tree {
    let trouble = trouble.clone();
    let named = |s: &str| s.to_owned();
    Tree::open(Setup {
        storage: Arc::new(Store::open(folder).unwrap()),
        drivers: vec![Arc::new(Basics), Arc::new(Tables)],
        kinds: Kinds {
            top: named("folder"),
            users: named("folder"),
            user: named("person"),
            file: named("file"),
        },
        // It goes on, or "changed" would always be the same moment, and nobody
        // would notice what that does.
        clock: Arc::new(|| NOW.fetch_add(1000, Ordering::SeqCst)),
        patience: Duration::from_secs(120),
        trouble: Arc::new(move |text| trouble.lock().unwrap().push(text.into())),
    })
    .unwrap()
}

/// Uses an invitation, and signs in.
async fn enter(tree: &Tree, code: &str) -> Caller {
    let user = tree
        .accept(code, nbk_core::WayIn::with_codes(vec!["kept".into()]))
        .await
        .unwrap();
    let browser = Admit {
        name: "A browser".into(),
        kind: ConnectionKind::Browser,
        limits: Limits::NONE,
        until: None,
    };
    let (_, key) = tree.admit(&user.id, browser).await.unwrap();
    nbk_core::Caller {
        // They did that a moment ago.
        proved: Some(std::time::Duration::ZERO),
        ..tree.enter(&key, None).await.unwrap()
    }
}

/// A small organization that Dana runs.
struct Stage {
    tree: Tree,
    trouble: Trouble,
}

impl Stage {
    async fn run(&self, who: &Caller, id: &str, input: Value) -> nbk_core::Result<Value> {
        let answer = self.tree.run(who, Op::parse(id, input)?.into()).await?;
        Ok(serde_json::to_value(answer).unwrap())
    }
    async fn ok(&self, who: &Caller, id: &str, input: Value) -> Value {
        let done = self.run(who, id, input.clone()).await;
        done.unwrap_or_else(|e| {
            let trouble = self.trouble.lock().unwrap();
            panic!("{id} {input}: {e} {trouble:?}")
        })
    }
    /// Uses an action, and gives all of the answer.
    async fn act(&self, who: &Caller, at: &str, action: &str, on: &str, input: Value) -> Value {
        let mut call = json!({ "ref": at, "action": action, "input": input });
        if !on.is_empty() {
            call["on"] = on.into();
        }
        self.ok(who, "call", call).await
    }
    async fn table(&self, who: &Caller, name: &str, template: &str) -> String {
        let input = json!({ "template": template });
        let new = json!({ "in": "/", "name": name, "kind": "table", "input": input });
        let made = self.ok(who, "create", new).await;
        made["entry"]["ref"].as_str().unwrap().to_owned()
    }
    /// The rows the way every program gets them.
    async fn rows(&self, who: &Caller, at: &str) -> Vec<Value> {
        let query = json!({ "kind": "row", "sort": [{ "field": "pos" }], "limit": 100 });
        let found = self
            .ok(who, "query", json!({ "ref": at, "query": query }))
            .await;
        let items = found["items"].as_array().unwrap().iter();
        items.map(|row| row["fields"].clone()).collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn on_the_real_tree() {
    let folder = tempfile::tempdir().unwrap();
    let trouble = Trouble::default();
    let tree = open(folder.path(), &trouble);
    let code = tree.found("Tidewater", "Dana").await.unwrap().code;
    let dana = enter(&tree, &code).await;
    let stage = Stage {
        tree,
        trouble: trouble.clone(),
    };
    stage
        .ok(&dana, "add_avatar", json!({ "name": "Lee" }))
        .await;
    let code = stage.ok(&dana, "invite", json!({ "user": "lee" })).await["code"].clone();
    let lee = enter(&stage.tree, code.as_str().unwrap()).await;

    // Two tables that lead to each other.
    let projects = stage.table(&dana, "Projects", "empty").await;
    let tasks = stage.table(&dana, "Tasks", "tasks").await;
    for field in [
        json!({ "name": "Project", "type": "relation", "to": projects }),
        json!({ "name": "Hours", "type": "number" }),
        json!({ "name": "Cost", "type": "formula", "formula": "{Hours} * 80" }),
    ] {
        stage.act(&dana, &tasks, "add_field", "", field).await;
    }
    for field in [
        json!({ "name": "Tasks", "type": "relation", "to": tasks, "back": "project" }),
        json!({ "name": "Cost", "type": "rollup", "over": "Tasks", "how": "sum", "what": "Cost" }),
    ] {
        stage.act(&dana, &projects, "add_field", "", field).await;
    }
    let site = stage
        .act(&dana, &projects, "add", "", json!({ "title": "Website" }))
        .await;
    let site = format!("{projects}#row/{}", site["reply"]["id"].as_str().unwrap());
    let mut ids = Vec::new();
    for (title, hours) in [("Design", 3), ("Build", 5)] {
        let input =
            json!({ "title": title, "hours": hours, "project": [site], "due": "2026-12-26" });
        let made = stage.act(&dana, &tasks, "add", "", input).await;
        ids.push(made["reply"]["id"].as_str().unwrap().to_owned());
    }

    // Results come with the rows, and nobody asked for them by name.
    assert_eq!(stage.rows(&dana, &tasks).await[1]["cost"], 400);
    assert_eq!(stage.rows(&dana, &projects).await[0]["cost"], 640);
    let find = json!({ "shape": "tasks" });
    let found = stage.ok(&dana, "find", find).await;
    let names: Vec<_> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].clone())
        .collect();
    assert_eq!(names, ["Tasks"]);

    // Lee may open the projects and not the tasks.
    let share = json!({ "ref": projects, "user": "lee", "level": "read" });
    stage.ok(&dana, "share", share).await;
    let seen = stage.rows(&lee, &projects).await.remove(0);
    assert_eq!(
        (&seen["title"], &seen["cost"], &seen["tasks"]),
        (&json!("Website"), &Value::Null, &Value::Null)
    );
    let looked = stage.act(&lee, &projects, "look", "", json!({})).await;
    let closed = json!({ "error": "is in a table you cannot open" });
    assert_eq!(looked["reply"]["rows"][0]["values"]["cost"], closed);
    let refused = stage.run(
        &lee,
        "query",
        json!({ "ref": tasks, "query": { "kind": "row", "limit": 9 } }),
    );
    assert!(refused.await.is_err());

    // Many rows in one step, and one step back.
    let set = json!({ "rows": ids, "set": { "status": "Done" } });
    let change = stage.act(&dana, &tasks, "change", "", set).await["change"].clone();
    let done = async || {
        let rows = stage.rows(&dana, &tasks).await;
        rows.iter().map(|r| r["done"].clone()).collect::<Vec<_>>()
    };
    assert_eq!(done().await, [true, true]);
    let undone = stage
        .ok(&dana, "undo", json!({ "changes": [change] }))
        .await;
    assert_eq!(
        (done().await, &undone["skipped"]),
        (vec![json!(false), json!(false)], &json!([]))
    );

    // A device that was offline only knows that the status changed.
    let rev = stage.ok(&dana, "get", json!({ "ref": tasks })).await["inside"].clone();
    let patch = json!({ "patch": { "kind": "row", "id": ids[0], "fields": { "status": "done" } } });
    stage
        .ok(
            &dana,
            "merge",
            json!({ "ref": tasks, "base": rev, "changes": [patch] }),
        )
        .await;
    assert_eq!(done().await, [true, false]);

    // Mail makes a task, and knows only the fields of the shape.
    let described = stage.ok(&dana, "describe", json!({ "ref": tasks })).await;
    let shapes = described["kind"]["provides"].as_array().unwrap();
    let shape = shapes.iter().find(|p| p["shape"] == "tasks").unwrap();
    let own = |name: &str| shape["fields"][name].as_str().unwrap().to_owned();
    let mut fields = Fields::new();
    fields.insert(own("title"), "Answer Noor".into());
    fields.insert(own("done"), false.into());
    fields.insert(own("due"), "2026-12-28".into());
    let put = json!({ "put": { "kind": shape["record"], "id": "mail1", "fields": fields } });
    let new = json!({ "ref": tasks, "base": rev, "changes": [put] });
    stage.ok(&dana, "merge", new).await;
    let last = stage.rows(&dana, &tasks).await.pop().unwrap();
    assert_eq!(
        (&last["title"], &last["status"]),
        (&json!("Answer Noor"), &json!("to_do"))
    );

    // A new type, and everything again after a restart.
    let retyped = stage
        .act(
            &dana,
            &tasks,
            "change_type",
            "hours",
            json!({ "type": "text" }),
        )
        .await;
    assert_eq!(retyped["reply"]["kept"], 2);
    let before = (
        stage.rows(&dana, &tasks).await,
        stage.rows(&dana, &projects).await,
    );
    drop(stage);
    let stage = Stage {
        tree: open(folder.path(), &trouble),
        trouble: trouble.clone(),
    };
    let after = (
        stage.rows(&dana, &tasks).await,
        stage.rows(&dana, &projects).await,
    );
    assert_eq!(after, before);
    let file = json!({ "ref": format!("{tasks}/Table.csv") });
    let file = stage.ok(&dana, "read", file).await;
    let text = file["text"].as_str().unwrap();
    assert!(
        text.contains("Build,To do,,2026-12-26,,,,,Website,5,"),
        "{text}"
    );
    assert!(
        trouble.lock().unwrap().is_empty(),
        "{:?}",
        trouble.lock().unwrap()
    );
}

/// Command+Z three times, in one row. Every change also writes when the row was
/// changed, and only the last one could be undone because of that.
#[tokio::test(flavor = "multi_thread")]
async fn three_cells_are_undone_one_after_the_other() {
    let folder = tempfile::tempdir().unwrap();
    let trouble = Trouble::default();
    let tree = open(folder.path(), &trouble);
    let code = tree.found("Tidewater", "Dana").await.unwrap().code;
    let dana = enter(&tree, &code).await;
    let stage = Stage { tree, trouble };
    stage
        .ok(&dana, "add_avatar", json!({ "name": "Lee" }))
        .await;
    let code = stage.ok(&dana, "invite", json!({ "user": "lee" })).await["code"].clone();
    let lee = enter(&stage.tree, code.as_str().unwrap()).await;
    let tasks = stage.table(&dana, "Tasks", "tasks").await;
    let share = json!({ "ref": tasks, "user": "lee", "level": "write" });
    stage.ok(&dana, "share", share).await;

    let input = json!({ "title": "Paint", "priority": "Low" });
    let row = stage.act(&dana, &tasks, "add", "", input).await["reply"]["id"].clone();
    let set = async |who: &Caller, values: Value| {
        let cells = json!({ "cells": [{ "row": row, "set": values }] });
        stage.act(who, &tasks, "change", "", cells).await["change"].clone()
    };
    let priority = set(&dana, json!({ "priority": "High" })).await;
    let due = set(&dana, json!({ "due": "2026-12-28" })).await;
    set(&lee, json!({ "title": "Paint the hull" })).await;
    let status = set(&dana, json!({ "status": "Done" })).await;
    for change in [status, due, priority] {
        let undone = stage
            .ok(&dana, "undo", json!({ "changes": [change] }))
            .await;
        assert_eq!(undone["skipped"], json!([]), "{undone:#}");
    }
    let now = stage.rows(&dana, &tasks).await.remove(0);
    assert_eq!(
        [
            &now["title"],
            &now["priority"],
            &now["due"],
            &now["status"],
            &now["done"]
        ],
        [
            &json!("Paint the hull"),
            &json!("low"),
            &Value::Null,
            &json!("to_do"),
            &json!(false)
        ]
    );
}
