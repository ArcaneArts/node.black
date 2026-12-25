//! A test that cannot fail is worth nothing. Each driver here is broken in one
//! way that the tree itself lets through, and the test has to notice.

use nbk_driver::*;
use nbk_tree_test::{Sample, problems};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A list of names that lists two files as well, working except for one flaw.
struct List(&'static str);

static CALLS: AtomicU64 = AtomicU64::new(0);

#[async_trait]
impl Driver for List {
    fn manifest(&self) -> Manifest {
        let name = FieldDef::new("name", "Name", Holds::Text).required();
        let needs = match self.0 {
            "asks for too little" => Level::Read,
            _ => Level::Write,
        };
        let mut records = vec![
            RecordDef::new("item", vec![name.clone()]).file("txt"),
            RecordDef::new("seen", vec![]).personal(),
        ];
        if self.0 == "has two of a kind" {
            records.push(records[0].clone());
        }
        Manifest {
            id: "list".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                extensions: vec!["txt".into()],
                records,
                actions: vec![
                    ActionDef::new("add", "Add").input(vec![name]).needs(needs),
                    ActionDef::new("see", "Mark as seen")
                        .on("item")
                        .needs(Level::Read),
                ],
                activity: vec![ActivityDef::new("added", "added {name}")],
                runners: vec![RunnerDef::new("tidy", When::Changed)],
                ..Kind::records("list", "List")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        if let Some(item) = &call.on {
            return Ok(Outcome::default().put(Record::new("seen", &item.id)));
        }
        let item = Record {
            kind: "item".into(),
            id: cx.new_id(),
            fields: call.input.clone(),
        };
        let out = Outcome::default().put(item.clone());
        Ok(match self.0 {
            "says nothing" => out,
            _ => out.say("added", &item),
        })
    }

    async fn run(&self, _cx: &Cx, _runner: &str, _memo: Value) -> Result<Outcome> {
        match self.0 {
            "fails with nobody looking" => Err(Error::broken("the broom is gone")),
            _ => Ok(Outcome::default()),
        }
    }

    async fn check(&self, cx: &Cx, _edits: &[Edit]) -> Result<()> {
        match cx.caller.user {
            None if self.0 == "lets nobody undo" => Err(Error::bad_input("name", "stays")),
            _ => Ok(()),
        }
    }

    async fn list(
        &self,
        _cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Thing>> {
        if !at.is_empty() {
            return Err(Error::not_found(at));
        }
        assert_ne!(self.0, "panics when it is opened");
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let all = ["a.txt", "b.txt"].map(|path| Thing {
            path: path.into(),
            what: What::File,
            bytes: (self.0 == "is never the same").then_some(call),
            changed: None,
            facts: Fields::new(),
        });
        let rest = all.into_iter().filter(|t| Some(t.path.as_str()) > after);
        Ok(rest.take(limit).collect())
    }

    async fn read(&self, _cx: &Cx, at: &str) -> Result<Body> {
        match at {
            "b.txt" if self.0 != "lists what is gone" => Ok(Body::of(at)),
            "a.txt" => Ok(Body::of(at)),
            _ => Err(Error::not_found(at)),
        }
    }

    async fn export(&self, _cx: &Cx, item: &Record) -> Result<File> {
        if self.0 == "has no file for it" {
            return Err(Error::unsupported("export"));
        }
        Ok(File {
            name: format!("{}.txt", item.id),
            bytes: item.text("name").into(),
        })
    }

    async fn health(&self, _cx: &Cx) -> Result<Health> {
        match self.0 {
            "does not know how it is" => Err(Error::broken("who knows")),
            _ => Ok(Health::Fine),
        }
    }
}

/// A page of text, working except for one flaw.
struct Page(&'static str);

#[async_trait]
impl Driver for Page {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "page".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind::file("page", "Page")],
        }
    }

    async fn check(&self, cx: &Cx, _edits: &[Edit]) -> Result<()> {
        match (self.0, &cx.caller.user) {
            ("takes nothing", _) => Err(Error::bad_input("text", "is not nice")),
            ("lets nobody undo", None) => Err(Error::bad_input("text", "stays")),
            _ => Ok(()),
        }
    }
}

async fn lived(driver: Arc<dyn Driver>, sample: Sample, flaw: &str, expected: &str) {
    let found = problems(driver, vec![sample]).await.join("\n");
    let caught = match expected {
        "" => found.is_empty(),
        _ => found.contains(expected),
    };
    assert!(caught, "{flaw}: expected {expected:?}, got {found:?}");
}

async fn list(flaw: &'static str, expected: &str) {
    let sample = Sample {
        kind: "list",
        create: Value::Null,
        steps: vec![("add", json!({ "name": "Lee" })), ("see", Value::Null)],
    };
    lived(Arc::new(List(flaw)), sample, flaw, expected).await;
}

async fn page(flaw: &'static str, expected: &str) {
    let sample = Sample {
        kind: "page",
        create: Value::Null,
        steps: vec![],
    };
    lived(Arc::new(Page(flaw)), sample, flaw, expected).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn passes_drivers_with_no_flaw() {
    tokio::join!(list("", ""), page("", ""));
}

#[tokio::test(flavor = "multi_thread")]
async fn catches_each_flaw() {
    tokio::join!(
        list("has two of a kind", "the tree does not take this driver"),
        list("says nothing", "changes something and does not say so"),
        list("asks for too little", "action add failed on its sample"),
        list("lets nobody undo", "action add cannot be taken back"),
        list("panics when it is opened", "cannot be looked at"),
        list("is never the same", "is different after only looking"),
        list("lists what is gone", "is listed and cannot be read"),
        list("has no file for it", "a item cannot be read as a file"),
        list("does not know how it is", "get_status fails"),
        list("fails with nobody looking", "the broom is gone"),
        list(
            "fails with nobody looking",
            "is stuck when nobody does anything"
        ),
        page("takes nothing", "cannot be written"),
        page("lets nobody undo", "action write cannot be taken back"),
    );
}
