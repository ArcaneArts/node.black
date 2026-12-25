//! Notion: pages become notes in folders, and databases tables. What a row says
//! on its own page is the text of that row.
//!
//! Links are the reason for the order. A page can lead to any other page, table or
//! row, so what those become is known before the first text is written: a node has
//! an ID that follows from its path, and rows get theirs when their table is
//! filled, which happens first.

mod places;
mod tables;

use crate::jobs::count;
use crate::plant::{Folders, Item, UNREADABLE, only_this, take_out};
use crate::work::{Did, End, Export, Found, Work, name_or, part};
use nbk_core::{Error, ImportLeft, Ref};
use nbk_driver::{Value, json};
use nbk_formats::Error as Unreadable;
use nbk_formats::export::notion::{Lead, Page, Wanted, is_part, name_and_id};
use places::Places;
use std::collections::{BTreeMap, BTreeSet};
use tables::Table;

pub(crate) const NAME: &str = "Notion";
/// How many pages are read in one go.
const STEP: usize = 50;
/// With more than this at the top, they are chosen all together.
const PARTS: usize = 200;
/// The one part there is then.
const ALL: &str = "everything";
/// What columns led to and did not come along.
const NOWHERE: (&str, &str) = (
    "links in tables to things that are not in the file",
    "Notion only gave their names, or they stay out.",
);
/// Values that did not fit what the rest of their column is.
const REFUSED: (&str, &str) = (
    "values that do not fit their column",
    "The rest of the column is something else, such as a date.",
);
/// Tables that a table here cannot hold.
const ODD: (&str, &str) = (
    "tables that stay a CSV file",
    "They could not be read as a table. The file is there.",
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Page,
    Table,
    File,
}

/// Everything in an export, and what each thing is.
struct Plan {
    items: Vec<(Item, Is)>,
    /// The table whose row a page belongs to.
    row_of: BTreeMap<usize, usize>,
    /// The folders next to a table with the pages of its rows, by the table.
    beside: BTreeMap<String, usize>,
}

/// The name without its ending, and the ending.
fn stem(name: &str) -> (&str, &str) {
    match name.rsplit_once('.') {
        Some((stem, ending)) if !stem.is_empty() => (stem, ending),
        _ => (name, ""),
    }
}

/// A path without the IDs and the ending of the last name, to see what belongs
/// together. Folders come with the ID or without it.
fn bare(path: &str) -> String {
    let parts = path.split('/').map(|part| name_and_id(part).0);
    parts.collect::<Vec<_>>().join("/")
}

/// What a thing at the top is called, for choosing.
fn key(item: &Item) -> String {
    let first = item.first();
    let first = match item.path.contains('/') {
        true => first,
        false => stem(first).0,
    };
    name_and_id(first).0.to_owned()
}

/// What of an export comes along, by the paths and IDs that something can lead to.
struct Known {
    paths: BTreeSet<String>,
    ids: BTreeSet<String>,
}

impl Known {
    fn new<'a>(items: impl Iterator<Item = &'a Item>) -> Self {
        let (mut paths, mut ids) = (BTreeSet::new(), BTreeSet::new());
        for item in items {
            let id = name_and_id(stem(item.split().1).0).1;
            ids.extend(id.map(str::to_ascii_lowercase));
            paths.insert(item.path.clone());
        }
        Self { paths, ids }
    }

    fn has(&self, lead: &Lead) -> bool {
        match lead {
            Lead::Page { id, .. } => self.ids.contains(&id.to_ascii_lowercase()),
            Lead::File(path) => {
                let id = || name_and_id(stem(path.rsplit('/').next()?).0).1;
                let known = |id: &str| self.ids.contains(&id.to_ascii_lowercase());
                self.paths.contains(path) || id().is_some_and(known)
            }
        }
    }
}

/// The folder that everything is in, if there is one.
fn around(items: &[Item]) -> Option<String> {
    let one = items.first()?.path.split_once('/')?.0;
    let within = |item: &Item| item.path.split_once('/').is_some_and(|(it, _)| it == one);
    items.iter().all(within).then(|| one.to_owned())
}

