//! What a driver may rely on when it reads records and mentions blobs.

use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;

/// Things with a rank and some files.
struct Things;

impl Driver for Things {
    fn manifest(&self) -> Manifest {
        let files = Holds::Many(Box::new(Holds::Blob));
        Manifest {
            id: "things".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                id: "things".into(),
                name: "Things".into(),
                backing: Backing::Owned,
                sync: SyncWay::Records,
                extensions: vec![],
                records: vec![RecordDef {
                    id: "thing".into(),
                    fields: vec![
                        FieldDef::new("rank", "Rank", Holds::Time).indexed(),
                        FieldDef::new("cover", "Cover", Holds::Blob),
                        FieldDef::new("files", "Files", files),
                    ],
                }],
                actions: vec![],
                activity: vec![],
                runners: vec![],
                provides: vec![],
            }],
        }
    }
}

async fn things() -> Rig {
    Rig::create(Arc::new(Things), "things", Value::Null)
        .await
        .unwrap()
}

fn thing(id: &str, fields: Value) -> Record {
    Record {
        kind: "thing".into(),
        id: id.into(),
        fields: fields.as_object().cloned().unwrap(),
    }
}

async fn ranked(rig: &Rig) {
    for (id, rank) in [("a", 30), ("b", 20), ("c", 20), ("d", 10)] {
        let put = Change::Put(thing(id, json!({ "rank": rank })));
        rig.from_device(put).await.unwrap();
    }
}

fn by_rank(limit: usize) -> Query {
    Query {
        kind: "thing".into(),
        by: Some("rank".into()),
        limit,
        ..Query::default()
    }
}

async fn ids(rig: &Rig, query: &Query) -> Vec<String> {
    let found = rig.cx("sam", Level::Read).records(query).await.unwrap();
    found.into_iter().map(|r| r.id).collect()
}

#[tokio::test]
async fn the_next_page_starts_after_the_last_record_seen() {
    let rig = things().await;
    ranked(&rig).await;
    let mut query = by_rank(2);
    assert_eq!(ids(&rig, &query).await, ["d", "b"]);
    query.after = Some(query.place(&thing("b", json!({ "rank": 20 }))));
    assert_eq!(ids(&rig, &query).await, ["c", "a"]);

    query.by = None;
    query.after = Some(query.place(&thing("b", json!({ "rank": 20 }))));
    assert_eq!(ids(&rig, &query).await, ["c", "d"]);
}

#[tokio::test]
async fn a_page_survives_its_last_record_going_away_or_moving() {
    for change in [
        Change::Remove {
            kind: "thing".into(),
            id: "b".into(),
        },
        Change::Patch(thing("b", json!({ "rank": 25 }))),
        Change::Patch(thing("b", json!({ "rank": 5 }))),
    ] {
        let rig = things().await;
        ranked(&rig).await;
        let mut query = by_rank(2);
        query.after = Some(query.place(&thing("b", json!({ "rank": 20 }))));
        rig.from_device(change).await.unwrap();
        let next = ids(&rig, &query).await;
        assert_eq!(next[0], "c", "c did not move, so it comes next: {next:?}");
    }
}

#[tokio::test]
async fn a_blob_in_a_list_counts_like_any_other() {
    let rig = things().await;
    for fields in [
        json!({ "cover": "never saved" }),
        json!({ "files": ["never saved"] }),
    ] {
        let refused = rig.from_device(Change::Put(thing("a", fields))).await;
        let expected = Error::broken("blob never saved was never saved");
        assert_eq!(refused, Err(expected));
    }
    let cx = rig.cx("sam", Level::Write);
    let blob = cx.put_blob("attachments", vec![1, 2, 3]).await.unwrap();
    let kept = thing("a", json!({ "files": [blob.id] }));
    rig.from_device(Change::Put(kept)).await.unwrap();
    assert_eq!(rig.storage().get("attachments"), Some(&3));
}
