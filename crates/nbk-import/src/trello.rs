//! Trello: a board becomes a table, with a status for each list.

use crate::hand::Hand;
use crate::jobs::{Job, count};
use crate::work::{Did, Export, Found, Work, name_or, part, pieces};
use nbk_core::{Entry, ImportLeft, NodeId, Ref, Result, op};
use nbk_driver::{Fields, Query, Value, json};
use nbk_formats::export::trello::{Board, Card, Holds, Label, Value as Given};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const NAME: &str = "Trello";
/// The one part there is.
const BOARD: &str = "board";
/// How many cards are saved in one step.
const STEP: usize = 100;
/// The most choices a column can have.
const CHOICES: usize = 500;
/// The longest comment there can be here, in characters.
const LONGEST: usize = 20_000;
/// What every row has. A field of the board with such a name gets another one.
const TAKEN: [&str; 10] = [
    "title",
    "text",
    "done",
    "archived",
    "parent",
    "repeats",
    "made",
    "made by",
    "changed",
    "changed by",
];
const MANY: (&str, &str) = (
    "labels and people beyond 500",
    "A column has 500 choices at most.",
);

pub(crate) async fn look(export: &Export) -> Did<Found> {
    let board = export.formats.trello(export.again()?).await?;
    let cards = board.cards.len() as u64;
    let sum = |of: fn(&Card) -> usize| board.cards.iter().map(|card| of(card) as u64).sum::<u64>();
    let comments = sum(|card| card.comments.len());
    let files = sum(|card| card.links.iter().filter(|link| link.file).count());
    let checklists = sum(|card| card.checklists.len());
    let name = name_or(&board.name, "Trello board");
    let mut one = part(BOARD, &name, "table", cards + comments);
    one.holds = vec![count("cards", cards), count("comments", comments)];
    let mut holds = vec![
        count("lists", board.lists.len() as u64),
        count("cards", cards),
        count("checklists", checklists),
        count("comments", comments),
        count("people", board.people.len() as u64),
        count("files", files),
    ];
    holds.retain(|one| one.count > 0);
    let mut left = Vec::new();
    let mut leave = |what: &str, count: Option<u64>, why: &str| {
        if count != Some(0) {
            left.push(ImportLeft {
                what: what.into(),
                count,
                why: why.into(),
            });
        }
    };
    leave(
        "files",
        Some(files),
        "Trello gives links and not the files. The links are on the cards, and Trello asks whoever opens one to sign in.",
    );
    leave(
        "accounts",
        Some(board.people.len() as u64),
        "People stay names in a column. Nobody gets an account, and nobody is taken for somebody here.",
    );
    leave(
        "cards that are in no list",
        Some(board.broken),
        "They are damaged in the file, or there twice.",
    );
    if board.cut {
        leave(
            "older comments",
            None,
            "Trello only puts the last 1,000 things that happened on a board in its file.",
        );
    }
    Ok(Found {
        service: NAME,
        name,
        holds,
        parts: vec![one],
        left,
    })
}

pub(crate) async fn begin(hand: &Hand, to: &NodeId, job: &Job) -> Result<Entry> {
    let node = hand.node(&["top"])?;
    let input = json!({ "template": "empty" });
    hand.make(node, to, &job.import.name, "table", input).await
}

/// Trello's words for colors, in ours.
fn color(theirs: &str) -> &'static str {
    match theirs.split('_').next().unwrap_or_default() {
        "green" | "lime" => "green",
        "yellow" => "yellow",
        "orange" => "orange",
        "red" => "red",
        "purple" => "purple",
        "blue" => "blue",
        "sky" => "teal",
        "pink" => "pink",
        _ => "gray",
    }
}

fn choices(all: &[Label]) -> Value {
    let one = |label: &Label| json!({ "name": label.name, "color": color(&label.color) });
    all.iter().take(CHOICES).map(one).collect()
}

/// The columns, by what they are for.
#[derive(Default)]
struct Columns {
    status: String,
    labels: Option<String>,
    people: Option<String>,
    start: Option<String>,
    due: Option<String>,
    kept: Option<String>,
    made: Option<String>,
    fields: Vec<String>,
}

