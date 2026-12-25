//! Tables with fields people define: tasks, bugs, contacts, anything.
//!
//! A table is a node. Its rows, columns, views and rules are records in it, so
//! undo, history and sync work on all of them without help.
//!
//! What people typed is stored. Formulas, counts and sums are worked out when
//! somebody looks, so they are never out of date, and a new formula in a long
//! table changes one record and not a hundred thousand.

mod after;
mod columns;
mod csv;
mod dates;
mod field;
mod filter;
mod find;
mod formula;
mod import;
mod look;
mod manifest;
mod order;
mod people;
mod reach;
mod rows;
mod rules;
mod step;
mod table;
mod templates;
mod value;
mod views;

use field::Type;
use nbk_driver::*;
use std::collections::BTreeMap;
use table::{Input, Sheet};

/// Adds the `table` kind.
pub struct Tables;

/// Every function a formula can use: its name, how it is written, and what it
/// does. For the help next to a formula.
pub fn functions() -> Vec<(&'static str, &'static str, &'static str)> {
    formula::help()
}

#[async_trait]
impl Driver for Tables {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    fn kind(&self, base: &Kind, defined: &[Record]) -> Result<Kind> {
        Ok(table::kind(base, defined))
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        templates::create(cx, input).await
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        match call.action.as_str() {
            "look" => look::look(cx, &call.input).await,
            "read_csv" => import::read_csv(cx, &call.input).await,
            "import_csv" => import::import_csv(cx, &call.input).await,
            "paste" => import::paste(cx, &call.input).await,
            "show_form" => views::show_form(cx, &call.input).await,
            "fill_in" => views::fill_in(cx, &call.input).await,
            "save_template" => match &call.on {
                Some(row) => rows::save_template(cx, row, &call.input).await,
                None => Err(Error::bad_input("on", "needs a row")),
            },
            "remove_template" => match &call.on {
                Some(it) => Ok(Outcome::default().say("removed_template", it).remove(it)),
                None => Err(Error::bad_input("on", "needs a template")),
            },
            action if action.ends_with("_field") || action.ends_with("_option") => {
                columns::act(cx, call).await
            }
            "change_type" => columns::act(cx, call).await,
            action if action.ends_with("_view") => views::act(cx, call).await,
            action if action.ends_with("_rule") => views::act_on_rule(cx, call).await,
            _ => rows::act(cx, call).await,
        }
    }

