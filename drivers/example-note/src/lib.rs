//! The smallest useful driver: a text note that is one file.

use nbk_driver::*;

/// Adds the `note` kind.
pub struct Notes;

#[async_trait]
impl Driver for Notes {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "example_note".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                id: "example_note".into(),
                name: "Note".into(),
                backing: Backing::Owned,
                sync: SyncWay::File,
                extensions: vec!["note".into()],
                records: vec![],
                actions: vec![ActionDef {
                    id: "append".into(),
                    name: "Add a line".into(),
                    needs: Level::Write,
                    on: None,
                    input: vec![FieldDef::new("line", "Line", Holds::Text).required()],
                    undo: Undo::Automatic,
                    can_wait: true,
                }],
                activity: vec![ActivityDef {
                    id: "appended".into(),
                    text: "added “{line}”".into(),
                }],
                runners: vec![],
                provides: vec![],
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let line = call
            .input
            .get("line")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut bytes = cx.contents().await?.unwrap_or_default();
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        let blob = cx.put_blob("text", bytes).await?;
        let said = Activity {
            id: "appended".into(),
            values: call.input.clone(),
        };
        Ok(Outcome {
            changes: vec![Change::Contents(blob)],
            activity: vec![said],
            ..Outcome::default()
        })
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        let text = String::from_utf8_lossy(&cx.contents().await?.unwrap_or_default()).into_owned();
        Ok(vec![Piece {
            title: cx.node.name.clone(),
            text,
            ..Piece::default()
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let text = cx.contents().await?.unwrap_or_default();
        let count = String::from_utf8_lossy(&text).split_whitespace().count() as u64;
        Ok(vec![Stat {
            id: "words".into(),
            name: "Words".into(),
            count,
        }])
    }
}