async fn columns(work: &Work<'_>, table: &NodeId, board: &Board) -> Did<Columns> {
    let mut taken: BTreeSet<String> = TAKEN.map(str::to_owned).into();
    let mut names = |name: &str| {
        let mut out = name.to_owned();
        let mut n = 2;
        while !taken.insert(out.to_lowercase()) {
            out = format!("{name} {n}");
            n += 1;
        }
        out
    };
    let any = |has: fn(&Card) -> bool| board.cards.iter().any(has);
    let mut wanted = vec![];
    let lists: Vec<_> = board.lists.iter().take(CHOICES).map(|l| &l.name).collect();
    wanted.push(json!({ "name": names("Status"), "type": "status", "options": lists }));
    let mut also = |wants: bool, field: Value| {
        wants.then(|| {
            wanted.push(field);
            wanted.len() - 1
        })
    };
    let labels = also(
        !board.labels.is_empty(),
        json!({ "name": names("Labels"), "type": "several_of", "options": choices(&board.labels) }),
    );
    // Names, and not people: nobody knows whether they are the same.
    let people: Vec<_> = board.people.iter().take(CHOICES).collect();
    let people = also(
        !people.is_empty(),
        json!({ "name": names("Members"), "type": "several_of", "options": people, "note": "The names they had in Trello" }),
    );
    let due = also(
        any(|card| card.due.is_some()),
        json!({ "name": names("Due"), "type": "date", "time": true, "main": true }),
    );
    let start = also(
        any(|card| card.start.is_some()),
        json!({ "name": names("Start"), "type": "date", "time": true, "main": false }),
    );
    let kept = also(
        any(|card| card.done),
        json!({ "name": names("Date ticked"), "type": "checkbox" }),
    );
    let first = wanted.len();
    for field in &board.fields {
        let name = names(&field.name);
        wanted.push(match field.holds {
            Holds::Text => json!({ "name": name, "type": "text" }),
            Holds::Number => json!({ "name": name, "type": "number" }),
            Holds::Date => json!({ "name": name, "type": "date", "time": true, "main": false }),
            Holds::Checkbox => json!({ "name": name, "type": "checkbox" }),
            Holds::Choice => {
                json!({ "name": name, "type": "one_of", "options": choices(&field.options) })
            }
        });
    }
    let last = wanted.len();
    if any(|card| card.made.is_some()) {
        let name = names("Made in Trello");
        wanted.push(json!({ "name": name, "type": "date", "time": true, "main": false }));
    }
    let mut ids = Vec::new();
    for (n, field) in wanted.into_iter().enumerate() {
        work.go_on()?;
        let step = format!("field-{n}");
        let reply = work.hand.act(&step, table, "add_field", field).await?;
        ids.push(reply["id"].as_str().unwrap_or_default().to_owned());
    }
    let at = |n: Option<usize>| n.map(|n| ids[n].clone());
    Ok(Columns {
        status: ids[0].clone(),
        labels: at(labels),
        people: at(people),
        start: at(start),
        due: at(due),
        kept: at(kept),
        made: ids.get(last).cloned(),
        fields: ids[first..last].to_vec(),
    })
}

fn row(board: &Board, columns: &Columns, card: &Card) -> Value {
    let mut out = Fields::new();
    let mut set = |field: &Option<String>, value: Value| {
        if let Some(field) = field {
            out.insert(field.clone(), value);
        }
    };
    let named = |all: &[usize], names: &dyn Fn(usize) -> String| -> Value {
        let known = all.iter().filter(|at| **at < CHOICES);
        known.map(|at| names(*at)).collect()
    };
    set(&Some("title".into()), card.name.clone().into());
    set(&Some("text".into()), card.page().into());
    set(
        &Some(columns.status.clone()),
        board.lists[card.list].name.clone().into(),
    );
    let label = |at: usize| board.labels[at].name.clone();
    if !card.labels.is_empty() {
        set(&columns.labels, named(&card.labels, &label));
    }
    let person = |at: usize| board.people[at].clone();
    if !card.people.is_empty() {
        set(&columns.people, named(&card.people, &person));
    }
    if let Some(due) = &card.due {
        set(&columns.due, due.clone().into());
    }
    if let Some(start) = &card.start {
        set(&columns.start, start.clone().into());
    }
    if card.done {
        set(&columns.kept, true.into());
    }
    if let Some(made) = card.made {
        set(&columns.made, made.into());
    }
    for (at, value) in &card.values {
        let value = match value {
            Given::Yes(yes) => json!(yes),
            Given::Number(number) => json!(number),
            Given::Text(text) => json!(text),
        };
        set(&columns.fields.get(*at).cloned(), value);
    }
    if card.archived {
        set(&Some("archived".into()), true.into());
    }
    out.into()
}