    /// Only what would do damage. A change that was made offline is somebody's
    /// work, so it is not refused for something that can be put right.
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        let mut parents: BTreeMap<&str, &str> = BTreeMap::new();
        let mut moved = Vec::new();
        for edit in edits {
            let Some(after) = &edit.after else {
                continue;
            };
            if after.kind != "template" && !order::valid(after.text("pos")) {
                return Err(Error::bad_input("pos", "is not a place in an order"));
            }
            match after.kind.as_str() {
                "field" => {
                    table::check_name(after.text("name"))?;
                    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
                    let id = &after.id;
                    if id.contains("__") || id.starts_with('_') || !id.bytes().all(plain) {
                        return Err(Error::bad_input("id", "is not an ID a field can have"));
                    }
                }
                "row" => {
                    let parent = after.text("parent");
                    parents.insert(&after.id, parent);
                    let before = edit.before.as_ref().map_or("", |b| b.text("parent"));
                    if !parent.is_empty() && parent != before {
                        moved.push(after);
                    }
                }
                _ => {}
            }
        }
        // A row inside itself would never be shown again.
        for row in moved {
            let mut above = row.text("parent").to_owned();
            let mut depth = 0;
            while !above.is_empty() {
                depth += 1;
                if above == row.id {
                    return Err(Error::bad_input("parent", "is inside this row already"));
                }
                if depth > step::DEEPEST * 2 {
                    return Err(Error::bad_input("parent", "is too deep already"));
                }
                above = match parents.get(above.as_str()) {
                    Some(parent) => (*parent).to_owned(),
                    None => {
                        let next = cx.find("row", &above).await?;
                        next.map_or(String::new(), |row| row.text("parent").to_owned())
                    }
                };
            }
        }
        Ok(())
    }

    async fn follow(&self, cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        if edits
            .iter()
            .all(|e| e.record().is_none_or(|r| r.kind != "row"))
        {
            return Ok(Outcome::default());
        }
        let sheet = Sheet::load(cx).await?;
        step::Step::new(cx, sheet).follow(edits).await
    }

    async fn show(&self, cx: &Cx, records: Vec<Record>) -> Result<Vec<Record>> {
        look::show(cx, records).await
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match runner {
            "dates" => rules::reached(cx, &memo).await,
            other => Err(Error::unsupported(format!("runner {other}"))),
        }
    }

    async fn list(
        &self,
        cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        if !at.is_empty() {
            return Err(Error::not_found(at));
        }
        let all = import::list(cx).await?.into_iter().map(|(path, _)| path);
        let rest = all.filter(|path| after.is_none_or(|after| path.as_str() > after));
        let thing = |path| Thing {
            path,
            what: What::File,
            bytes: None,
            changed: None,
            facts: Fields::new(),
        };
        Ok(rest.take(limit).map(thing).collect())
    }

    async fn read(&self, cx: &Cx, at: &str) -> Result<Body> {
        import::read(cx, at).await
    }

    async fn scrape(&self, cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(row) = item else {
            return Ok(vec![]);
        };
        if row.kind != "row" {
            return Ok(vec![]);
        }
        let mut sheet = Sheet::load(cx).await?;
        look::meet_all(cx, &mut sheet, std::iter::once(&row.fields)).await?;
        let (clock, people) = (dates::Clock::utc(cx.now), &sheet.people);
        let mut words = Vec::new();
        let mut facts = Fields::new();
        for field in sheet.columns().map(|at| &sheet.fields[at]) {
            let found = field.kind.textual() || field.kind.chosen();
            if !found || field.id == "title" {
                continue;
            }
            let text = value::text(field, &row.fields, &clock, people);
            if text.is_empty() {
                continue;
            }
            if field.kind == Type::Status {
                facts.insert("status".into(), text.clone().into());
            }
            words.push(text);
        }
        let who = sheet.main(Type::Person).map(|f| f.id.as_str());
        let named = [
            ("who", who),
            ("done", Some("done")),
            ("archived", Some("archived")),
        ];
        for (key, own) in named {
            if let Some(value) = own.and_then(|own| row.fields.there(own)) {
                facts.insert(key.into(), value.clone());
            }
        }
        if !row.text("text").is_empty() {
            words.push(row.text("text").to_owned());
        }
        let when = sheet.main(Type::Date).and_then(|f| row.fields.get(&f.id));
        let day = when.and_then(Value::as_str).and_then(dates::day);
        let when = when.and_then(Value::as_i64);
        Ok(vec![Piece {
            title: row.text("title").to_owned(),
            links: refs(row.text("text")),
            text: words.join("\n"),
            when: when.or_else(|| day.and_then(|day| clock.start(day))),
            facts,
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let rows = Query::of("row", 0).only("archived", Is::Not, true);
        let open = rows.clone().only("done", Is::Equal, false);
        let stat = |id: &str, name: &str, count| Stat {
            id: id.into(),
            name: name.into(),
            count,
        };
        let mut out = vec![stat("rows", "Rows", cx.count(&rows).await?)];
        let sheet = Sheet::load(cx).await?;
        if sheet.has_done() {
            out.push(stat("open", "Open", cx.count(&open).await?));
        }
        if let Some(date) = sheet.main(Type::Date).filter(|_| sheet.has_done()) {
            let key = if date.has_end() {
                date.end()
            } else {
                date.id.clone()
            };
            let today = sheet.clock.today();
            let bound = match date.time {
                true => cx.now.into(),
                false => Value::from(today.to_string()),
            };
            let late = open.only(&key, Is::Below, bound);
            out.push(stat("late", "Late", cx.count(&late).await?));
        }
        Ok(out)
    }

    async fn health(&self, cx: &Cx) -> Result<Health> {
        Ok(match rules::trouble(cx).await? {
            Some(why) => Health::Stuck {
                why,
                fix: Some("change_rule".into()),
            },
            None => Health::Fine,
        })
    }
}

/// Every node a Markdown text mentions.
fn refs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (at, _) in text.match_indices("node:") {
        let rest = &text[at..];
        let end = rest.find(|c: char| c.is_whitespace() || "()[]<>\"'`,;".contains(c));
        let found = rest[..end.unwrap_or(rest.len())].trim_end_matches(['.', ':', '!', '?']);
        if found.len() > 5 && !out.iter().any(|o| o == found) {
            out.push(found.to_owned());
        }
    }
    out
}