impl Plan {
    /// Puts a list of files in order. `.html` says that this is another kind of
    /// export.
    fn new(mut items: Vec<Item>) -> Did<Self> {
        items.retain(|item| !item.path.starts_with("__MACOSX"));
        // `Export-0123…/` around everything, and then `Private & Shared/` or the
        // name of a team space, if there are such folders.
        for round in 0..2 {
            // A list of all pages, for looking at in a browser.
            items.retain(|item| item.path != "index.html");
            let Some(one) = around(&items) else {
                break;
            };
            let ours = one.starts_with("Export");
            if name_and_id(&one).1.is_some() || (round > 0 && ours) {
                break;
            }
            for item in &mut items {
                item.path = item.path[one.len() + 1..].to_owned();
            }
        }
        items.sort_by(|a, b| a.path.cmp(&b.path));
        items.dedup_by(|a, b| a.path == b.path);
        let whole: BTreeSet<String> = items
            .iter()
            .filter_map(|item| item.path.strip_suffix("_all.csv").map(str::to_owned))
            .collect();
        let sort = |item: &Item| {
            let (_, name) = item.split();
            let (stem, ending) = stem(name);
            match ending.to_ascii_lowercase().as_str() {
                "md" => Is::Page,
                "csv" if name_and_id(stem).1.is_some() => Is::Table,
                _ => Is::File,
            }
        };
        let mut all: Vec<_> = items.into_iter().map(|item| (sort(&item), item)).collect();
        // One is what a view shows, and the other one everything.
        all.retain(|(is, item)| {
            let one = item.path.strip_suffix(".csv");
            *is != Is::Table || one.is_none_or(|one| !whole.contains(one))
        });
        let pages = all.iter().any(|(is, _)| *is != Is::File);
        let html = |item: &Item| {
            let (stem, ending) = stem(item.split().1);
            ending == "html" && name_and_id(stem).1.is_some()
        };
        if !pages && all.iter().any(|(_, item)| html(item)) {
            let what = "Notion as HTML. Choose “Markdown & CSV” there, because this";
            return Err(Unreadable::unsupported(what).into());
        }
        let items: Vec<(Item, Is)> = all.into_iter().map(|(is, item)| (item, is)).collect();
        let beside: BTreeMap<String, usize> = items
            .iter()
            .enumerate()
            .filter(|(_, (_, is))| *is == Is::Table)
            .map(|(n, (item, _))| (bare(stem(&item.path).0), n))
            .collect();
        let row_of = items
            .iter()
            .enumerate()
            .filter(|(_, (_, is))| *is == Is::Page)
            .filter_map(|(n, (item, _))| Some((n, *beside.get(&bare(item.split().0))?)))
            .collect();
        Ok(Self {
            items,
            row_of,
            beside,
        })
    }

    /// What a folder is called. The one beside a table has another name than the
    /// table.
    fn folder(&self, path: &str) -> String {
        let name = path.rsplit('/').next().unwrap_or_default();
        let name = name_and_id(name).0;
        match self.beside.contains_key(&bare(path)) {
            true => format!("{name}, files"),
            false => name.to_owned(),
        }
    }

    fn of(&self, what: Is) -> impl Iterator<Item = (usize, &Item)> {
        let all = self.items.iter().enumerate();
        all.filter(move |(_, (_, is))| *is == what)
            .map(|(n, (item, _))| (n, item))
    }

    /// The part something belongs to.
    fn part(&self, item: &Item, all: bool) -> String {
        if all { ALL.into() } else { key(item) }
    }
}

/// Everything that is in the export, whether or not it is packed twice.
async fn list(export: &Export) -> Did<(Vec<Item>, bool)> {
    let (mut out, mut cut) = (Vec::new(), false);
    for archive in 0..export.count() {
        let listing = export.formats.export_files(export.nth(archive)?).await?;
        cut |= listing.cut;
        let files = listing.entries.into_iter().filter(|entry| !entry.folder);
        out.extend(files.map(|entry| Item {
            archive,
            entry: entry.index,
            whole: entry.path.clone(),
            path: entry.path,
            bytes: entry.bytes,
        }));
    }
    Ok((out, cut))
}

/// The parts of an export that are packed once more, by their numbers in the zip.
pub(crate) async fn packed(export: &Export) -> Did<Vec<Item>> {
    let (all, _) = list(export).await?;
    Ok(all.into_iter().filter(|it| is_part(&it.path)).collect())
}

