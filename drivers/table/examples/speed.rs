//! How long things take in a long, wide table, with the real store.
//!
//! `cargo run --release -p nbk-table --example speed` makes a table with
//! 100,000 rows and 60 columns in a temporary folder and prints what each thing
//! took. Another number of rows can be given.

use nbk_driver::*;
use nbk_store::{Base, By, Create, Save, Storage, Store};
use nbk_table::Tables;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

struct Real {
    store: Store,
    ids: AtomicU64,
}

fn wrong(e: impl std::fmt::Display) -> Error {
    Error::broken(e.to_string())
}

#[async_trait]
impl Host for Real {
    async fn record(&self, node: &str, kind: &str, id: &str) -> Result<Option<Record>> {
        Ok(self.store.record(node, kind, id).map_err(wrong)?.it)
    }
    async fn records(&self, node: &str, query: &Query) -> Result<Vec<Record>> {
        Ok(self.store.records(node, query).map_err(wrong)?.it)
    }
    async fn tally(
        &self,
        node: &str,
        query: &Query,
        by: Option<&str>,
        sums: &[&str],
    ) -> Result<Vec<Tally>> {
        let found = self.store.tally(node, query, by, sums);
        Ok(found.map_err(wrong)?.it)
    }
    async fn people(&self, text: &str) -> Result<Vec<Person>> {
        Ok(vec![Person {
            id: text.into(),
            name: text.into(),
            email: format!("{text}@example.com"),
            ai: false,
        }])
    }
    async fn settings(&self, _: &str) -> Result<Value> {
        Ok(Value::Null)
    }
    fn new_id(&self) -> String {
        format!("r{:07}", self.ids.fetch_add(1, Ordering::SeqCst))
    }
    // Tables use none of these here.
    async fn everyones(&self, _: &str, _: &Query) -> Result<Vec<(String, Record)>> {
        Err(Error::unsupported("everyones"))
    }
    async fn other(&self, node: &str) -> Result<(Node, Level, Arc<dyn Host>)> {
        Err(Error::not_found(node))
    }
    async fn changed(&self, _: &str, _: &str, _: i64, _: usize) -> Result<Vec<Moved>> {
        Err(Error::unsupported("changed"))
    }
    async fn save(&self, _: &str, _: Outcome) -> Result<()> {
        Err(Error::unsupported("save"))
    }
    async fn contents(&self, _: &str) -> Result<Option<Body>> {
        Ok(None)
    }
    async fn put_blob(&self, _: &str, _: &str, _: Body) -> Result<Blob> {
        Err(Error::unsupported("blobs"))
    }
    async fn blob(&self, _: &str, id: &str) -> Result<Body> {
        Err(Error::not_found(id))
    }
    async fn folder(&self, _: &str) -> Result<PathBuf> {
        Err(Error::unsupported("folder"))
    }
    async fn secret(&self, _: &str, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    async fn connect(&self, _: &str, to: &Server) -> Result<Box<dyn Wire>> {
        Err(Error::not_found(&to.host))
    }
    async fn fetch(&self, _: &str, ask: Ask, _: Option<u64>) -> Result<Answer> {
        Err(Error::not_found(ask.path))
    }
}

struct Bench {
    host: Arc<Real>,
    now: Mutex<Time>,
}

impl Bench {
    fn cx(&self) -> Cx {
        let node = Node {
            id: "table".into(),
            kind: "table".into(),
            name: "Speed".into(),
        };
        let caller = Caller {
            user: Some("sam".into()),
            name: "Sam".into(),
            level: Level::Admin,
            ..Caller::nobody()
        };
        let mut now = self.now.lock().unwrap_or_else(|e| e.into_inner());
        *now += 1000;
        Cx::new(node, caller, *now, self.host.clone())
    }

