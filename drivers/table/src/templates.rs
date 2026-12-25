//! What a new table starts with.

use crate::columns;
use crate::field::Field;
use crate::step::values;
use crate::table::{Input, Sheet};
use crate::{dates::Clock, order, rules};
use nbk_driver::*;
use std::sync::Arc;

/// Every template and what it is for.
pub(crate) const TEMPLATES: &[(&str, &str)] = &[
    ("empty", "One column and nothing else"),
    ("tasks", "Who does what, and by when"),
    ("bugs", "What is broken, how bad it is, and who fixes it"),
    ("content", "What gets published, where and when"),
    ("contacts", "People outside, and how to reach them"),
];

fn fields(template: &str) -> Vec<Value> {
    let priority = json!([
        { "name": "Urgent", "color": "red" }, { "name": "High", "color": "orange" },
        { "name": "Normal", "color": "blue" }, { "name": "Low", "color": "gray" },
    ]);
    match template {
        "tasks" => vec![
            json!({ "name": "Status", "type": "status", "options": ["To do", "Doing", "Done"] }),
            json!({ "name": "Who", "type": "person", "many": true }),
            json!({ "name": "Due", "type": "date" }),
            json!({ "name": "Priority", "type": "one_of", "options": priority }),
            json!({ "name": "Blocked by", "type": "relation", "many": true, "back_name": "Blocks" }),
            json!({ "name": "Links", "type": "link" }),
        ],
        "bugs" => vec![
            json!({ "name": "Number", "type": "counter", "prefix": "BUG-" }),
            json!({ "name": "Status", "type": "status", "options": [
                { "name": "New", "group": "todo" }, { "name": "Confirmed", "group": "todo" },
                { "name": "In progress", "group": "doing" }, { "name": "Fixed", "group": "done" },
                { "name": "Won’t fix", "group": "done", "color": "gray" },
            ] }),
            json!({ "name": "Severity", "type": "one_of", "options": [
                { "name": "Critical", "color": "red" }, { "name": "Major", "color": "orange" },
                { "name": "Minor", "color": "yellow" }, { "name": "Cosmetic", "color": "gray" },
            ] }),
            json!({ "name": "Who", "type": "person", "many": true }),
            json!({ "name": "Area", "type": "several_of", "options": [] }),
            json!({ "name": "Found in", "type": "text" }),
            json!({ "name": "Fix", "type": "link", "note": "The pull request that fixes it" }),
            json!({ "name": "Screenshots", "type": "files" }),
            json!({ "name": "Duplicates", "type": "relation", "many": true, "mutual": true }),
            json!({ "name": "Reported by", "type": "made_by" }),
            json!({ "name": "Reported", "type": "made_at" }),
        ],
        "content" => vec![
            json!({ "name": "Status", "type": "status", "options": [
                { "name": "Idea", "group": "todo" }, { "name": "Writing", "group": "doing" },
                { "name": "Review", "group": "doing", "color": "purple" },
                { "name": "Scheduled", "group": "doing", "color": "yellow" },
                { "name": "Published", "group": "done" },
            ] }),
            json!({ "name": "Publish on", "type": "date" }),
            json!({ "name": "Channel", "type": "several_of", "options": ["Website", "Newsletter", "Social"] }),
            json!({ "name": "Author", "type": "person", "many": true }),
            json!({ "name": "Picture", "type": "files" }),
            json!({ "name": "Published at", "type": "web" }),
        ],
        "contacts" => vec![
            json!({ "name": "Organization", "type": "text" }),
            json!({ "name": "Role", "type": "text" }),
            json!({ "name": "Email", "type": "email" }),
            json!({ "name": "Phone", "type": "phone" }),
            json!({ "name": "Website", "type": "web" }),
            json!({ "name": "Tags", "type": "several_of", "options": [] }),
            json!({ "name": "Last contact", "type": "date", "main": false }),
            json!({ "name": "Knows", "type": "relation", "many": true, "mutual": true }),
        ],
        _ => vec![],
    }
}

