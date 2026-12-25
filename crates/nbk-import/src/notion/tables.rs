//! Databases. The rows come first, because pages and other rows lead to them. What
//! a column leads to is put in once everything has a place.

use super::places::Places;
use crate::plant::{Item, only_this};
use crate::work::{Did, End, Work, name_or};
use nbk_core::{Error, NodeId, Part, Ref, op};
use nbk_driver::{Value, json};
use nbk_formats::export::notion::{self, Lead, Leading, Page, name_and_id};
use std::collections::{BTreeMap, BTreeSet};

/// How many rows get their links in one step.
const STEP: usize = 500;
/// With more pairs than this of a page and a row that could be its own, the order
/// decides.
const PAIRS: usize = 4_000_000;

/// A database that is a table now.
pub(super) struct Table {
    pub node: NodeId,
    read: notion::Table,
    /// The ID of each row, by its number.
    rows: Vec<String>,
    /// The columns that are not there yet, because they lead somewhere.
    leading: Vec<Leading>,
    /// How many values did not fit.
    pub refused: u64,
}

fn csv(columns: &[String], rows: &[Vec<String>], kept: &[usize]) -> Vec<u8> {
    let mut out = String::new();
    let mut line = |row: &[String]| {
        for (n, at) in kept.iter().enumerate() {
            let cell = row.get(*at).map_or("", String::as_str);
            out.push_str(if n > 0 { ",\"" } else { "\"" });
            out.push_str(&cell.replace('"', "\"\""));
            out.push('"');
        }
        out.push('\n');
    };
    line(columns);
    rows.iter().for_each(|row| line(row));
    out.into_bytes()
}

/// Notion does not say where the path of a file in a cell counts from. This tries
/// the top of the export, with and without the folder that everything was in.
fn from_the_top(lead: &mut Lead, folder: &str, here: impl Fn(&Lead) -> bool) {
    let Lead::File(path) = lead.clone() else {
        return;
    };
    let written = path.strip_prefix(folder).unwrap_or(&path);
    let written = written.trim_start_matches('/');
    let within = written.split_once('/').map(|(_, rest)| rest);
    let all = [Some(written), within].into_iter().flatten();
    let mut all = all.map(|path| Lead::File(path.to_owned()));
    if let Some(found) = all.find(|lead| here(lead)) {
        *lead = found;
    }
}

/// Makes a table and fills it. `None` if a table here cannot hold it, and then it
/// is a file. `here` knows what of the export comes along.
pub(super) async fn make(
    work: &Work<'_>,
    folder: &NodeId,
    item: &Item,
    here: impl Fn(&Lead) -> bool,
) -> Did<Option<Table>> {
    let hand = work.hand;
    let (_, name) = item.split();
    let shown = name_or(name_and_id(super::stem(name).0).0, "Table");
    let source = work.export.nth(item.archive)?;
    let formats = &work.export.formats;
    let read = formats.notion_table(source, item.entry, item.path.clone());
    let mut read = match read.await.map_err(End::from) {
        Ok(read) => read,
        Err(end) if only_this(&end) => return Ok(None),
        Err(end) => return Err(end),
    };
    let node = hand.node(&["item", &item.path])?;
    let input = json!({ "template": "empty" });
    hand.make(node.clone(), folder, &shown, "table", input)
        .await?;
    // A column leads somewhere if any of it is here. Paths have to be right in
    // every row, or it was only text that looks like one.
    let mut leading = std::mem::take(&mut read.leading);
    let folder = item.split().0;
    for column in leading.iter_mut().filter(|column| column.files) {
        for lead in column.cells.values_mut().flatten() {
            if !here(lead) {
                from_the_top(lead, folder, &here);
            }
        }
    }
    leading.retain(|column| {
        let mut all = column.cells.values().flatten();
        match column.files {
            true => all.all(&here),
            false => all.any(&here),
        }
    });
    let mut table = Table {
        node,
        rows: Vec::new(),
        leading,
        refused: 0,
        read,
    };
    match table.fill(work).await {
        Ok(()) => Ok(Some(table)),
        Err(End::Core(Error::BadInput { .. })) => {
            let trash = op::Trash {
                r#ref: table.node.clone().into(),
                base: None,
            };
            hand.step(&format!("odd-{}", table.node), trash).await?;
            Ok(None)
        }
        Err(end) => Err(end),
    }
}

impl Table {
    /// The names of the columns, for reading the pages of its rows.
    pub fn columns(&self) -> &[String] {
        &self.read.columns
    }

