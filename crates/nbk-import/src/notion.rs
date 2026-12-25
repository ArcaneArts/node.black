//! Notion: pages become notes in folders, and databases tables. What a row says
//! on its own page is the text of that row.
//!
//! Links are the reason for the order. A page can lead to any other page, table or
//! row, so what those become is known before the first text is written: a node has
//! an ID that follows from its path, and rows get theirs when their table is
//! filled, which happens first.

use crate::hand::Contents;
use crate::jobs::count;
use crate::plant::{Folders, Item, UNREADABLE, only_this, take_out};
use crate::work::{Did, End, Export, Found, Work, name_or, part};
use nbk_core::{Error, ImportLeft, NodeId, Ref, op};
use nbk_driver::{Query, Value, json};
use nbk_formats::Error as Unreadable;
use nbk_formats::export::notion::{LED, Lead, Page, Wanted, is_part, name_and_id};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) const NAME: &str = "Notion";
/// How many pages are read in one go.
const STEP: usize = 50;
/// With more than this at the top, they are chosen all together.
const PARTS: usize = 200;
/// The one part there is then.
const ALL: &str = "everything";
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

impl Plan {
    /// Puts a list of files in order. `.html` says that this is another kind of
    /// export.
    fn new(mut items: Vec<Item>) -> Did<Self> {
        // `Export-0123…/` around everything, if there is such a folder.
        let around: BTreeSet<_> = items.iter().map(|item| item.first().to_owned()).collect();
        if let [one] = &around.into_iter().collect::<Vec<_>>()[..]
            && one.starts_with("Export")
            && items.iter().all(|item| item.path.contains('/'))
        {
            for item in &mut items {
                item.path = item.path[one.len() + 1..].to_owned();
            }
        }
        items.retain(|item| item.path != "index.html" && !item.path.starts_with("__MACOSX"));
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
            path: entry.path,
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
    let words = ["pages", "pages of rows", "tables", "files"];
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

/// The first line of a CSV file, cell by cell.
fn columns(csv: &str) -> Vec<String> {
    let (mut out, mut cell, mut quoted) = (Vec::new(), String::new(), false);
    let mut all = csv.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '"' if quoted && all.peek() == Some(&'"') => {
                all.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cell)),
            '\n' if !quoted => break,
            c => cell.push(c),
        }
    }
    out.push(cell);
    out.iter().map(|cell| cell.trim().to_owned()).collect()
}

