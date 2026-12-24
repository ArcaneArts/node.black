//! A test that cannot fail is worth nothing. Each driver here is broken in one
//! way, and the kit has to notice.

use nbk_driver::*;
use nbk_driver_test::{Sample, problems};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A list of names, working except for one flaw.
struct List(&'static str);

static CALLS: AtomicU64 = AtomicU64::new(0);

#[async_trait]
impl Driver for List {
    fn manifest(&self) -> Manifest {
        let name = FieldDef::new("name", "Name", Holds::Text).required();
        let field = if self.0 == "provides a missing field" {
            "nope"
        } else {
            "name"
        };
        Manifest {
            id: "list".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                id: "list".into(),
                name: "List".into(),
                backing: Backing::Owned,
                sync: SyncWay::Records,
                extensions: vec!["txt".into()],
                records: vec![RecordDef {
                    id: "item".into(),
                    fields: vec![name.clone()],
                }],
                actions: vec![ActionDef {
                    id: "add".into(),
                    name: "Add".into(),
                    needs: Level::Write,
                    on: None,
                    input: vec![name],
                    undo: Undo::Automatic,
                    can_wait: true,
                }],
                activity: vec![ActivityDef {
                    id: "added".into(),
                    text: "added {name}".into(),
                }],
                runners: vec![],
                provides: vec![Provides {
                    shape: "names".into(),
                    record: "item".into(),
                    fields: [("name".into(), field.into())].into(),
                }],
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let mut item = Record {
            kind: "item".into(),
            id: cx.new_id(),
            fields: call.input.clone(),
        };
        let said = Outcome::default().say("added", &item);
        if self.0 == "makes up a field" {
            item.fields.insert("extra".into(), true.into());
        }
        let out = match self.0 {
            "says nothing" => Outcome::default(),
            "says something unknown" => Outcome::default().say("invented", &item),
            "remembers calls" => said.reply(CALLS.fetch_add(1, Ordering::SeqCst).into()),
            _ => said,
        };
        Ok(out.change(Change::Put(item)))
    }

    async fn export(&self, _cx: &Cx, item: &Record) -> Result<File> {
        let name = item.text("name");
        let name = if self.0 == "loses spaces on disk" {
            name.trim()
        } else {
            name
        };
        Ok(File {
            name: format!("{}.txt", item.id),
            bytes: name.into(),
        })
    }

    async fn import(&self, cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
        let text = String::from_utf8(file.bytes.clone());
        let text = match self.0 {
            "panics on a damaged file" => text.unwrap(),
            _ => text.map_err(|_| Error::bad_input("file", "is not text"))?,
        };
        let id = existing.map_or_else(|| cx.new_id(), |e| e.id.clone());
        let fields = json!({ "name": text })
            .as_object()
            .cloned()
            .unwrap_or_default();
        Ok(Outcome::default().change(Change::Put(Record {
            kind: "item".into(),
            id,
            fields,
        })))
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        match item {
            Item::Record(r) if self.0 != "cannot be found" => Ok(vec![Piece {
                title: r.text("name").into(),
                ..Piece::default()
            }]),
            _ => Ok(vec![]),
        }
    }
}

async fn found(flaw: &'static str) -> String {
    let steps = if flaw == "is not tried" {
        vec![]
    } else {
        vec![("add", json!({ "name": " Lee " }))]
    };
    let sample = Sample {
        kind: "list",
        create: Value::Null,
        steps,
    };
    problems(Arc::new(List(flaw)), vec![sample])
        .await
        .join("\n")
}

#[tokio::test]
async fn passes_a_driver_with_no_flaw() {
    assert_eq!(found("").await, "");
}

#[tokio::test]
async fn catches_each_flaw() {
    for (flaw, expected) in [
        ("says nothing", "changes something and does not say so"),
        (
            "says something unknown",
            "activity invented is not in the manifest",
        ),
        (
            "remembers calls",
            "gives a different answer the second time",
        ),
        ("makes up a field", "extra: there is no such field"),
        (
            "provides a missing field",
            "provides names from item.nope, which does not exist",
        ),
        ("loses spaces on disk", "different after export and import"),
        ("panics on a damaged file", "the driver panicked"),
        ("cannot be found", "scrape finds no text anywhere"),
        ("is not tried", "no sample uses action add"),
    ] {
        let found = found(flaw).await;
        assert!(
            found.contains(expected),
            "{flaw}: expected {expected:?}, got {found:?}"
        );
    }
}
