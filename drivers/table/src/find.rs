//! Finding rows: filtered, sorted, in groups and with totals.
//!
//! There are two ways to do it. If the store can answer all of it, only the
//! rows on the page are read, however long the table is. Otherwise every row
//! that could match is read once. Both give the same answer, and a test
//! compares them.

use crate::field::{Field, Type};
use crate::filter::Filter;
use crate::formula::{Gives, Ready, Work, compare, needs_rows, roll};
use crate::reach::{Known, PAGE};
use crate::table::{Input, Sheet};
use crate::value::{self, Val};
use nbk_driver::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

/// Everything there is to know about what somebody wants to see.
#[derive(Debug, Clone, Default)]
pub(crate) struct Wish {
    pub filter: Option<Filter>,
    /// Any of the texts in a row has this in it. In small letters.
    pub search: String,
    /// The group first, if there is one.
    pub sort: Vec<(usize, bool)>,
    pub grouped: bool,
    pub fields: Vec<usize>,
    /// What to put below each column.
    pub totals: Vec<(usize, String)>,
    pub archived: bool,
    pub hide_subtasks: bool,
}

/// What came out.
#[derive(Debug, Default)]
pub(crate) struct Found {
    pub rows: Vec<Record>,
    pub count: u64,
    /// The value of each group, how many rows it has, and its totals.
    pub groups: Vec<(Val, u64, Vec<Val>)>,
    pub totals: Vec<Val>,
    /// Where the next page starts. Null if this was the last.
    pub next: Value,
    /// Whether every row had to be read.
    pub read_all: bool,
}

/// One stretch of the result that the store can answer by itself.
type Run = (Vec<Test>, Vec<Sort>);

impl Wish {
    fn tests(&self) -> Vec<Test> {
        let mut out = Vec::new();
        if !self.archived {
            out.push(not_archived());
        }
        if self.hide_subtasks {
            out.push(Test::only("parent", Is::Missing, Value::Null));
        }
        out
    }

    /// The stretches to read one after the other, or nothing if the store
    /// cannot do all of it. The order of choices is only known here, so each
    /// choice is a stretch of its own.
    fn runs(&self, sheet: &Sheet) -> Option<Vec<Run>> {
        let stored = |at: usize| sheet.ready[at] == Ready::Stored;
        let adds = |(at, how): &(usize, String)| {
            how == "sum" && stored(*at) && sheet.fields[*at].kind.numeric()
        };
        if !self.search.is_empty() || !self.totals.iter().all(adds) {
            return None;
        }
        let mut open: Vec<Vec<Test>> = vec![Vec::new()];
        let mut sort: Vec<Sort> = Vec::new();
        for (at, down) in &self.sort {
            let field = &sheet.fields[*at];
            let listed = sheet.gives[*at] == Gives::List || field.of_people();
            if !stored(*at) || listed {
                return None;
            }
            let key = field.key();
            let test = |is: Is, value: Value| Test::only(key, is, value);
            let mut values: Vec<Vec<Test>> = match field.kind {
                Type::Status | Type::OneOf => {
                    let each =
                        |o: &crate::field::Choice| vec![test(Is::Equal, o.id.clone().into())];
                    let mut values: Vec<_> = field.options.iter().map(each).collect();
                    // One that was removed on another device.
                    let mut lost = vec![test(Is::There, Value::Null)];
                    lost.extend(
                        field
                            .options
                            .iter()
                            .map(|o| test(Is::Not, o.id.clone().into())),
                    );
                    values.push(lost);
                    values
                }
                Type::Checkbox => vec![
                    vec![test(Is::Not, true.into())],
                    vec![test(Is::Equal, true.into())],
                ],
                _ => {
                    let sort_by = Sort {
                        field: key.to_owned(),
                        down: *down,
                        empty_last: true,
                    };
                    sort.push(sort_by);
                    continue;
                }
            };
            if !sort.is_empty() {
                return None;
            }
            if *down {
                values.reverse();
            }
            if field.kind != Type::Checkbox {
                values.push(vec![test(Is::Missing, Value::Null)]);
            }
            let both = |a: &Vec<Test>| {
                let a = a.clone();
                values.iter().map(move |b| [a.clone(), b.clone()].concat())
            };
            open = open.iter().flat_map(both).collect();
        }
        sort.push(Sort {
            field: "pos".into(),
            down: false,
            empty_last: false,
        });
        let runs = open.into_iter().map(|tests| (tests, sort.clone()));
        let runs: Vec<_> = runs.collect();
        (runs.len() <= 80).then_some(runs)
    }