fn views(template: &str) -> Vec<Value> {
    let open = json!({ "field": "done", "is": "is", "value": false });
    match template {
        "tasks" => vec![
            json!({ "name": "List", "type": "list", "group": "status" }),
            json!({ "name": "Board", "type": "board", "group": "status" }),
            json!({ "name": "Table", "type": "grid" }),
            json!({ "name": "Calendar", "type": "calendar", "date": "due" }),
            json!({ "name": "Timeline", "type": "timeline", "date": "due" }),
            json!({ "name": "Late", "type": "list", "filter": { "all": [
                open, { "field": "due", "is": "before", "value": "today" },
            ] }, "sort": [{ "field": "due", "down": false }] }),
        ],
        "bugs" => vec![
            json!({ "name": "Open", "type": "grid", "filter": open,
                "sort": [{ "field": "severity", "down": false }] }),
            json!({ "name": "Board", "type": "board", "group": "status" }),
            json!({ "name": "Everything", "type": "grid" }),
            json!({ "name": "Report a bug", "type": "form",
                "intro": "What went wrong? The more we know, the faster it is fixed.",
                "thanks": "Thank you. We will have a look.",
                "questions": [
                    { "field": "title", "label": "What happens?", "must": true },
                    { "field": "text", "label": "How can we see it ourselves?" },
                    { "field": "severity", "label": "How bad is it?" },
                    { "field": "found_in", "label": "Which version?" },
                    { "field": "screenshots", "label": "Screenshots" },
                ] }),
        ],
        "content" => vec![
            json!({ "name": "Calendar", "type": "calendar", "date": "publish_on" }),
            json!({ "name": "Board", "type": "board", "group": "status" }),
            json!({ "name": "Gallery", "type": "gallery", "cover": "picture" }),
            json!({ "name": "Table", "type": "grid" }),
        ],
        "contacts" => vec![
            json!({ "name": "Everyone", "type": "grid", "sort": [{ "field": "title", "down": false }] }),
            json!({ "name": "Cards", "type": "gallery" }),
        ],
        _ => vec![json!({ "name": "Table", "type": "grid" })],
    }
}

/// Makes the records of a new table.
pub(crate) async fn create(cx: &Cx, input: Fields) -> Result<Outcome> {
    let wanted = input.str("template").unwrap_or("empty");
    if TEMPLATES.iter().all(|(id, _)| *id != wanted) {
        let all: Vec<_> = TEMPLATES.iter().map(|(id, _)| *id).collect();
        let why = format!("can be {}", all.join(", "));
        return Err(Error::bad_input("template", why));
    }
    let clock = Clock::utc(cx.now);
    let mut sheet = Sheet::new(Vec::new(), clock);
    let title = Record::new("field", "title")
        .with(
            "name",
            if wanted == "contacts" {
                "Name"
            } else {
                "Title"
            },
        )
        .with("type", "text")
        .with("pos", order::between(None, None, ""));
    let mut all = vec![title];
    sheet.fields.push(Arc::new(Field::read(&all[0])));
    sheet.settle();
    for field in fields(wanted) {
        for record in columns::build(cx, &sheet, &all, &values(field))? {
            sheet.fields.push(Arc::new(Field::read(&record)));
            all.push(record);
        }
        sheet.settle();
    }
    let mut place = None;
    let mut next = || {
        let pos = order::between(place.as_deref(), None, "");
        place = Some(pos.clone());
        pos
    };
    for view in views(wanted) {
        let mut record = Record::new("view", cx.new_id()).with("pos", next());
        record.fields.extend(values(view));
        all.push(record);
    }
    if wanted == "tasks" {
        // Whoever it is for hears about it on the morning it is due.
        let mut rule = Record::new("rule", cx.new_id());
        rule.fields = values(json!({
            "name": "Due today", "on": true, "pos": next(), "since": cx.now,
            "when": "date", "field": "due", "days": 0, "at": "09:00",
            "zone": cx.caller.zone,
            "only": { "field": "done", "is": "is", "value": false },
            "do": [{ "tell": "who", "text": "{title} is due today" }],
        }));
        rules::settle(&mut rule, &[], &sheet)?;
        all.push(rule);
    }
    let mut out = Outcome::default();
    out.changes.extend(all.into_iter().map(Change::Put));
    Ok(out)
}