pub(crate) async fn look(export: &Export) -> Did<Found> {
    let (items, cut) = list(export).await?;
    let plan = Plan::new(items)?;
    let mut parts: BTreeMap<String, [u64; 4]> = BTreeMap::new();
    let keys: BTreeSet<_> = plan.items.iter().map(|(item, _)| key(item)).collect();
    let all = keys.len() > PARTS;
    for (n, (item, is)) in plan.items.iter().enumerate() {
        let counts = parts.entry(plan.part(item, all)).or_default();
        let at = match is {
            Is::Page if plan.row_of.contains_key(&n) => 1,
            Is::Page => 0,
            Is::Table => 2,
            Is::File => 3,
        };
        counts[at] += 1;
    }
    let words = ["pages", "rows with a page", "tables", "files"];
    let holds = |counts: &[u64; 4]| {
        let all = words.iter().zip(counts);
        all.filter(|(_, n)| **n > 0)
            .map(|(what, n)| count(what, *n))
            .collect::<Vec<_>>()
    };
    let mut sum = [0; 4];
    let parts = parts.into_iter().map(|(name, counts)| {
        for (sum, n) in sum.iter_mut().zip(&counts) {
            *sum += n;
        }
        let shown = if name.is_empty() {
            "Without a name"
        } else {
            &name
        };
        let kind = match counts {
            [0, _, 1, 0] => "table",
            [1, 0, 0, 0] => "note",
            _ => "folder",
        };
        let mut one = part(&name, shown, kind, counts.iter().sum());
        one.holds = holds(&counts);
        one
    });
    let parts = parts.collect();
    let mut left = vec![ImportLeft {
        what: "comments, history and who wrote what".into(),
        count: None,
        why: "Notion does not put them in this kind of file.".into(),
    }];
    if cut {
        left.push(ImportLeft {
            what: "the end of the file".into(),
            count: None,
            why: "It has more files in it than can be read in one go.".into(),
        });
    }
    Ok(Found {
        service: NAME,
        name: NAME.into(),
        holds: holds(&sum),
        parts,
        left,
    })
}

/// Reads some pages, a few in each process. One that cannot be read is `None`.
async fn read(work: &Work<'_>, wanted: Vec<(usize, Wanted)>, mark: &str) -> Did<Vec<Option<Page>>> {
    let mut out = Vec::new();
    while out.len() < wanted.len() {
        work.go_on()?;
        let rest = &wanted[out.len()..];
        let archive = rest[0].0;
        let some = rest.iter().take_while(|(of, _)| *of == archive);
        let some: Vec<_> = some.take(STEP).map(|(_, one)| one.clone()).collect();
        let source = work.export.nth(archive)?;
        let formats = &work.export.formats;
        let read = formats.notion_pages(source, some, mark.to_owned()).await?;
        if read.is_empty() {
            return Err(Error::broken("the reader gave no page").into());
        }
        out.extend(read.into_iter().map(Result::ok));
    }
    Ok(out)
}

