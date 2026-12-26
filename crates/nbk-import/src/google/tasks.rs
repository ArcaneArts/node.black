//! Google Tasks: each list becomes a table.

use crate::work::{Did, Work, name_or};
use nbk_core::NodeId;
use nbk_driver::{Fields, Value, json};
use nbk_formats::export::google::tasks::List;

/// How many tasks are saved in one step.
const STEP: usize = 200;

/// Makes the table of one list. Everything in here gives its first answer again if
/// it was done before.
pub(super) async fn bring(work: &Work<'_>, folder: &NodeId, at: &str, list: &List) -> Did<()> {
    let hand = work.hand;
    let node = hand.node(&["list", at])?;
    let name = name_or(&list.name, "Tasks");
    let input = json!({ "template": "empty" });
    hand.make(node.clone(), folder, &name, "table", input)
        .await?;
    let mut ids = Vec::new();
    for (n, field) in [
        json!({ "name": "Status", "type": "status", "options": ["To do", "Done"] }),
        json!({ "name": "Due", "type": "date", "main": true }),
        json!({ "name": "Done on", "type": "date", "main": false }),
    ]
    .into_iter()
    .enumerate()
    {
        let step = format!("field-{node}-{n}");
        let reply = hand.act(&step, &node, "add_field", field).await?;
        ids.push(reply["id"].as_str().unwrap_or_default().to_owned());
    }
    let mut rows: Vec<String> = Vec::new();
    let mut n = 0;
    while n < list.tasks.len() {
        work.go_on()?;
        // A task has to be there before what is a part of it.
        let first = n;
        let some = list.tasks[n..].iter().take(STEP);
        let some = some.take_while(|task| task.parent.is_none_or(|above| above < first));
        let some: Vec<Value> = some
            .map(|task| {
                let mut row = Fields::new();
                let mut set = |field: &str, value: Value| row.insert(field.to_owned(), value);
                let title = match task.title.as_str() {
                    "" => "No name",
                    title => title,
                };
                set("title", title.into());
                if !task.text.is_empty() {
                    set("text", task.text.clone().into());
                }
                set(&ids[0], if task.done { "Done" } else { "To do" }.into());
                if let Some(due) = &task.due {
                    set(&ids[1], due.clone().into());
                }
                if let Some(when) = &task.when {
                    set(&ids[2], when.clone().into());
                }
                if let Some(above) = task.parent.and_then(|above| rows.get(above)) {
                    set("parent", above.clone().into());
                }
                row.into()
            })
            .collect();
        let step = format!("tasks-{node}-{n}");
        n += some.len();
        let input = json!({ "rows": some });
        let reply = hand.act(&step, &node, "add_many", input).await?;
        let made = reply["ids"].as_array().into_iter().flatten();
        rows.extend(made.filter_map(Value::as_str).map(str::to_owned));
    }
    Ok(())
}