/// A title as both sides write it.
fn title(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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

/// A table that was made, and where its rows are.
struct Table {
    node: NodeId,
    columns: Vec<String>,
}

/// Makes a table and fills it. `None` if a table here cannot hold it, and then it
/// is a file.
async fn table(work: &Work<'_>, folder: &NodeId, item: &Item) -> Did<Option<Table>> {
    let hand = work.hand;
    let (_, name) = item.split();
    let shown = name_or(name_and_id(stem(name).0).0, "Table");
    let source = work.export.nth(item.archive)?;
    let csv = work.export.formats.notion_table(source, item.entry).await;
    let csv = match csv.map_err(End::from) {
        Ok(csv) => csv,
        Err(end) if only_this(&end) => return Ok(None),
        Err(end) => return Err(end),
    };
    let node = hand.node(&["item", &item.path])?;
    let input = json!({ "template": "empty" });
    hand.make(node.clone(), folder, &shown, "table", input)
        .await?;
    let columns = columns(&csv);
    // Only names of columns: a table that nobody wrote in.
    if csv.trim().lines().count() > 1 {
        let step = format!("fill-{node}");
        let input = json!({ "text": csv });
        match hand.act(&step, &node, "import_csv", input).await {
            Ok(_) => {}
            Err(Error::BadInput { .. }) => {
                let trash = op::Trash {
                    r#ref: node.clone().into(),
                    base: None,
                };
                hand.step(&format!("odd-{node}"), trash).await?;
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some(Table { node, columns }))
}

/// The rows of a table by their title, in order.
async fn rows(work: &Work<'_>, table: &NodeId) -> Did<BTreeMap<String, VecDeque<String>>> {
    let mut out: BTreeMap<String, VecDeque<String>> = BTreeMap::new();
    let mut query = Query::of("row", 500).up("pos");
    loop {
        let ask = op::Records {
            r#ref: table.clone().into(),
            query: query.clone(),
        };
        let page = work.hand.look(ask).await?.items;
        query.after = page.last().map(|last| query.place(last));
        let full = page.len() == query.limit;
        for row in page {
            out.entry(title(row.text("title")))
                .or_default()
                .push_back(row.id);
        }
        if !full {
            return Ok(out);
        }
    }
}

/// Where everything is now, by its path in the export and by its ID at Notion.
#[derive(Default)]
struct Places {
    paths: BTreeMap<String, String>,
    ids: BTreeMap<String, String>,
}

impl Places {
    fn add(&mut self, path: &str, to: &Ref) {
        self.paths.insert(path.to_owned(), to.to_string());
        let name = path.rsplit('/').next().unwrap_or_default();
        if let (_, Some(id)) = name_and_id(stem(name).0) {
            self.ids.insert(id.to_ascii_lowercase(), to.to_string());
        }
        // A link leads to one of the two, whichever Notion took.
        if let Some(path) = path.strip_suffix("_all.csv") {
            self.paths.insert(format!("{path}.csv"), to.to_string());
        }
    }

    /// Puts the real places into a text. A link to something that did not come
    /// along is only its words.
    fn lead(&self, page: &Page, mark: &str) -> String {
        let start = format!("]({LED}{mark}-");
        let mut out = String::with_capacity(page.text.len());
        let mut rest = page.text.as_str();
        while let Some((before, after)) = rest.split_once(&start) {
            let Some((number, after)) = after.split_once(')') else {
                break;
            };
            out += before;
            rest = after;
            let lead = number.parse::<usize>().ok();
            let to = match lead.and_then(|n| page.links.get(n)) {
                Some(Lead::File(path)) => self.paths.get(path).cloned(),
                Some(Lead::Page { id, address }) => {
                    let here = self.ids.get(&id.to_ascii_lowercase()).cloned();
                    here.or_else(|| Some(format!("<{address}>")))
                }
                None => None,
            };
            match to {
                Some(to) => out += &format!("]({to})"),
                None => without_link(&mut out),
            }
        }
        out + rest
    }
}

/// Takes away the bracket that a link began with. What was written up to here ends
/// with its words.
fn without_link(out: &mut String) {
    let mut depth = 0;
    let bytes = out.as_bytes();
    for at in (0..bytes.len()).rev() {
        let escaped = at > 0 && bytes[at - 1] == b'\\';
        match bytes[at] {
            b']' if !escaped => depth += 1,
            b'[' if !escaped && depth > 0 => depth -= 1,
            b'[' if !escaped => {
                out.remove(at);
                if at > 0 && out.as_bytes()[at - 1] == b'!' {
                    out.remove(at - 1);
                }
                return;
            }
            _ => {}
        }
    }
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
    for (n, item) in plan.of(Is::Table).filter(|(_, item)| wants(item)) {
        work.go_on()?;
        let folder = folders.at(item.split().0).await?;
        match table(work, &folder, item).await? {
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
        let mut rows = rows(work, &table.node).await?;
        let asked = pages.iter().map(|page| wanted(*page, &table.columns));
        let read = read(work, asked.collect(), &mark).await?;
        for (page, read) in pages.iter().zip(read) {
            // Notion shortens names of files, so the title on the page counts.
            let row = read.and_then(|read| rows.get_mut(&title(&read.title))?.pop_front());
            match row {
                None => drop(loose.insert(*page)),
                Some(row) => {
                    let to = Ref::record(table.node.clone(), "row", &row);
                    places.add(&plan.items[*page].0.path, &to);
                    pages_of.entry(*n).or_default().push((*page, row));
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

    // What rows say.
    for (n, pages) in &pages_of {
        let table = &tables[n];
        for (step, some) in pages.chunks(STEP).enumerate() {
            let asked = some.iter().map(|(page, _)| wanted(*page, &table.columns));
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
                    (Is::Page, Some(page)) => {
                        Ok(Contents::Bytes(places.lead(&page, &mark).into_bytes()))
                    }
                    _ => take_out(work, item).await,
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
                hand.put(node, &folder, &name, contents).await?;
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
    fn a_line_of_a_table() {
        let csv = "Name,\"Who, when\",\"a \"\"b\"\"\"\nx,y,z";
        assert_eq!(columns(csv), ["Name", "Who, when", "a \"b\""]);
        assert_eq!(columns(""), [""]);
    }

    #[test]
    fn links_lead_to_what_came_along() {
        let mut places = Places::default();
        let node: NodeId = "n1".parse().unwrap();
        places.add(&format!("Home/Tasks {A}_all.csv"), &node.clone().into());
        places.add(&format!("Plan {B}.md"), &Ref::record(node, "row", "r1"));
        let page = Page {
            text: "[t](led-m-0) ![pic [x] \\]](led-m-1) [p](led-m-2) [q](led-m-3) [r](led-m-9)"
                .into(),
            links: vec![
                Lead::File(format!("Home/Tasks {A}.csv")),
                Lead::File("gone.png".into()),
                Lead::Page {
                    id: B.into(),
                    address: "https://www.notion.so/x".into(),
                },
                Lead::Page {
                    id: "0".repeat(32),
                    address: "https://www.notion.so/y".into(),
                },
            ],
            ..Page::default()
        };
        let expected =
            "[t](node:n1) pic [x] \\] [p](node:n1#row/r1) [q](<https://www.notion.so/y>) r";
        assert_eq!(places.lead(&page, "m"), expected);
    }
}
