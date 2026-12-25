//! The two example drivers fit, and nothing in the core knows their names.

use super::dump::everything;
use super::kinds::{by, create, page};
use crate::types::*;
use crate::{Storage, Store};
use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_example_calendar::Calendars;
use nbk_example_note::Notes;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

const HOUR: i64 = 3_600_000;
const MONDAY: i64 = 1_798_416_000_000;

fn kind(driver: &dyn Driver) -> Arc<Kind> {
    Arc::new(driver.manifest().kinds.remove(0))
}

#[tokio::test]
async fn a_calendar_fits() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(folder.path()).unwrap();
    let kind = kind(&Calendars);
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("launch", Some("top"), kind.clone(), by(2, "")))
        .unwrap();

    // What the driver returns is saved the way it is.
    let rig = Rig::create(Arc::new(Calendars), &kind.id, Value::Null)
        .await
        .unwrap();
    let cx = rig.cx("sam", Level::Write);
    let act = async |action: &str, on: Option<Record>, input: Value| {
        let input = input.as_object().cloned().unwrap_or_default();
        let action = action.to_owned();
        let outcome = Calendars
            .act(
                &cx,
                &Call {
                    action,
                    on,
                    input,
                    at: None,
                },
            )
            .await
            .unwrap();
        let save = Save {
            node: "launch".into(),
            kind: kind.clone(),
            by: by(3, ""),
            base: Base::Whole(store.entry("launch").unwrap().inside.unwrap()),
            runner: None,
            woken: None,
            outcome,
            blobs: vec![],
            tell: vec![],
            only_for: None,
            undo: Undo::Automatic,
            needs: None,
        };
        store.save(save).unwrap().reply
    };
    let mut ids = Vec::new();
    for day in 0..14 {
        let start = MONDAY + day * 24 * HOUR;
        let event = json!({ "title": format!("Day {day}"), "start": start, "end": start + HOUR });
        ids.push(
            act("add", None, event).await["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let second = store.record("launch", "event", &ids[1]).unwrap().it;
    act("move", second, json!({ "start": MONDAY + 2 * HOUR })).await;
    let third = store.record("launch", "event", &ids[2]).unwrap().it;
    act("remove", third, Value::Null).await;

    let week = Query::of("event", 100)
        .only("start", Is::AtLeast, MONDAY)
        .only("start", Is::Below, MONDAY + 7 * 24 * HOUR)
        .up("start");
    let seen = store.records("launch", &week).unwrap();
    let titles: Vec<_> = seen.it.iter().map(|e| e.text("title")).collect();
    assert_eq!(
        titles,
        ["Day 0", "Day 1", "Day 3", "Day 4", "Day 5", "Day 6"]
    );
    assert_eq!(seen.it[1].number("end"), Some(MONDAY + 3 * HOUR));
    let runner = store.memo("launch", "remind").unwrap();
    assert_eq!(runner, Value::Null);
    let lines = everything(folder.path()).join("\n");
    assert!(lines.contains("moved {title} to {start}"), "{lines}");
}

#[tokio::test]
async fn a_note_fits() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(folder.path()).unwrap();
    let kind = kind(&Notes);
    store
        .create(create("top", None, page(), by(1, "")))
        .unwrap();
    store
        .create(create("shopping", Some("top"), kind.clone(), by(2, "")))
        .unwrap();

    let rig = Rig::create(Arc::new(Notes), &kind.id, Value::Null)
        .await
        .unwrap();
    for line in ["Buy milk", "Call Lee"] {
        let input = json!({ "line": line });
        let before = store.contents("shopping").unwrap();
        rig.act(Level::Write, "append", None, input.clone())
            .await
            .unwrap();
        let bytes = rig
            .cx("sam", Level::Read)
            .contents()
            .await
            .unwrap()
            .unwrap();
        let held = store.put_blob("text", &mut &bytes[..]).unwrap();
        let said = Activity::new("appended", input.as_object().cloned().unwrap());
        let save = Save {
            node: "shopping".into(),
            kind: kind.clone(),
            by: by(3, ""),
            base: Base::Whole(before.rev),
            runner: None,
            woken: None,
            outcome: Outcome {
                changes: vec![Change::Contents(held.blob().clone())],
                activity: vec![said],
                ..Outcome::default()
            },
            blobs: vec![held],
            tell: vec![],
            only_for: None,
            undo: Undo::Automatic,
            needs: None,
        };
        store.save(save).unwrap();
    }
    let mut texts = Vec::new();
    for version in store.versions("shopping").unwrap() {
        let mut text = String::new();
        store
            .read_blob(&version.blob.id)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        texts.push(text);
    }
    assert_eq!(texts, ["Buy milk\nCall Lee\n", "Buy milk\n"]);
    let text = store.usage("shopping").unwrap()["text"];
    assert_eq!(text, Usage { now: 18, old: 9 });
}

#[test]
fn nothing_in_the_core_names_a_kind() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let on_disk = std::fs::read_dir(crates.parent().unwrap().join("drivers")).unwrap();
    let mut names: Vec<_> = on_disk
        .filter_map(|e| e.unwrap().file_name().into_string().ok())
        // Users are the core's own. It keeps the accounts, because access needs
        // them, and that driver only shows them.
        .filter(|name| name != "users")
        .flat_map(|name| [name.replace("example-", ""), name])
        // Accounts and files are the core's own as well.
        .filter(|name| name != "users" && name != "files")
        .collect();
    assert!(names.contains(&"calendar".to_owned()), "{names:?}");
    let examples: [&dyn Driver; 2] = [&Calendars, &Notes];
    for kind in examples.iter().flat_map(|d| d.manifest().kinds) {
        names.push(kind.id);
        names.extend(kind.records.into_iter().map(|r| r.id));
    }

    let mut looked_at = 0;
    // `nbk-core` has a test like this for itself and for the tree.
    let ours = ["nbk-store", "nbk-driver"];
    let mut folders: Vec<_> = ours.iter().map(|c| crates.join(c)).collect();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            // Tests play with kinds.
            if path.is_dir() && !path.ends_with("tests") {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                looked_at += 1;
                let text = std::fs::read_to_string(&path).unwrap();
                for line in text.lines().filter(|l| !l.trim_start().starts_with("//")) {
                    for name in &names {
                        let named = [format!("\"{name}\""), format!("'{name}'")];
                        let found = named.iter().any(|n| line.contains(n))
                            || line.contains("nbk_example")
                            || line.contains("example_");
                        assert!(!found, "{} names {name}: {line}", path.display());
                    }
                }
            }
        }
    }
    assert!(looked_at > 20, "looked at only {looked_at} files");
}
