//! The rows a page leads to: subtasks, relations, and rows of other tables.

use crate::field::{Field, Type};
use crate::formula::{Far, Ready, Rows, ids, row_of};
use crate::table::{Input, Sheet};
use nbk_driver::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Rows that were read, for looking up what a relation leads to.
#[derive(Default)]
pub(crate) struct Known {
    pub rows: HashMap<String, Fields>,
    under: HashMap<String, Vec<String>>,
    far: HashMap<String, Far>,
    /// By column and row, the rows of another table that lead there.
    here: HashMap<(String, String), Vec<String>>,
    /// Never opens another table.
    ///
    /// For rules, because what they work out is saved here, where others read
    /// it. Somebody could otherwise write a rule that copies what only the next
    /// person to change a row can see.
    stay: bool,
}

impl Rows for Known {
    fn row(&self, id: &str) -> Option<&Fields> {
        self.rows.get(id)
    }
    fn under(&self, id: &str) -> Vec<&str> {
        let all = self.under.get(id).into_iter().flatten();
        all.map(String::as_str).collect()
    }
    fn far(&self, to: &str) -> Option<&Far> {
        self.far.get(to)
    }
    fn leading_here(&self, field: &str, id: &str) -> Vec<&str> {
        let all = self.here.get(&(field.to_owned(), id.to_owned()));
        all.into_iter().flatten().map(String::as_str).collect()
    }
}

impl Known {
    /// Nothing yet, and nothing from another table later on.
    pub(crate) fn staying() -> Self {
        let stay = true;
        Self {
            stay,
            ..Self::default()
        }
    }

    /// Reads the whole table.
    pub(crate) async fn everything(cx: &Cx) -> Result<Self> {
        let mut out = Self::default();
        let mut query = Query::of("row", PAGE);
        loop {
            let page = cx.records(&query).await?;
            query.after = page.last().map(|last| query.place(last));
            let full = page.len() == PAGE;
            for row in page {
                if let Some(parent) = row.fields.str("parent") {
                    out.under
                        .entry(parent.into())
                        .or_default()
                        .push(row.id.clone());
                }
                out.rows.insert(row.id, row.fields);
            }
            if !full {
                return Ok(out);
            }
        }
    }

    /// Reads what these rows lead to, and what that leads to, as far as these
    /// columns need it.
    pub(crate) async fn reach(
        &mut self,
        cx: &Cx,
        sheet: &Sheet,
        from: &[String],
        fields: &[usize],
    ) -> Result<()> {
        let mut over: BTreeSet<Option<usize>> = BTreeSet::new();
        let mut away: BTreeMap<usize, bool> = BTreeMap::new();
        let (mut todo, mut seen) = (fields.to_vec(), BTreeSet::new());
        while let Some(at) = todo.pop() {
            if !seen.insert(at) {
                continue;
            }
            let field = &sheet.fields[at];
            match &sheet.ready[at] {
                Ready::Rollup { over: rows, .. } => {
                    over.insert(*rows);
                }
                Ready::Elsewhere(relation) => {
                    away.insert(*relation, true);
                }
                _ if field.inside() => {
                    over.insert(Some(at));
                }
                _ if field.kind == Type::Relation => {
                    away.entry(at).or_insert(false);
                }
                _ => {}
            }
            todo.extend(crate::formula::needs(&sheet.ready[at]));
        }
        if !over.is_empty() {
            self.reach_inside(cx, sheet, from, &over).await?;
        }
        if !away.is_empty() {
            let all: Vec<String> = self.rows.keys().cloned().collect();
            for at in away.into_keys() {
                self.reach_away(cx, &sheet.fields[at], &all).await?;
            }
        }
        Ok(())
    }

    async fn reach_inside(
        &mut self,
        cx: &Cx,
        sheet: &Sheet,
        from: &[String],
        over: &BTreeSet<Option<usize>>,
    ) -> Result<()> {
        let (mut next, mut done) = (from.to_vec(), BTreeSet::new());
        while !next.is_empty() {
            if self.rows.len() > 5000 {
                // So many that reading them bit by bit takes longer.
                let all = Self::everything(cx).await?;
                self.under = all.under;
                for (id, row) in all.rows {
                    self.rows.entry(id).or_insert(row);
                }
                return Ok(());
            }
            let mut found = Vec::new();
            for id in std::mem::take(&mut next) {
                if !done.insert(id.clone()) {
                    continue;
                }
                for rows in over {
                    match rows {
                        None => found.extend(self.read_under(cx, &id).await?),
                        Some(at) => {
                            let row = self.rows.get(&id);
                            let ids = row.map(|row| ids(&sheet.fields[*at], row));
                            found.extend(ids.into_iter().flatten().map(str::to_owned));
                        }
                    }
                }
            }
            let new: Vec<&str> = {
                let new = found.iter().filter(|id| !self.rows.contains_key(*id));
                new.map(String::as_str)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            };
            for some in new.chunks(PAGE) {
                for row in cx.find_all("row", some).await? {
                    self.rows.insert(row.id, row.fields);
                }
            }
            found.retain(|id| self.rows.contains_key(id));
            next = found;
        }
        Ok(())
    }