    async fn fill(&mut self, work: &Work<'_>) -> Did<()> {
        let (hand, node, read) = (work.hand, &self.node, &self.read);
        let Some(title) = read.columns.first().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        // Then another column can be called Title.
        let named = json!({ "name": title });
        let step = format!("title-{node}");
        let field = Some("title".to_owned());
        hand.act_on(&step, node, "change_field", field, named)
            .await?;
        let leads = |at: &usize| self.leading.iter().any(|one| one.column == *at);
        let kept: Vec<usize> = (0..read.columns.len()).filter(|at| !leads(at)).collect();
        let text = csv(&read.columns, &read.rows, &kept);
        let blob = hand.upload(&text.into()).await?;
        let input = json!({ "file": blob, "delimiter": "," });
        let step = format!("read-{node}");
        let mut plan = hand.act(&step, node, "read_csv", input).await?["columns"].take();
        for (at, one) in kept.iter().zip(plan.as_array_mut().into_iter().flatten()) {
            let Some(one) = one.as_object_mut() else {
                continue;
            };
            // Notion puts the title first, whatever it is called.
            one.remove("field");
            if *at == 0 {
                one.insert("field".into(), "title".into());
            } else if let Some(dates) = read.dates.iter().find(|dates| dates.column == *at) {
                one.insert("type".into(), "date".into());
                one.insert("time".into(), dates.time.into());
                one.insert("range".into(), dates.range.into());
            }
        }
        let input = json!({ "file": blob, "delimiter": ",", "columns": plan, "with_ids": true });
        let step = format!("fill-{node}");
        let reply = hand.act(&step, node, "import_csv", input).await?;
        let rows = reply["rows"].as_array().into_iter().flatten();
        self.rows = rows.filter_map(Value::as_str).map(str::to_owned).collect();
        self.refused = reply["refused_count"].as_u64().unwrap_or(0);
        match self.rows.len() == read.rows.len() {
            true => Ok(()),
            false => Err(Error::broken("a table has other rows than its file").into()),
        }
    }

    /// Which row each page belongs to. Several rows can have one name, such as a
    /// meeting every week. Then the values at the top of the page decide.
    pub fn rows_of(&self, pages: &[Option<Page>]) -> Vec<Option<&str>> {
        let mut named: BTreeMap<&str, (Vec<usize>, Vec<usize>)> = BTreeMap::new();
        for (row, name) in self.read.names.iter().enumerate() {
            named.entry(name).or_default().1.push(row);
        }
        for (n, page) in pages.iter().enumerate() {
            if let Some(page) = page {
                named.entry(&page.called).or_default().0.push(n);
            }
        }
        let mut found = vec![None; pages.len()];
        let (mut lone, mut free) = (Vec::new(), Vec::new());
        for (name, (pages_here, rows)) in named {
            let left = self.pair(pages, &pages_here, rows, 0, &mut found);
            if name.is_empty() {
                free = left;
            }
            lone.extend(pages_here.into_iter().filter(|n| found[*n].is_none()));
        }
        // One without a name has nothing in the table, and on its page a word such
        // as "Untitled", in whatever language.
        lone.sort_unstable();
        self.pair(pages, &lone, free, 1, &mut found);
        let id = |row: Option<usize>| row.and_then(|row| self.rows.get(row)).map(String::as_str);
        found.into_iter().map(id).collect()
    }

    /// Gives each page the row that is most like it, and says which rows are left.
    /// At least so many values have to be the same.
    fn pair(
        &self,
        pages: &[Option<Page>],
        some: &[usize],
        mut rows: Vec<usize>,
        least: usize,
        found: &mut [Option<usize>],
    ) -> Vec<usize> {
        rows.sort_unstable();
        let few = some.len().saturating_mul(rows.len()) <= PAIRS;
        if least > 0 && !few {
            return rows;
        }
        let compare = few && (least > 0 || some.len() > 1 || rows.len() > 1);
        for n in some {
            let Some(page) = pages[*n].as_ref() else {
                continue;
            };
            let mut best: Option<(usize, usize)> = None;
            for (at, row) in rows.iter().enumerate() {
                let same = if compare { self.same(page, *row) } else { 0 };
                if same >= least && best.is_none_or(|(most, _)| same > most) {
                    best = Some((same, at));
                }
                if !compare || same == page.values.len() {
                    break;
                }
            }
            if let Some((same, at)) = best
                && (least == 0 || same == page.values.len())
            {
                found[*n] = Some(rows.remove(at));
            }
        }
        rows
    }

    /// How many values of a page are those of a row.
    fn same(&self, page: &Page, row: usize) -> usize {
        let cells = &self.read.rows[row];
        let same = page.values.iter().filter(|(name, value)| {
            let at = self.read.columns.iter().position(|one| one == name);
            let cell = at
                .and_then(|at| cells.get(at))
                .map_or("", |cell| cell.trim());
            cell == value || notion::normal(cell) == *value
        });
        same.count()
    }
}