    /// Uses an action and saves it the way the core does, and says how long the
    /// driver and the store took, in milliseconds.
    async fn act(&self, action: &str, on: Option<&str>, input: Value) -> Result<(Value, f64, f64)> {
        let cx = self.cx();
        let defined = cx.all(Query::of("field", 0)).await?;
        let kind = Tables.kind(&Tables.manifest().kinds[0], &defined)?;
        let of = kind.action(action).and_then(|a| a.on.clone());
        let call = Call {
            action: action.into(),
            on: match (on, of) {
                (Some(id), Some(of)) => Some(cx.record(&of, id).await?),
                _ => None,
            },
            at: None,
            input: input.as_object().cloned().unwrap_or_default(),
        };
        let base = self.host.store.entry("table").map_err(wrong)?;
        let start = Instant::now();
        let mut outcome = Tables.act(&cx, &call).await?;
        let driver = start.elapsed().as_secs_f64() * 1000.0;
        let reply = outcome.reply.clone();
        if outcome.changes.is_empty() {
            return Ok((reply, driver, 0.0));
        }
        outcome.notices.clear();
        let defined = cx.all(Query::of("field", 0)).await?;
        let save = Save {
            node: "table".into(),
            kind: Arc::new(Tables.kind(&Tables.manifest().kinds[0], &defined)?),
            by: By {
                user: Some("sam".into()),
                at: cx.now,
                ..By::default()
            },
            base: Base::Whole(base.inside.unwrap_or_default()),
            runner: None,
            woken: None,
            outcome,
            blobs: vec![],
            tell: vec![],
            only_for: None,
        };
        let start = Instant::now();
        self.host.store.save(save).map_err(wrong)?;
        Ok((reply, driver, start.elapsed().as_secs_f64() * 1000.0))
    }
}

/// 60 columns: a bit of everything, and mostly numbers and short texts.
fn columns() -> Vec<Value> {
    let mut out = vec![
        json!({ "name": "Status", "type": "status" }),
        json!({ "name": "Due", "type": "date" }),
        json!({ "name": "Who", "type": "person", "many": true }),
        json!({ "name": "Priority", "type": "one_of", "options": ["Urgent", "High", "Normal", "Low"] }),
        json!({ "name": "Price", "type": "money", "currency": "EUR" }),
        json!({ "name": "Count", "type": "number" }),
        json!({ "name": "Total", "type": "formula", "formula": "{Price} * {Count}" }),
        json!({ "name": "Late", "type": "formula", "formula": "{Due} < today() and {Status} <> \"Done\"" }),
        json!({ "name": "Below", "type": "rollup", "over": "subtasks", "how": "sum", "what": "Total" }),
    ];
    for n in out.len()..59 {
        let kind = ["text", "number", "text", "checkbox"][n % 4];
        out.push(json!({ "name": format!("Column {n}"), "type": kind }));
    }
    out
}

fn row(n: usize) -> Value {
    let mut row = json!({
        "title": format!("Row {n} of many"),
        "status": ["To do", "Doing", "Done"][n % 3],
        "due": format!("2027-{:02}-{:02}", 1 + n % 12, 1 + n % 28),
        "who": [format!("user{}", n % 40)],
        "priority": ["Urgent", "High", "Normal", "Low"][n * 7 % 4],
        "price": (n % 500) as f64 / 4.0,
        "count": n % 9,
    });
    for c in 9..59 {
        row[format!("column_{c}")] = match c % 4 {
            0 | 2 => format!("Cell {}", n * c % 1000).into(),
            1 => (n * c % 1000).into(),
            _ => (n % 2 == 0).into(),
        };
    }
    row
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let rows: usize = std::env::args()
        .nth(1)
        .and_then(|n| n.parse().ok())
        .unwrap_or(100_000);
    let folder = tempfile::tempdir().map_err(wrong)?;
    let store = Store::open(folder.path()).map_err(wrong)?;
    let host = Arc::new(Real {
        store,
        ids: AtomicU64::new(0),
    });
    let bench = Bench {
        host,
        now: Mutex::new(1_798_113_600_000),
    };
    let base = Arc::new(Tables.manifest().kinds.remove(0));
    let by = By::default();
    let cx = bench.cx();
    let outcome = Tables.create(&cx, Fields::new()).await?;
    let create = Create {
        id: "table".into(),
        parent: None,
        name: "Speed".into(),
        kind: base,
        by,
        outcome,
        blobs: vec![],
        also: vec![],
        said: vec![],
        tell: vec![],
    };
    bench.host.store.create(create).map_err(wrong)?;
    for column in columns() {
        bench.act("add_field", None, column).await?;
    }

    println!("{:<52} {:>9} {:>9}", "milliseconds", "driver", "store");
    let say =
        |what: &str, driver: f64, store: f64| println!("{what:<52} {driver:>9.1} {store:>9.1}");
    let (mut driver, mut store) = (0.0, 0.0);
    let mut first = String::new();
    for start in (0..rows).step_by(10_000) {
        let some: Vec<Value> = (start..rows.min(start + 10_000)).map(row).collect();
        let (reply, a, b) = bench.act("add_many", None, json!({ "rows": some })).await?;
        (driver, store) = (driver + a, store + b);
        if first.is_empty() {
            first = reply["ids"][5].as_str().unwrap_or_default().to_owned();
        }
    }
    say(&format!("add {rows} rows with 60 columns"), driver, store);
    for n in 0..200 {
        let input =
            json!({ "title": format!("Subtask {n}"), "parent": first, "price": 1, "count": n });
        bench.act("add", None, input).await?;
    }

    let mut after = Value::Null;
    for (what, input) in [
        ("first 100 rows", json!({})),
        (
            "a board: 3 groups with counts",
            json!({ "group": "status", "limit": 50 }),
        ),
        (
            "filter with or, sorted by date",
            json!({
                "sort": ["due"],
                "filter": { "any": [
                    { "field": "priority", "is": "is", "value": "Urgent" },
                    { "field": "due", "is": "in", "value": "month+1" },
                ] },
            }),
        ),
        (
            "group by priority, sums of two columns",
            json!({
                "group": "priority", "totals": { "price": "sum", "count": "sum" },
            }),
        ),
        (
            "sorted by a formula",
            json!({ "sort": [{ "field": "total", "down": true }] }),
        ),
        (
            "filtered by a formula",
            json!({ "filter": { "field": "late", "is": "is", "value": true } }),
        ),
        (
            "sorted by a sum over subtasks",
            json!({ "sort": [{ "field": "below", "down": true }] }),
        ),
        ("search in every text", json!({ "search": "row 99" })),
        (
            "average of a formula",
            json!({ "totals": { "total": "average" } }),
        ),
    ] {
        let mut best = f64::MAX;
        let mut reply = Value::Null;
        for _ in 0..3 {
            let (found, took, _) = bench.act("look", None, input.clone()).await?;
            best = best.min(took);
            reply = found;
        }
        if after.is_null() {
            after = reply["next"].clone();
        }
        say(&format!("look: {what} ({})", reply["count"]), best, 0.0);
    }
    let (_, took, _) = bench.act("look", None, json!({ "after": after })).await?;
    say("look: the next 100 rows", took, 0.0);

    let (_, a, b) = bench
        .act("set", Some(&first), json!({ "status": "Done" }))
        .await?;
    say("change one cell", a, b);
    let (_, a, b) = bench
        .act("add", None, json!({ "title": "One more" }))
        .await?;
    say("add one row", a, b);
    let (_, a, b) = bench
        .act(
            "move",
            None,
            json!({ "rows": [first], "after": "r0050000" }),
        )
        .await
        .or(bench.act("copy", None, json!({ "rows": [first] })).await)?;
    say("move one row", a, b);
    let all = json!({ "filter": { "field": "status", "is": "is", "value": "Doing" }, "set": { "status": "Done" } });
    let (reply, a, b) = bench.act("change", None, all).await?;
    say(&format!("change {} rows at once", reply["changed"]), a, b);
    let (_, a, b) = bench
        .act("change_type", Some("column_9"), json!({ "type": "text" }))
        .await?;
    say("change the type of a column", a, b);
    let start = Instant::now();
    let mut body = Tables.read(&bench.cx(), "everything.csv").await?;
    let bytes = tokio::io::copy(&mut body.from, &mut tokio::io::sink())
        .await
        .map_err(wrong)?;
    say(
        &format!("write it all as CSV ({} MB)", bytes / 1_000_000),
        start.elapsed().as_secs_f64() * 1000.0,
        0.0,
    );
    Ok(())
}