    /// Reads the rows of another table that belong to these, with the access of
    /// whoever asks. If they have none there, that is what the cells say.
    async fn reach_away(&mut self, cx: &Cx, field: &Field, from: &[String]) -> Result<()> {
        let needs = Level::Read;
        let there = match self.stay {
            true => Err(Error::NoAccess { needs }),
            false => cx.other(&field.to).await,
        };
        let there = match there {
            Ok(there) => there,
            Err(Error::NoAccess { .. } | Error::NotFound { .. }) => {
                let sheet = Sheet::new(Vec::new(), crate::dates::Clock::utc(cx.now));
                let why = match self.stay {
                    true => "is in another table, where rules do not look",
                    false => "is in a table you cannot open",
                };
                let closed = Some(why.to_owned());
                let far = Far {
                    sheet,
                    rows: HashMap::new(),
                    closed,
                };
                self.far.entry(field.to.clone()).or_insert(far);
                return Ok(());
            }
            Err(why) => return Err(why),
        };
        if !self.far.contains_key(&field.to) {
            let far = Far {
                sheet: Sheet::load(&there).await?,
                rows: HashMap::new(),
                closed: None,
            };
            self.far.insert(field.to.clone(), far);
        }
        let Some(far) = self.far.get_mut(&field.to) else {
            return Ok(());
        };
        if !field.mirror() {
            let mut wanted: BTreeSet<&str> = BTreeSet::new();
            for row in from.iter().filter_map(|id| self.rows.get(id)) {
                wanted.extend(ids(field, row).into_iter().map(row_of));
            }
            wanted.retain(|id| !id.is_empty() && !far.rows.contains_key(*id));
            let wanted: Vec<&str> = wanted.into_iter().collect();
            for some in wanted.chunks(PAGE) {
                for row in there.find_all("row", some).await? {
                    far.rows.insert(row.id, row.fields);
                }
            }
            return Ok(());
        }
        // The other way round: which rows there lead to these? Only if that
        // column really leads to this table.
        let here = format!("node:{}", cx.node.id);
        let leads = far
            .sheet
            .at(&field.back)
            .map(|at| far.sheet.fields[at].clone());
        if leads.is_none_or(|f| f.kind != Type::Relation || f.to != here || f.mirror()) {
            return Ok(());
        }
        let refs: Vec<String> = from.iter().map(|id| format!("{here}#row/{id}")).collect();
        // Each of these tests looks at every row there. From a handful on it is
        // faster to read the rows that lead anywhere.
        let few = refs.len() <= 8;
        let mut question = Query::of("row", 0).up("pos");
        question = match few {
            true => {
                let test = |r: &String| Test::only(&field.back, Is::Has, r.clone());
                question.test(Test::any(refs.iter().map(test).collect()))
            }
            false => question.only(&field.back, Is::There, Value::Null),
        };
        for row in there.all(question).await? {
            let leading = row.fields.list(&field.back);
            for to in &leading {
                let Some(id) = to.strip_prefix(&here).map(row_of) else {
                    continue;
                };
                let from = format!("{}#row/{}", field.to, row.id);
                let key = (field.id.clone(), id.to_owned());
                self.here.entry(key).or_default().push(from);
            }
            far.rows.insert(row.id, row.fields);
        }
        Ok(())
    }

    async fn read_under(&mut self, cx: &Cx, id: &str) -> Result<Vec<String>> {
        if let Some(known) = self.under.get(id) {
            return Ok(known.clone());
        }
        let mut out = Vec::new();
        for row in directly_under(cx, id).await? {
            out.push(row.id.clone());
            self.rows.entry(row.id).or_insert(row.fields);
        }
        self.under.insert(id.into(), out.clone());
        Ok(out)
    }
}

/// The subtasks of a row, in order.
///
/// They are sorted here. Asked for in order, SQLite would go through the whole
/// table by place, and look at the parent of every row on the way.
pub(crate) async fn directly_under(cx: &Cx, id: &str) -> Result<Vec<Record>> {
    let mut rows = cx
        .all(Query::of("row", 0).only("parent", Is::Equal, id))
        .await?;
    rows.sort_by(|a, b| (a.text("pos"), &a.id).cmp(&(b.text("pos"), &b.id)));
    Ok(rows)
}

/// How many rows are read at a time.
pub(crate) const PAGE: usize = 1000;
