//! Notes. Each one is a Markdown file, and the file is all there is: it can be
//! edited here, by an AI, or by any program on somebody's computer.
//!
//! The screens are in `web/`. This part finds the words, links and tasks in a
//! note, and offers three ways to change one without sending all of it. Each of
//! them changes what it says and leaves every other byte alone.

mod edit;
mod look;

use nbk_driver::*;

/// Adds the `note` kind.
#[derive(Debug, Clone, Copy, Default)]
pub struct Notes;

#[async_trait]
impl Driver for Notes {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "notes".into(),
            version: "0.1.0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                extensions: vec!["md".into(), "markdown".into()],
                actions: vec![
                    ActionDef::new("add", "Add to it").input(vec![
                        FieldDef::new("text", "What to add, as Markdown", Holds::Text).required(),
                        FieldDef::new("under", "Under which heading", Holds::Text),
                    ]),
                    ActionDef::new("tick", "Tick something off").input(vec![
                        FieldDef::new("item", "Which task, by its words", Holds::Text).required(),
                        FieldDef::new("done", "Done", Holds::Bool),
                    ]),
                    ActionDef::new("replace", "Replace words").input(vec![
                        FieldDef::new("old", "What it says now", Holds::Text).required(),
                        FieldDef::new("new", "What it should say", Holds::Text),
                        FieldDef::new("all", "Everywhere", Holds::Bool),
                    ]),
                ],
                activity: vec![
                    ActivityDef::new("added", "added “{text}”"),
                    ActivityDef::new("ticked", "ticked off “{item}”"),
                    ActivityDef::new("unticked", "opened “{item}” again"),
                    ActivityDef::new("replaced", "replaced “{old}” with “{new}”"),
                    ActivityDef::new("removed", "removed “{old}”"),
                ],
                ..Kind::file("note", "Note")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let text = |field: &str| call.input.get(field).and_then(Value::as_str);
        let yes = |field: &str| call.input.get(field).and_then(Value::as_bool);
        let note = edit::Note::open(cx.contents().await?.unwrap_or_default())?;
        let need = |field: &str| {
            text(field)
                .filter(|text| !text.trim().is_empty())
                .ok_or_else(|| Error::bad_input(field, "is empty"))
        };
        let (note, said) = match call.action.as_str() {
            "add" => {
                let more = need("text")?;
                let under = text("under").filter(|under| !under.trim().is_empty());
                let said = json!({ "text": short(&look::words(more)) });
                (note.add(more, under), Activity::new("added", fields(said)))
            }
            "tick" => {
                let done = yes("done").unwrap_or(true);
                let (note, item) = note.tick(need("item")?, done)?;
                let how = if done { "ticked" } else { "unticked" };
                let said = json!({ "item": short(&item) });
                (note, Activity::new(how, fields(said)))
            }
            "replace" => {
                let old = text("old").unwrap_or_default();
                let new = text("new").unwrap_or_default();
                let note = note.replace(old, new, yes("all").unwrap_or(false))?;
                let how = if new.is_empty() {
                    "removed"
                } else {
                    "replaced"
                };
                let said = json!({ "old": short(old), "new": short(new) });
                (note, Activity::new(how, fields(said)))
            }
            other => return Err(Error::not_found(format!("action {other}"))),
        };
        let blob = cx.put_blob("text", note.save()).await?;
        Ok(Outcome {
            changes: vec![Change::Contents(blob)],
            activity: vec![said],
            ..Outcome::default()
        })
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        let bytes = cx.contents().await?.unwrap_or_default();
        let seen = look::Seen::of(&String::from_utf8_lossy(&bytes));
        let mut facts = Fields::new();
        if !seen.has.is_empty() {
            facts.insert("has".into(), json!(seen.has));
        }
        if !seen.tags.is_empty() {
            facts.insert("tag".into(), json!(seen.tags));
        }
        if seen.open + seen.done > 0 {
            facts.insert("done".into(), json!(seen.open == 0));
        }
        Ok(vec![Piece {
            title: title(&cx.node.name).to_owned(),
            text: seen.text,
            links: seen.links,
            facts,
            ..Piece::default()
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let bytes = cx.contents().await?.unwrap_or_default();
        let seen = look::Seen::of(&String::from_utf8_lossy(&bytes));
        let stat = |id: &str, name: &str, count: usize| Stat {
            id: id.into(),
            name: name.into(),
            count: count as u64,
        };
        let mut out = vec![stat("words", "Words", seen.text.split_whitespace().count())];
        if seen.open + seen.done > 0 {
            out.push(stat("open", "Still to do", seen.open));
            out.push(stat("done", "Done", seen.done));
        }
        Ok(out)
    }
}

/// What people call a note: its file name without the ending.
fn title(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && ["md", "markdown"].contains(&end) => stem,
        _ => name,
    }
}

/// The beginning of a text, for a line in the activity list.
fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(80) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line,
    }
}

fn fields(value: Value) -> Fields {
    match value {
        Value::Object(fields) => fields.into_iter().collect(),
        _ => Fields::new(),
    }
}
