//! Tables, from the outside: through the actions people, programs and AIs use.

mod columns;
mod contract;
mod import;
mod rows;
mod rules;
mod screens;
mod show;

use nbk_driver::*;
use nbk_driver_test::Rig;
use nbk_table::Tables;
use std::sync::Arc;

/// Noon on Thursday, 24 December 2026.
pub(crate) const NOON: Time = 1_798_113_600_000;
pub(crate) const HOUR: Time = 3_600_000;
pub(crate) const DAY: Time = 24 * HOUR;

/// One table to try things on.
pub(crate) struct Table {
    pub(crate) rig: Rig,
}

impl Table {
    pub(crate) async fn new(template: &str) -> Self {
        let input = json!({ "template": template });
        let rig = Rig::create(Arc::new(Tables), "table", input).await.unwrap();
        // The rig starts at another time than these tests talk about.
        rig.wait(NOON - rig.now());
        for (user, level) in [
            ("sam", Level::Admin),
            ("dana", Level::Write),
            ("lee", Level::Read),
        ] {
            rig.give(user, Some(level));
        }
        Self { rig }
    }
    /// An empty table with a few columns, each a name and a type, or settings.
    pub(crate) async fn with(columns: &[Value]) -> Self {
        let table = Self::new("empty").await;
        for column in columns {
            table.act("add_field", column.clone()).await;
        }
        table
    }
    pub(crate) async fn try_act(&self, action: &str, input: Value) -> Result<Value> {
        self.rig.act(Level::Write, action, None, input).await
    }
    pub(crate) async fn act(&self, action: &str, input: Value) -> Value {
        let done = self.try_act(action, input).await;
        done.unwrap_or_else(|e| panic!("{action}: {e}"))
    }
    pub(crate) async fn try_on(&self, action: &str, on: &str, input: Value) -> Result<Value> {
        self.rig.act(Level::Write, action, Some(on), input).await
    }
    pub(crate) async fn on(&self, action: &str, on: &str, input: Value) -> Value {
        let done = self.try_on(action, on, input).await;
        done.unwrap_or_else(|e| panic!("{action} on {on}: {e}"))
    }
    /// Adds a row and gives its ID.
    pub(crate) async fn add(&self, input: Value) -> String {
        let id = self.act("add", input).await;
        id["id"].as_str().unwrap().to_owned()
    }
    pub(crate) async fn look(&self, input: Value) -> Value {
        let looked = self.rig.act(Level::Read, "look", None, input).await;
        looked.unwrap()
    }
    /// The titles of the rows somebody would see.
    pub(crate) async fn titles(&self, input: Value) -> Vec<String> {
        let looked = self.look(input).await;
        let rows = looked["rows"].as_array().unwrap().iter();
        rows.map(|r| r["values"]["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    }
    /// One cell, with what is worked out.
    pub(crate) async fn cell(&self, row: &str, field: &str) -> Value {
        let input = json!({ "fields": [field], "limit": 1000, "archived": true });
        let looked = self.look(input).await;
        let field = looked["fields"][0]["id"].as_str().unwrap().to_owned();
        let rows = looked["rows"].as_array().unwrap();
        let found = rows.iter().find(|r| r["id"] == row).unwrap();
        found["values"][&field].clone()
    }
    pub(crate) fn row(&self, id: &str) -> Record {
        let found = self.rig.records("row").into_iter().find(|r| r.id == id);
        found.unwrap_or_else(|| panic!("no row {id}"))
    }
    pub(crate) fn field(&self, id: &str) -> Record {
        let found = self.rig.records("field").into_iter().find(|r| r.id == id);
        found.unwrap_or_else(|| panic!("no field {id}"))
    }
    /// Takes back the last thing that changed something. Looking counts as a
    /// step to the test kit, so those are passed over.
    pub(crate) fn undo(&self) {
        let kinds = ["row", "field", "view", "my_view", "rule", "template"];
        let all = || kinds.map(|kind| self.rig.records(kind));
        let now = all();
        for _ in 0..50 {
            self.rig.undo();
            if all() != now {
                return;
            }
        }
        panic!("there is nothing to undo");
    }
    pub(crate) fn last_line(&self) -> String {
        self.rig.activity().pop().unwrap_or_default()
    }
    /// Reads a file below the table.
    pub(crate) async fn file(&self, path: &str) -> Result<String> {
        let body = Tables.read(&self.rig.cx("sam", Level::Read), path).await?;
        let (mut from, mut text) = (body.from, String::new());
        tokio::io::AsyncReadExt::read_to_string(&mut from, &mut text)
            .await
            .unwrap();
        Ok(text)
    }
}