    /// The rows from a place on, at most so many.
    pub(crate) async fn find(
        &self,
        cx: &Cx,
        sheet: &Sheet,
        after: &Value,
        limit: usize,
    ) -> Result<Found> {
        let (tests, rest) = match &self.filter {
            Some(filter) => filter.clone().split(sheet),
            None => (Vec::new(), None),
        };
        let mut only = self.tests();
        only.extend(tests);
        let first = after.is_null();
        match self.runs(sheet).filter(|_| rest.is_none()) {
            Some(runs) => {
                self.ask_store(cx, sheet, only, runs, after, limit, first)
                    .await
            }
            None => self.read_all(cx, sheet, only, rest, after, limit).await,
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one call, and each is needed")]
    async fn ask_store(
        &self,
        cx: &Cx,
        sheet: &Sheet,
        only: Vec<Test>,
        runs: Vec<Run>,
        after: &Value,
        limit: usize,
        first: bool,
    ) -> Result<Found> {
        let mut out = Found::default();
        // The groups come first, because they say which stretches are empty. To
        // find nothing in one, every row would have to be looked at.
        let mut empty: Vec<usize> = Vec::new();
        if first {
            self.add_up(cx, sheet, &only, &mut out).await?;
            empty = self.empty_runs(sheet, &out, runs.len());
        } else {
            let known = after["empty"].as_array().into_iter().flatten();
            empty.extend(known.filter_map(Value::as_u64).map(|n| n as usize));
        }
        let mut run = after["run"].as_u64().unwrap_or_default() as usize;
        let mut place: Option<Place> = serde_place(&after["place"]);
        while let Some((tests, sort)) = runs.get(run) {
            if empty.contains(&run) {
                run += 1;
                continue;
            }
            let query = Query {
                kind: "row".into(),
                only: [only.clone(), tests.clone()].concat(),
                sort: sort.clone(),
                after: place.take(),
                // One more, to know whether there is a next page.
                limit: limit - out.rows.len() + 1,
            };
            let mut rows = cx.records(&query).await?;
            if out.rows.len() + rows.len() > limit {
                rows.truncate(limit - out.rows.len());
                out.rows.extend(rows);
                let place = out.rows.last().map(|last| query.place(last));
                let place = place.map(|p| json!({ "values": p.values, "id": p.id }));
                out.next = json!({ "run": run, "place": place, "empty": empty });
                break;
            }
            out.rows.extend(rows);
            run += 1;
        }
        if !self.grouped {
            out.groups.clear();
        }
        Ok(out)
    }

    /// Counts the rows, and adds up what is asked for. For each value of the
    /// first field to sort by, if that has a stretch for each.
    async fn add_up(&self, cx: &Cx, sheet: &Sheet, only: &[Test], out: &mut Found) -> Result<()> {
        let query = Query {
            kind: "row".into(),
            only: only.to_vec(),
            ..Query::default()
        };
        let keys: Vec<&str> = self
            .totals
            .iter()
            .map(|(at, _)| sheet.fields[*at].key())
            .collect();
        let chosen = |at: &usize| {
            let kind = sheet.fields[*at].kind;
            kind == Type::Checkbox || kind.chosen()
        };
        let group = self.sort.first();
        let group = group.filter(|(at, _)| self.grouped || chosen(at));
        if group.is_none() && keys.is_empty() && query.only == [not_archived()] {
            // Nearly every table is opened like this. Both of these come out of
            // an index, and nobody has to read all the rows to count them.
            let archived = Query::of("row", 0).only("archived", Is::Equal, true);
            let all = cx.count(&Query::of("row", 0)).await?;
            out.count = all.saturating_sub(cx.count(&archived).await?);
            return Ok(());
        }
        let by = group.map(|(at, _)| sheet.fields[*at].key());
        let mut groups: Vec<(Val, u64, Vec<f64>)> = Vec::new();
        let mut sums = vec![0.0; keys.len()];
        for tally in cx.tally(&query, by, &keys).await? {
            out.count += tally.count;
            for (sum, more) in sums.iter_mut().zip(&tally.sums) {
                *sum += more;
            }
            let Some((at, _)) = group else {
                continue;
            };
            let field = &sheet.fields[*at];
            let row = [(field.key().to_owned(), tally.value)]
                .into_iter()
                .collect();
            let value = sorting(field, value::stored(field, &row, &sheet.people));
            match groups.iter_mut().find(|(v, ..)| *v == value) {
                Some((_, count, sums)) => {
                    *count += tally.count;
                    sums.iter_mut()
                        .zip(&tally.sums)
                        .for_each(|(sum, more)| *sum += more);
                }
                None => groups.push((value, tally.count, tally.sums)),
            }
        }
        let nums = |sums: Vec<f64>| sums.into_iter().map(Val::num).collect();
        if let Some((at, down)) = group {
            groups.sort_by(|a, b| order(sheet, *at, *down, &a.0, &b.0));
            let groups = groups
                .into_iter()
                .map(|(v, count, sums)| (v, count, nums(sums)));
            out.groups = groups.collect();
        }
        out.totals = nums(sums);
        Ok(())
    }

    /// The stretches nothing is in, going by the groups. Only if the first
    /// field to sort by has a stretch for each of its values.
    fn empty_runs(&self, sheet: &Sheet, found: &Found, runs: usize) -> Vec<usize> {
        let Some((at, down)) = self.sort.first() else {
            return Vec::new();
        };
        let field = &sheet.fields[*at];
        let has = |fits: &dyn Fn(&Val) -> bool| found.groups.iter().any(|(v, ..)| fits(v));
        let is = |id: &str| has(&|v| matches!(v, Val::Pick(found, _) if found == id));
        // In the same order as `runs` makes them.
        let mut there: Vec<bool> = match field.kind {
            Type::Status | Type::OneOf => {
                let mut there: Vec<bool> = field.options.iter().map(|o| is(&o.id)).collect();
                there.push(has(
                    &|v| matches!(v, Val::Pick(id, _) if field.choice(id).is_none()),
                ));
                there
            }
            Type::Checkbox => vec![
                has(&|v| *v == Val::Yes(false)),
                has(&|v| *v == Val::Yes(true)),
            ],
            _ => return Vec::new(),
        };
        if *down {
            there.reverse();
        }
        if field.kind != Type::Checkbox {
            there.push(has(&|v| v.is_empty()));
        }
        // The fields after the first one split each stretch further.
        let each = runs / there.len().max(1);
        let gone = there.iter().enumerate().filter(|(_, there)| !**there);
        gone.flat_map(|(n, _)| n * each..(n + 1) * each).collect()
    }

    async fn read_all(
        &self,
        cx: &Cx,
        sheet: &Sheet,
        only: Vec<Test>,
        rest: Option<Filter>,
        after: &Value,
        limit: usize,
    ) -> Result<Found> {
        let (mut out, order) = self.scan(cx, sheet, only, rest).await?;
        // From the last row of the page before, or from its place if that row
        // does not match any more.
        let start = match after["id"].as_str() {
            Some(id) => {
                let at = order.iter().position(|o| o.id == id).map(|at| at + 1);
                at.unwrap_or(after["skip"].as_u64().unwrap_or_default() as usize)
            }
            None => 0,
        };
        let page = order.iter().skip(start).take(limit);
        let page: Vec<&str> = page.map(|one| one.id.as_str()).collect();
        out.rows = these(cx, &page).await?;
        let end = start + limit;
        if end < order.len() {
            out.next = json!({ "id": order[end - 1].id, "skip": end });
        }
        Ok(out)
    }

    /// Every row in order, without what is in them. For a screen that has to
    /// know how long the list is, and what comes after what.
    pub(crate) async fn order(&self, cx: &Cx, sheet: &Sheet) -> Result<(Found, Vec<Placed>)> {
        let (tests, rest) = match &self.filter {
            Some(filter) => filter.clone().split(sheet),
            None => (Vec::new(), None),
        };
        let mut only = self.tests();
        only.extend(tests);
        self.scan(cx, sheet, only, rest).await
    }

    /// Reads every row that could match, once.
    async fn scan(
        &self,
        cx: &Cx,
        sheet: &Sheet,
        only: Vec<Test>,
        rest: Option<Filter>,
    ) -> Result<(Found, Vec<Placed>)> {
        let mut used: Vec<usize> = self.sort.iter().map(|(at, _)| *at).collect();
        used.extend(self.totals.iter().map(|(at, _)| *at));
        if let Some(rest) = &rest {
            rest.fields(&mut used);
        }
        let far = used.iter().any(|at| needs_rows(sheet, *at));
        let known = match far {
            true => {
                let mut known = Known::everything(cx).await?;
                known.reach(cx, sheet, &[], &used).await?;
                known
            }
            false => Known::default(),
        };
        let work = Work::new(sheet, &known);
        let mut scan = Scan::new(self);
        let mut query = Query {
            kind: "row".into(),
            only,
            limit: PAGE,
            ..Query::default()
        };
        loop {
            let page = cx.records(&query).await?;
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == PAGE;
            for row in &page {
                let holds = rest
                    .as_ref()
                    .is_none_or(|r| r.holds(&work, &row.id, &row.fields));
                if holds && self.finds(sheet, row) {
                    scan.take(&work, row);
                }
            }
            if !full {
                break;
            }
        }
        let (mut out, order) = scan.done(sheet);
        out.read_all = true;
        Ok((out, order))
    }

    fn finds(&self, sheet: &Sheet, row: &Record) -> bool {
        if self.search.is_empty() {
            return true;
        }
        let in_text = |at: usize| {
            let field = &sheet.fields[at];
            let looks = field.kind.textual() || field.kind.chosen() || field.kind == Type::Counter;
            looks
                && value::text(field, &row.fields, &sheet.clock, &sheet.people)
                    .to_lowercase()
                    .contains(&self.search)
        };
        sheet.columns().any(in_text) || row.text("text").to_lowercase().contains(&self.search)
    }
}

fn serde_place(value: &Value) -> Option<Place> {
    let id = value["id"].as_str()?.to_owned();
    let values = value["values"].as_array()?.clone();
    Some(Place { values, id })
}

fn not_archived() -> Test {
    Test::only("archived", Is::Not, true)
}

/// What a value counts as when sorting and grouping. A box nobody touched is
/// not ticked.
fn sorting(field: &Field, value: Val) -> Val {
    match value {
        Val::Empty if field.kind == Type::Checkbox => Val::Yes(false),
        other => other,
    }
}

/// Which of two values comes first. What is empty always comes last.
fn order(sheet: &Sheet, at: usize, down: bool, a: &Val, b: &Val) -> Ordering {
    let empty = a.is_empty().cmp(&b.is_empty());
    if empty != Ordering::Equal || a.is_empty() {
        return empty;
    }
    let field = &sheet.fields[at];
    let choice = |v: &Val| match v {
        Val::Pick(..) if field.of_people() => None,
        Val::Pick(id, _) => {
            let at = field.options.iter().position(|o| o.id == *id);
            Some(at.unwrap_or(usize::MAX))
        }
        _ => None,
    };
    let found = match (choice(a), choice(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => compare(a, b, &sheet.clock).unwrap_or_else(|| {
            let text = |v: &Val| v.shown(&sheet.clock).to_lowercase();
            text(a).cmp(&text(b))
        }),
    };
    if down { found.reverse() } else { found }
}

/// Goes through rows one by one, and keeps only what it takes to sort them and
/// to add them up.
struct Scan<'a> {
    wish: &'a Wish,
    keys: Vec<Key>,
    /// By group: its value, the rows in it, how many are done, and the values
    /// for each total.
    groups: BTreeMap<String, Group>,
    grouped: bool,
}

/// What a row is sorted by.
struct Key {
    values: Vec<Val>,
    pos: String,
    id: String,
    parent: Option<String>,
}

/// A row in its place in a list.
#[derive(Debug)]
pub(crate) struct Placed {
    pub id: String,
    pub parent: Option<String>,
    /// Which group it is in, by its place among them.
    pub group: usize,
}

/// These rows, in this order, as far as they exist.
pub(crate) async fn these(cx: &Cx, ids: &[&str]) -> Result<Vec<Record>> {
    let mut found: HashMap<String, Record> = HashMap::new();
    for some in ids.chunks(PAGE) {
        let rows = cx.find_all("row", some).await?;
        found.extend(rows.into_iter().map(|row| (row.id.clone(), row)));
    }
    Ok(ids.iter().filter_map(|id| found.remove(*id)).collect())
}

struct Group {
    value: Val,
    count: u64,
    done: usize,
    totals: Vec<Vec<Val>>,
}

impl<'a> Scan<'a> {
    fn new(wish: &'a Wish) -> Self {
        Self {
            wish,
            keys: Vec::new(),
            groups: BTreeMap::new(),
            grouped: wish.grouped && !wish.sort.is_empty(),
        }
    }

    fn take(&mut self, work: &Work, row: &Record) {
        let (id, fields) = (&row.id, &row.fields);
        let keys = self.wish.sort.iter().map(|(at, _)| {
            let field = &work.sheet.fields[*at];
            sorting(field, work.value(id, fields, *at))
        });
        let keys: Vec<Val> = keys.collect();
        let value = keys.first().filter(|_| self.grouped).cloned();
        let value = value.unwrap_or(Val::Empty);
        let name = value.json().to_string();
        let group = self.groups.entry(name).or_insert_with(|| Group {
            value,
            count: 0,
            done: 0,
            totals: vec![Vec::new(); self.wish.totals.len()],
        });
        group.count += 1;
        group.done += usize::from(row.yes("done"));
        for (into, (at, _)) in group.totals.iter_mut().zip(&self.wish.totals) {
            into.push(work.value(id, fields, *at));
        }
        self.keys.push(Key {
            values: keys,
            pos: row.text("pos").to_owned(),
            id: id.clone(),
            parent: fields.str("parent").map(str::to_owned),
        });
    }

    /// Everything that was found, and the rows in order.
    fn done(mut self, sheet: &Sheet) -> (Found, Vec<Placed>) {
        let sort = &self.wish.sort;
        self.keys.sort_by(|a, b| {
            let mut both = a.values.iter().zip(&b.values).zip(sort);
            let found = both.find_map(|((a, b), (at, down))| {
                Some(order(sheet, *at, *down, a, b)).filter(|o| o.is_ne())
            });
            found.unwrap_or_else(|| (&a.pos, &a.id).cmp(&(&b.pos, &b.id)))
        });
        let sum = |done: usize, all: &[Vec<Val>]| -> Vec<Val> {
            let hows = self.wish.totals.iter().zip(all);
            let one = |((_, how), found): (&(usize, String), &Vec<Val>)| {
                roll(how, found, done, &sheet.clock).unwrap_or_else(Val::Bad)
            };
            hows.map(one).collect()
        };
        let mut out = Found {
            count: self.keys.len() as u64,
            ..Found::default()
        };
        let mut everything = vec![Vec::new(); self.wish.totals.len()];
        let mut done = 0;
        for group in self.groups.values() {
            done += group.done;
            for (into, more) in everything.iter_mut().zip(&group.totals) {
                into.extend(more.iter().cloned());
            }
        }
        out.totals = sum(done, &everything);
        if self.grouped {
            let groups = self.groups.into_values();
            let groups = groups.map(|g| (g.value, g.count, sum(g.done, &g.totals)));
            out.groups = groups.collect();
            let (at, down) = sort[0];
            out.groups
                .sort_by(|a, b| order(sheet, at, down, &a.0, &b.0));
        }
        // Rows of a group stand together, so the groups go by in turn.
        let mut group = 0;
        let placed = self.keys.into_iter().map(|key| {
            let mine = key.values.first().filter(|_| self.grouped);
            while mine.is_some_and(|v| out.groups.get(group).is_some_and(|(g, ..)| g != v)) {
                group += 1;
            }
            Placed {
                id: key.id,
                parent: key.parent,
                group,
            }
        });
        let placed = placed.collect();
        (out, placed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tables;
    use crate::look::wish;
    use nbk_driver_test::Rig;
    use std::sync::Arc;

    /// Numbers that look random and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % sides
        }
        fn pick<T: Clone>(&mut self, all: &[T]) -> T {
            all[self.roll(all.len())].clone()
        }
    }

    fn test(dice: &mut Dice) -> Value {
        let days = ["today", "tomorrow", "2026-12-20", "2027-01-05"];
        let (field, is, value): (&str, &str, Value) = match dice.roll(9) {
            0 => (
                "title",
                dice.pick(&["has", "has_not", "is", "is_not"]),
                dice.pick(&["a", "B", "row 1", "é"]).into(),
            ),
            1 => (
                "status",
                dice.pick(&["is", "is_not"]),
                dice.pick(&["To do", "Doing", "Done"]).into(),
            ),
            2 => (
                "size",
                dice.pick(&["is", "is_not", "above", "at_least", "below", "at_most"]),
                (dice.roll(6) as f64 / 2.0).into(),
            ),
            3 => (
                "due",
                dice.pick(&["on", "is_not", "before", "after", "at_most", "at_least"]),
                dice.pick(&days).into(),
            ),
            4 => (
                "trip",
                dice.pick(&["on", "before", "after", "at_least"]),
                dice.pick(&days).into(),
            ),
            5 => (
                "tags",
                dice.pick(&["any_of", "none_of"]),
                dice.pick(&[json!(["Red"]), json!(["Red", "Blue"])]),
            ),
            6 => ("done", "is", dice.pick(&[true, false]).into()),
            7 => (
                dice.pick(&["size", "due", "tags", "title", "status"]),
                dice.pick(&["empty", "filled"]),
                Value::Null,
            ),
            _ => (
                "trip",
                "in",
                dice.pick(&["week", "month", "month+1"]).into(),
            ),
        };
        json!({ "field": field, "is": is, "value": value })
    }

    fn filter(dice: &mut Dice, depth: usize) -> Value {
        if depth == 0 || dice.roll(3) == 0 {
            return test(dice);
        }
        let parts: Vec<Value> = (0..1 + dice.roll(3))
            .map(|_| filter(dice, depth - 1))
            .collect();
        match dice.roll(5) {
            0 | 1 => json!({ "all": parts }),
            2 | 3 => json!({ "any": parts }),
            _ => json!({ "not": parts[0] }),
        }
    }

    /// Asking the store and reading every row have to agree, or a view would
    /// change when somebody adds a formula to it.
    #[tokio::test]
    async fn the_store_and_reading_everything_agree() {
        let rig = Rig::create(Arc::new(Tables), "table", Value::Null)
            .await
            .unwrap();
        rig.wait(1_798_113_600_000 - rig.now());
        for column in [
            json!({ "name": "Status", "type": "status" }),
            json!({ "name": "Size", "type": "number" }),
            json!({ "name": "Due", "type": "date" }),
            json!({ "name": "Trip", "type": "date", "time": true, "range": true }),
            json!({ "name": "Tags", "type": "several_of", "options": ["Red", "Blue"] }),
        ] {
            rig.act(Level::Write, "add_field", None, column)
                .await
                .unwrap();
        }
        let mut dice = Dice(7);
        let mut rows = Vec::new();
        for n in 0..90 {
            let mut row = json!({ "title": format!("{} {}", dice.pick(&["Row", "row", "a", "É", "b"]), n % 13) });
            for (key, value) in [
                (
                    "status",
                    dice.pick(&[json!("Doing"), json!("Done"), json!("To do"), Value::Null]),
                ),
                (
                    "size",
                    dice.pick(&[json!(0), json!(1), json!(1.5), json!(2), Value::Null]),
                ),
                (
                    "due",
                    dice.pick(&[
                        json!("2026-12-24"),
                        json!("2026-12-20"),
                        json!("2027-01-05"),
                        Value::Null,
                    ]),
                ),
                (
                    "trip",
                    dice.pick(&[
                        json!("2026-12-20 – 2026-12-25"),
                        json!("2027-01-05 09:00"),
                        Value::Null,
                    ]),
                ),
                (
                    "tags",
                    dice.pick(&[
                        json!(["Red"]),
                        json!(["Red", "Blue"]),
                        json!(["Blue"]),
                        Value::Null,
                    ]),
                ),
            ] {
                row[key] = value;
            }
            rows.push(row);
        }
        rig.act(Level::Write, "add_many", None, json!({ "rows": rows }))
            .await
            .unwrap();

        let cx = rig.cx("sam", Level::Read);
        let (mut asked, mut read) = (0, 0);
        for round in 0..300 {
            let mut input = json!({ "filter": filter(&mut dice, 3) });
            let sort = [
                json!([]),
                json!(["size"]),
                json!([{ "field": "due", "down": true }, "title"]),
                json!(["status", "size"]),
                json!(["done", "trip"]),
            ];
            input["sort"] = dice.pick(&sort);
            if dice.roll(2) == 0 {
                input["group"] = dice.pick(&["status", "done", "size"]).into();
                input["totals"] = json!({ "size": "sum" });
            }
            let mut sheet = Sheet::load(&cx).await.unwrap();
            let input = input.as_object().unwrap();
            let (wish, _) = wish(&cx, &mut sheet, input).await.unwrap();
            let fast = wish.find(&cx, &sheet, &Value::Null, 1000).await.unwrap();
            let slow = wish.read_all(
                &cx,
                &sheet,
                wish.tests(),
                wish.filter.clone(),
                &Value::Null,
                1000,
            );
            let slow = slow.await.unwrap();
            *(if fast.read_all { &mut read } else { &mut asked }) += 1;
            let ids = |found: &Found| found.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
            assert_eq!(ids(&fast), ids(&slow), "round {round}: {input:?}");
            assert_eq!(
                (fast.count, &fast.groups, &fast.totals),
                (slow.count, &slow.groups, &slow.totals),
                "round {round}: {input:?}"
            );
        }
        assert!(
            asked > 100 && read > 10,
            "asked the store {asked} times and read everything {read} times"
        );
    }
}