pub(crate) async fn bring(work: &Work<'_>) -> Did<()> {
    let hand = work.hand;
    let table = hand.node(&["top"])?;
    let board = work.export.formats.trello(work.export.again()?).await?;
    work.became(BOARD, &table)?;
    let columns = columns(work, &table, &board).await?;

    // In front of the plain table that is there already, because that is how
    // people know it.
    let ask = op::Records {
        r#ref: table.clone().into(),
        query: Query::of("view", 1).up("pos"),
    };
    let first = hand.look(ask).await?.items;
    let first = first.first().map(|view| view.id.clone());
    let view = json!({ "name": "Board", "type": "board", "group": columns.status });
    let mut view = view;
    // Asked again after a break, the first one is the board itself. The answer to
    // this step is the one from before then.
    if let Some(first) = first {
        view["before"] = first.into();
    }
    hand.act("view-board", &table, "add_view", view).await?;
    if let Some(due) = &columns.due {
        let view = json!({ "name": "Calendar", "type": "calendar", "date": due });
        hand.act("view-calendar", &table, "add_view", view).await?;
    }

    // What was done before gives its first answers again, which is quick. So
    // there is nothing to remember but how much that is.
    let mut rows: Vec<String> = Vec::new();
    for (n, some) in board.cards.chunks(STEP).enumerate() {
        work.go_on()?;
        let some: Vec<_> = some
            .iter()
            .map(|card| row(&board, &columns, card))
            .collect();
        let step = format!("rows-{n}");
        let input = json!({ "rows": some });
        let reply = hand.act(&step, &table, "add_many", input).await?;
        let ids = reply["ids"].as_array().into_iter().flatten();
        rows.extend(ids.filter_map(Value::as_str).map(str::to_owned));
        work.done(BOARD, rows.len() as u64, Value::Null, &[])?;
    }

    // Cards that lead to each other.
    let mut known: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for (card, row) in board.cards.iter().zip(&rows) {
        if !card.short.is_empty() {
            known.insert(&card.short, (row, &card.name));
        }
    }
    let lead = |text: &str| lead(text, &table, &known);
    let cells = board.cards.iter().zip(&rows).filter_map(|(card, row)| {
        let page = card.page();
        let led = lead(&page);
        (led != page).then(|| json!({ "row": row, "set": { "text": led } }))
    });
    let cells: Vec<Value> = cells.collect();
    for (n, some) in cells.chunks(STEP).enumerate() {
        work.go_on()?;
        let step = format!("links-{n}");
        let input = json!({ "cells": some });
        hand.act(&step, &table, "change", input).await?;
    }

    let mut done = rows.len() as u64;
    for (card, row) in board.cards.iter().zip(&rows) {
        let mut thread = None;
        for (n, comment) in card.comments.iter().enumerate() {
            work.go_on()?;
            for (m, text) in pieces(&lead(&comment.page()), LONGEST)
                .into_iter()
                .enumerate()
            {
                let ask = op::Comment {
                    r#ref: Ref::record(table.clone(), "row", row).into(),
                    text,
                    thread: thread.clone(),
                    place: Value::Null,
                    rev: None,
                };
                let said = hand.step(&format!("said-{row}-{n}-{m}"), ask).await?;
                thread = Some(said.id);
            }
            done += 1;
            work.done(BOARD, done, Value::Null, &[])?;
        }
    }
    let over = |all: usize| all.saturating_sub(CHOICES) as u64;
    let many = over(board.labels.len()) + over(board.people.len());
    work.it
        .jobs
        .change(work.id, |job| job.leave(MANY.0, many, MANY.1))?;
    Ok(())
}

/// Turns links to other cards of the board into links to their rows.
fn lead(text: &str, table: &NodeId, known: &BTreeMap<&str, (&str, &str)>) -> String {
    const START: &str = "https://trello.com/c/";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(START) {
        let after = &rest[at + START.len()..];
        let end = after.find(|c: char| c.is_whitespace() || ")>]\"'".contains(c));
        let (path, after) = after.split_at(end.unwrap_or(after.len()));
        let short = path.split(['/', '?', '#']).next().unwrap_or_default();
        out += &rest[..at];
        rest = after;
        let Some((row, name)) = known.get(short) else {
            out += START;
            out += path;
            continue;
        };
        let to = Ref::record(table.clone(), "row", *row);
        if out.ends_with("](") || out.ends_with("](<") {
            out += &to.to_string();
            continue;
        }
        if out.ends_with('<') && rest.starts_with('>') {
            out.pop();
            rest = &rest[1..];
        }
        let name = nbk_formats::export::as_text(name);
        out += &format!("[{name}]({to})");
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_lead_to_each_other() {
        let table: NodeId = "abc".parse().unwrap();
        let known = BTreeMap::from([("x1", ("row1", "Sand the hull"))]);
        for (text, expected) in [
            (
                "see https://trello.com/c/x1/7-sand-the-hull, then",
                "see [Sand the hull](node:abc#row/row1) then",
            ),
            (
                "[this](https://trello.com/c/x1) one",
                "[this](node:abc#row/row1) one",
            ),
            (
                "<https://trello.com/c/x1>",
                "[Sand the hull](node:abc#row/row1)",
            ),
            (
                "https://trello.com/c/other/1-a",
                "https://trello.com/c/other/1-a",
            ),
        ] {
            assert_eq!(lead(text, &table, &known), expected);
        }
    }
}