/// A row and what it leads to, as refs.
type Pairs = BTreeSet<(Ref, Ref)>;

/// Adds the columns that lead somewhere, now that everything has its place. Gives
/// how many of the things in them did not come along.
pub(super) async fn lead(
    work: &Work<'_>,
    tables: &BTreeMap<usize, Table>,
    places: &Places,
) -> Did<u64> {
    let mut nowhere = 0;
    // What was made, to find the other side of a relation: the table it is in, the
    // one it leads to, its field there, and its pairs.
    let mut made: Vec<(NodeId, NodeId, String, Pairs)> = Vec::new();
    for table in tables.values() {
        for column in &table.leading {
            work.go_on()?;
            let mut cells: Vec<(usize, Vec<&Ref>)> = Vec::new();
            for (row, leads) in &column.cells {
                let here: Vec<&Ref> = leads.iter().filter_map(|lead| places.find(lead)).collect();
                nowhere += (leads.len() - here.len()) as u64;
                cells.push((*row, here));
            }
            let all = || cells.iter().flat_map(|(_, to)| to);
            let row_in = |to: &Ref| match &to.part {
                Some(Part::Record { kind, .. }) if kind == "row" => Some(to.node.clone()),
                _ => None,
            };
            let mut others: BTreeSet<_> = all().map(|to| row_in(to)).collect();
            let other = match others.len() {
                1 => others.pop_first().flatten(),
                _ => None,
            };
            let own = |row: usize| Ref::record(table.node.clone(), "row", &table.rows[row]);
            let pairs: Pairs = cells
                .iter()
                .flat_map(|(row, to)| to.iter().map(|to| (own(*row), (*to).clone())))
                .collect();
            let name = &table.read.columns[column.column];
            let mut field = json!({ "name": name, "type": "link" });
            // Notion writes a relation down on both sides. Then one of them shows
            // the other, and changing one changes both.
            let mut mirror = false;
            if let Some(other) = &other {
                field["type"] = "relation".into();
                field["many"] = true.into();
                if *other != table.node {
                    field["to"] = format!("node:{other}").into();
                    let back = made.iter().find(|(from, to, _, theirs)| {
                        let turned = || theirs.iter().map(|(a, b)| (b, a));
                        from == other
                            && *to == table.node
                            && theirs.len() == pairs.len()
                            && turned().all(|(a, b)| pairs.contains(&(a.clone(), b.clone())))
                    });
                    if let Some((_, _, back, _)) = back {
                        field["back"] = back.clone().into();
                        mirror = true;
                    }
                }
            }
            let step = format!("column-{}-{}", table.node, column.column);
            let before = &table.read.columns[column.column - 1];
            let reply = add(work, &step, &table.node, field, before).await?;
            let id = reply["id"].as_str().unwrap_or(name).to_owned();
            if mirror {
                continue;
            }
            let inside = other.as_ref() == Some(&table.node);
            for (n, some) in cells.chunks(STEP).enumerate() {
                let cells = some.iter().filter_map(|(row, to)| {
                    let mine = own(*row);
                    let to = to.iter().filter(|to| ***to != mine);
                    let to: Vec<String> = to
                        .map(|to| match &to.part {
                            Some(Part::Record { id, .. }) if inside => id.clone(),
                            _ => to.to_string(),
                        })
                        .collect();
                    let mut set = serde_json::Map::new();
                    let some = !to.is_empty();
                    set.insert(id.clone(), to.into());
                    some.then(|| json!({ "row": table.rows[*row], "set": set }))
                });
                let cells: Vec<Value> = cells.collect();
                if !cells.is_empty() {
                    let step = format!("{step}-{n}");
                    let input = json!({ "cells": cells });
                    work.hand.act(&step, &table.node, "change", input).await?;
                }
            }
            if let Some(other) = other {
                made.push((table.node.clone(), other, id, pairs));
            }
        }
    }
    Ok(nowhere)
}

/// Adds a column right after another one, or at the end if that has a new name.
async fn add(
    work: &Work<'_>,
    step: &str,
    table: &NodeId,
    mut field: Value,
    before: &str,
) -> Did<Value> {
    let name = field["name"].as_str().unwrap_or_default().to_owned();
    field["after"] = before.into();
    match work.hand.act(step, table, "add_field", field.clone()).await {
        Err(Error::BadInput { .. }) => {}
        done => return Ok(done?),
    }
    // Two that only differ in the size of their letters are one name here.
    if let Some(field) = field.as_object_mut() {
        field.remove("after");
        field.insert("name".into(), format!("{name} (link)").into());
    }
    let step = format!("{step}-again");
    Ok(work.hand.act(&step, table, "add_field", field).await?)
}
