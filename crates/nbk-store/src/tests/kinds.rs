//! Two made-up kinds: things made of records, and a page that is one file.

use crate::types::*;
use nbk_driver::{
    ActivityDef, Change, FieldDef, Fields, Holds, Kind, Outcome, Record, RecordDef, SyncWay, Undo,
    Value,
};
use std::sync::Arc;

fn kind(id: &str, sync: SyncWay, records: Vec<RecordDef>) -> Arc<Kind> {
    Arc::new(Kind {
        records,
        activity: vec![ActivityDef::new("said", "said {what} about {title}")],
        ..Kind::new(id, id, sync)
    })
}

pub fn thing_def() -> RecordDef {
    let many = Holds::Many(Box::new(Holds::Blob));
    RecordDef::new(
        "thing",
        vec![
            FieldDef::new("title", "Title", Holds::Text),
            FieldDef::new("rank", "Rank", Holds::Time).indexed(),
            FieldDef::new("score", "Score", Holds::Number).indexed(),
            FieldDef::new("done", "Done", Holds::Bool).indexed(),
            FieldDef::new("about", "About", Holds::Many(Box::new(Holds::Node))),
            FieldDef::new("cover", "Cover", Holds::Blob),
            FieldDef::new("files", "Files", many),
            FieldDef::new("tags", "Tags", Holds::Many(Box::new(Holds::Text))),
        ],
    )
}

pub fn things() -> Arc<Kind> {
    kind("things", SyncWay::Records, vec![thing_def()])
}

pub fn page() -> Arc<Kind> {
    kind("page", SyncWay::File, vec![])
}

/// A page that can have things too, the way any file can have comments.
pub fn page_with_things() -> Arc<Kind> {
    kind("page", SyncWay::File, vec![thing_def()])
}

pub fn fields(value: Value) -> Fields {
    value.as_object().cloned().unwrap()
}

pub fn thing(id: &str, value: Value) -> Record {
    Record {
        kind: "thing".into(),
        id: id.into(),
        fields: fields(value),
    }
}

pub fn remove(id: &str) -> Change {
    Change::Remove {
        kind: "thing".into(),
        id: id.into(),
    }
}

pub fn outcome(changes: Vec<Change>) -> Outcome {
    Outcome {
        changes,
        ..Outcome::default()
    }
}

pub fn by(at: i64, request: &str) -> By {
    By {
        user: Some("sam".into()),
        through: None,
        really: None,
        at,
        request: (!request.is_empty()).then(|| request.into()),
        way: None,
    }
}

pub fn create(id: &str, parent: Option<&str>, kind: Arc<Kind>, by: By) -> Create {
    Create {
        id: id.into(),
        parent: parent.map(Into::into),
        name: format!("My {id}"),
        kind,
        by,
        outcome: Outcome::default(),
        blobs: vec![],
        also: vec![],
        said: vec![],
        tell: vec![],
        dated: None,
    }
}

pub fn save(node: &str, kind: Arc<Kind>, by: By, base: Base, changes: Vec<Change>) -> Save {
    Save {
        node: node.into(),
        kind,
        by,
        base,
        runner: None,
        woken: None,
        outcome: outcome(changes),
        blobs: vec![],
        tell: vec![],
        only_for: None,
        undo: Undo::Automatic,
        needs: None,
    }
}
