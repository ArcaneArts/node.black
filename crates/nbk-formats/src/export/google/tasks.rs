//! Google Tasks: one JSON file with all lists.

use super::super::bits::{Bit, json};
use super::super::words::{Leads, as_plain_markdown, linked};
use super::super::{one_line, plain};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const LARGEST: u64 = 128 << 20;

/// A list of tasks.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct List {
    /// Its name.
    pub name: String,
    /// What is on it. Whatever is a part of another task comes after that one.
    pub tasks: Vec<Task>,
}

/// Something to do.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Task {
    /// What.
    pub title: String,
    /// More about it, as Markdown.
    pub text: String,
    /// The day it is due, such as `2025-03-12`. Google has no time for it.
    pub due: Option<String>,
    /// It is done.
    pub done: bool,
    /// The day it was done.
    pub when: Option<String>,
    /// The task it is a part of, by its number in the list.
    pub parent: Option<usize>,
}

#[derive(Deserialize)]
struct RawAll {
    kind: String,
    #[serde(default)]
    items: Vec<RawList>,
}

#[derive(Deserialize)]
struct RawList {
    #[serde(default)]
    title: String,
    #[serde(default)]
    items: Vec<RawTask>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawTask {
    id: String,
    title: Option<String>,
    notes: Option<String>,
    status: Option<String>,
    due: Option<String>,
    completed: Option<String>,
    parent: Option<String>,
    position: Option<String>,
    deleted: Option<bool>,
}

fn day(at: Option<String>) -> Option<String> {
    let at = at?;
    let day = at.get(..10)?;
    day.parse::<jiff::civil::Date>().ok()?;
    Some(day.to_owned())
}

/// Reads all lists. An error if the file is something else.
pub fn lists(given: &[u8], bit: &Bit) -> Result<Vec<List>> {
    const WHAT: &str = "the lists of Google Tasks";
    let raw: RawAll = json(given, bit, LARGEST, WHAT)?;
    if raw.kind != "tasks#taskLists" {
        return Err(crate::Error::not_that(WHAT));
    }
    Ok(raw.items.into_iter().map(list).collect())
}

fn list(raw: RawList) -> List {
    let mut all = raw.items;
    all.retain(|task| task.deleted != Some(true));
    all.sort_by(|a, b| a.position.cmp(&b.position));
    let ids: BTreeSet<String> = all.iter().map(|task| task.id.clone()).collect();
    let is_top = |task: &RawTask| {
        let above = task.parent.as_ref().filter(|above| **above != task.id);
        above.is_none_or(|above| !ids.contains(above))
    };
    let (top, mut below): (Vec<_>, Vec<_>) = all.into_iter().partition(is_top);
    // Each with what is below it. Google allows one level, and a file says anything.
    let mut out: Vec<(String, Task)> = Vec::new();
    let mut open: Vec<(RawTask, Option<usize>)> =
        top.into_iter().rev().map(|t| (t, None)).collect();
    while let Some((raw, parent)) = open.pop() {
        let (mine, rest): (Vec<_>, Vec<_>) = below
            .into_iter()
            .partition(|task| task.parent.as_ref() == Some(&raw.id));
        below = rest;
        let at = out.len();
        open.extend(mine.into_iter().rev().map(|task| (task, Some(at))));
        out.push((raw.id.clone(), task(raw, parent)));
    }
    // Those that only lead to each other.
    out.extend(
        below
            .into_iter()
            .map(|raw| (raw.id.clone(), task(raw, None))),
    );
    List {
        name: one_line(&raw.title),
        tasks: out.into_iter().map(|(_, task)| task).collect(),
    }
}

fn task(raw: RawTask, parent: Option<usize>) -> Task {
    let text = plain(raw.notes.as_deref().unwrap_or_default());
    Task {
        title: one_line(raw.title.as_deref().unwrap_or_default()),
        text: linked(&as_plain_markdown(text.trim()), |_| Leads::Nowhere),
        due: day(raw.due),
        done: raw.status.as_deref() == Some("completed"),
        when: day(raw.completed),
        parent,
    }
}