pub(crate) async fn bring(work: &Work<'_>) -> Did<()> {
    let hand = work.hand;
    let job = work.job()?;
    let (items, _) = list(work.export).await?;
    let plan = Plan::new(items)?;
    let on: BTreeSet<&str> = job
        .import
        .parts
        .iter()
        .filter(|p| p.on)
        .map(|p| p.id.as_str())
        .collect();
    let all = job.import.parts.iter().any(|part| part.id == ALL);
    let wants = |item: &Item| on.contains(plan.part(item, all).as_str());
    let mark = hand.id(&["mark"]);
    let mut folders = Folders::new(work, hand.node(&["top"])?, |path| plan.folder(path));
    let mut done: BTreeMap<String, u64> = BTreeMap::new();
    let (mut odd, mut lost) = (0, 0);
    let mut places = Places::default();

    // Tables first, because their rows get their IDs only then.
    let mut tables: BTreeMap<usize, Table> = BTreeMap::new();
    let mut as_files: BTreeSet<usize> = BTreeSet::new();
    let known = Known::new(
        plan.items
            .iter()
            .map(|(item, _)| item)
            .filter(|it| wants(it)),
    );
    for (n, item) in plan.of(Is::Table).filter(|(_, item)| wants(item)) {
        work.go_on()?;
        let folder = folders.at(item.split().0).await?;
        match tables::make(work, &folder, item, |lead| known.has(lead)).await? {
            None => {
                odd += 1;
                as_files.insert(n);
            }
            Some(table) => {
                places.add(&item.path, &table.node.clone().into());
                *done.entry(plan.part(item, all)).or_default() += 1;
                tables.insert(n, table);
            }
        }
    }
    // The page of each row, by the number of the table: the page and the row.
    let mut pages_of: BTreeMap<usize, Vec<(usize, String)>> = BTreeMap::new();
    let mut loose: BTreeSet<usize> = BTreeSet::new();
    let mut waiting: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (page, table) in &plan.row_of {
        if wants(&plan.items[*page].0) {
            waiting.entry(*table).or_default().push(*page);
        }
    }
    let wanted = |page: usize, columns: &[String]| {
        let item = &plan.items[page].0;
        let wanted = Wanted {
            entry: item.entry,
            path: item.path.clone(),
            columns: columns.to_vec(),
        };
        (item.archive, wanted)
    };
    for (n, pages) in &waiting {
        let Some(table) = tables.get(n) else {
            loose.extend(pages);
            continue;
        };
        let asked = pages.iter().map(|page| wanted(*page, table.columns()));
        let mut read = read(work, asked.collect(), &mark).await?;
        // Only what tells the pages apart, or all their texts would be in memory.
        for page in read.iter_mut().flatten() {
            (page.text, page.links) = (String::new(), Vec::new());
        }
        for (page, row) in pages.iter().zip(table.rows_of(&read)) {
            match row {
                None => drop(loose.insert(*page)),
                Some(row) => {
                    let to = Ref::record(table.node.clone(), "row", row);
                    places.add(&plan.items[*page].0.path, &to);
                    pages_of
                        .entry(*n)
                        .or_default()
                        .push((*page, row.to_owned()));
                }
            }
        }
    }

    // Everything else has its ID already.
    let is_row = |n: usize| plan.row_of.contains_key(&n) && !loose.contains(&n);
    let rest: Vec<usize> = (0..plan.items.len())
        .filter(|n| wants(&plan.items[*n].0) && !tables.contains_key(n) && !is_row(*n))
        .collect();
    for n in &rest {
        let item = &plan.items[*n].0;
        let of = if as_files.contains(n) { "file" } else { "item" };
        let node = hand.node(&[of, &item.path])?;
        places.add(&item.path, &node.into());
    }

    let nowhere = tables::lead(work, &tables, &places).await?;
    let refused = tables.values().map(|table| table.refused).sum();

    // What rows say.
    for (n, pages) in &pages_of {
        let table = &tables[n];
        for (step, some) in pages.chunks(STEP).enumerate() {
            let asked = some.iter().map(|(page, _)| wanted(*page, table.columns()));
            let read = read(work, asked.collect(), &mark).await?;
            let cells = some.iter().zip(read).filter_map(|((_, row), read)| {
                let text = places.lead(&read?, &mark);
                (!text.trim().is_empty()).then(|| json!({ "row": row, "set": { "text": text } }))
            });
            let cells: Vec<Value> = cells.collect();
            if !cells.is_empty() {
                let step = format!("say-{}-{step}", table.node);
                let input = json!({ "cells": cells });
                hand.act(&step, &table.node, "change", input).await?;
            }
            let part = plan.part(&plan.items[some[0].0].0, all);
            let count = done.entry(part.clone()).or_default();
            *count += some.len() as u64;
            work.done(&part, *count, Value::Null, &[])?;
        }
    }

    // Pages and files, a few at a time.
    let from = job.at.get("place").and_then(Value::as_u64).unwrap_or(0) as usize;
    for (step, some) in rest.chunks(STEP).enumerate() {
        work.go_on()?;
        let of = |n: &usize| plan.part(&plan.items[*n].0, all);
        if step * STEP >= from {
            let pages: Vec<usize> = some
                .iter()
                .filter(|n| plan.items[**n].1 == Is::Page)
                .copied()
                .collect();
            let asked = pages.iter().map(|page| wanted(*page, &[]));
            let read = read(work, asked.collect(), &mark).await?;
            let mut texts: BTreeMap<usize, Page> = pages
                .into_iter()
                .zip(read)
                .filter_map(|(page, read)| Some((page, read?)))
                .collect();
            for n in some {
                let (item, is) = &plan.items[*n];
                let (folder, name) = item.split();
                let (stem, ending) = stem(name);
                let bare = name_and_id(stem).0;
                let contents = match (is, texts.remove(n)) {
                    (Is::Page, Some(page)) => Ok(places.lead(&page, &mark).into_bytes().into()),
                    _ => take_out(work.export, item).await,
                };
                let contents = match contents {
                    Ok(contents) => contents,
                    Err(end) if only_this(&end) => {
                        lost += 1;
                        continue;
                    }
                    Err(end) => return Err(end),
                };
                let folder = folders.at(folder).await?;
                let kind = if as_files.contains(n) { "file" } else { "item" };
                let node = hand.node(&[kind, &item.path])?;
                let name = match ending {
                    "" => name_or(bare, "File"),
                    ending => name_or(&format!("{bare}.{ending}"), &format!("Page.{ending}")),
                };
                match hand
                    .put(node, &folder, &name, contents)
                    .await
                    .map_err(End::from)
                {
                    Ok(_) => {}
                    Err(end) if only_this(&end) => lost += 1,
                    Err(end) => return Err(end),
                }
            }
        }
        for n in some {
            *done.entry(of(n)).or_default() += 1;
        }
        let parts: BTreeSet<String> = some.iter().map(of).collect();
        for part in parts {
            work.done(&part, done[&part], Value::Null, &[])?;
        }
        work.mark("place", json!(step * STEP + some.len()))?;
    }
    work.it.jobs.change(work.id, |job| {
        job.leave(ODD.0, odd, ODD.1);
        job.leave(UNREADABLE.0, lost, UNREADABLE.1);
        job.leave(NOWHERE.0, nowhere, NOWHERE.1);
        job.leave(REFUSED.0, refused, REFUSED.1);
        let out = job.import.parts.iter().filter(|part| !part.on).count();
        job.leave("things at the top", out as u64, "That was your choice.");
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0123456789abcdef0123456789abcdef";
    const B: &str = "fedcba9876543210fedcba9876543210";

    fn items(paths: &[&str]) -> Vec<Item> {
        let one = |(entry, path): (usize, &&str)| Item {
            archive: 0,
            entry,
            path: path.replace('A', A).replace('B', B),
            whole: path.replace('A', A).replace('B', B),
            bytes: 0,
        };
        paths.iter().enumerate().map(one).collect()
    }

    #[test]
    fn what_belongs_together() {
        let plan = Plan::new(items(&[
            "Export-1/index.html",
            "Export-1/Home A.md",
            "Export-1/Home/Tasks B.csv",
            "Export-1/Home/Tasks B_all.csv",
            "Export-1/Home/Tasks/Sand it A.md",
            "Export-1/Home/Tasks/Sand it/hull.png",
            "Export-1/Home/prices.csv",
        ]))
        .unwrap_or_else(|_| panic!("a plan"));
        let is = |path: &str| {
            plan.items
                .iter()
                .find(|(item, _)| item.path.contains(path))
                .unwrap()
                .1
        };
        assert_eq!(plan.items.len(), 5, "one of the two tables, and no index");
        assert_eq!(
            (is("Home 0"), is("_all.csv"), is("hull"), is("prices")),
            (Is::Page, Is::Table, Is::File, Is::File)
        );
        assert_eq!(plan.row_of.len(), 1);
        assert_eq!(plan.folder("Home/Tasks"), "Tasks, files");
        assert_eq!(plan.folder(&format!("Home {A}")), "Home");
        assert!(plan.items.iter().all(|(item, _)| key(item) == "Home"));
        let html = items(&["Home A.html", "Home/x.png"]);
        assert!(matches!(
            Plan::new(html),
            Err(End::File(Unreadable::Unsupported { .. }))
        ));
    }

    #[test]
    fn folders_around_everything_are_nothing() {
        for (paths, expected) in [
            (
                vec!["Export-1/Private & Shared/Home A.md", "Export-1/index.html"],
                "Home A.md",
            ),
            (
                vec!["Private & Shared/Home A.md", "Private & Shared/Home/x.png"],
                "Home A.md",
            ),
            // This one is a page that has its text somewhere else.
            (vec!["Home A/Plan B.md"], "Home A/Plan B.md"),
            (vec!["Team/Plan B.md", "Home A.md"], "Team/Plan B.md"),
        ] {
            let plan = Plan::new(items(&paths)).unwrap_or_else(|_| panic!("a plan"));
            let expected = expected.replace('A', A).replace('B', B);
            let found = plan.items.iter().any(|(item, _)| item.path == expected);
            assert!(found, "{paths:?}");
            // Where it can be read stays the same.
            let mut all = plan.items.iter();
            assert!(all.all(|(item, _)| item.whole.ends_with(&item.path)));
        }
    }
}
