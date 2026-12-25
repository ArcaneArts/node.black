//! A test that cannot fail is worth nothing. Each driver here is broken in one
//! way, and the kit has to notice.

use nbk_driver::*;
use nbk_driver_test::{Sample, problems};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A list of names, working except for one flaw.
struct List(&'static str);

static CALLS: AtomicU64 = AtomicU64::new(0);

#[async_trait]
impl Driver for List {
    fn manifest(&self) -> Manifest {
        let mut name = FieldDef::new("name", "Name", Holds::Text).required();
        if self.0 == "looks past a name" {
            name = name.keeps_count();
        }
        // One field that the driver counts in, and an action that takes
        // anything at all, also that field.
        let mut more = Vec::new();
        let mut asked = Vec::new();
        if self.0 == "takes a count from people" {
            let any = FieldDef::new("more", "More", Holds::Any);
            let count = FieldDef::new("at", "At", Holds::Number).keeps_count();
            more = vec![any.clone(), count];
            asked = vec![any];
        }
        let field = if self.0 == "provides a missing field" {
            "nope"
        } else {
            "name"
        };
        let mut item = RecordDef::new("item", [vec![name.clone()], more].concat()).file("txt");
        if self.0 == "closes what everybody finds" {
            item = item.closed();
        }
        Manifest {
            id: "list".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                extensions: vec!["txt".into()],
                records: vec![item, RecordDef::new("seen", vec![]).personal()],
                actions: vec![
                    ActionDef::new("add", "Add").input([vec![name], asked].concat()),
                    ActionDef::new("see", "Mark as seen")
                        .on("item")
                        .needs(Level::Read),
                ],
                activity: vec![ActivityDef::new("added", "added {name}")],
                provides: vec![Provides {
                    shape: if self.0 == "invents a shape" {
                        "names"
                    } else {
                        "people"
                    }
                    .into(),
                    record: "item".into(),
                    fields: [("name".into(), field.into())].into(),
                }],
                ..Kind::records("list", "List")
            }],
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
        let all = ["a.txt", "b.txt", "c.txt"].map(|path| Thing {
            path: path.into(),
            what: What::File,
            bytes: None,
            changed: None,
            facts: Fields::new(),
        });
        let after = after.filter(|_| self.0 != "forgets the page");
        let rest = all.into_iter().filter(|t| Some(t.path.as_str()) > after);
        Ok(rest.take(limit).collect())
    }

    /// Three commits for `a.txt`, one of them by a user, and none for the others.
    async fn past(
        &self,
        _cx: &Cx,
        at: &str,
        after: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Past>> {
        if !["a.txt", "b.txt", "c.txt"].contains(&at) && self.0 != "remembers anything" {
            return Err(Error::not_found(at));
        }
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let one = |n: i64| Past {
            id: match self.0 {
                "names two commits the same" => "c".into(),
                _ => format!("c{n}"),
            },
            at: match self.0 {
                "remembers it differently" => call as i64,
                _ => 1000 * n,
            },
            who: Author {
                user: (n == 2).then(|| "u1".into()),
                name: match self.0 {
                    "forgets who it was" => String::new(),
                    _ => "Mika Holm".into(),
                },
            },
            text: format!("Change {n}"),
        };
        let all: Vec<_> = match at {
            "b.txt" | "c.txt" => vec![],
            _ => [3, 2, 1].map(one).into(),
        };
        let from = match after {
            None => 0,
            Some(_) if self.0 == "never ends" => 1,
            Some(id) => all
                .iter()
                .position(|past| past.id == id)
                .map_or(3, |n| n + 1),
        };
        Ok(all.into_iter().skip(from).take(limit).collect())
    }

    async fn read(&self, _cx: &Cx, at: &str) -> Result<Body> {
        if !at.ends_with(".txt") && self.0 != "reads anything" {
            return Err(Error::not_found(at));
        }
        Ok(Body::of(at))
    }

    async fn read_from(&self, cx: &Cx, at: &str, from: u64) -> Result<Body> {
        let mut body = self.read(cx, at).await?;
        if self.0 != "starts anywhere" {
            body.skip(from).await?;
        }
        Ok(body)
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        if let Some(item) = &call.on {
            let seen = Outcome::default().put(Record::new("seen", &item.id));
            return Ok(match self.0 {
                "tells everyone what you saw" => seen.say("added", item),
                "changes with Read" => seen.remove(item).say("added", item),
                "wakes nobody" => seen.wake("nope", 0),
                "tells something unknown" => seen.tell(To::Admins, "nope", item),
                _ => seen,
            });
        }
        let mut item = Record {
            kind: "item".into(),
            id: cx.new_id(),
            fields: call.input.clone(),
        };
        let said = Outcome::default().say("added", &item);
        if self.0 == "makes up a field" {
            item.fields.insert("extra".into(), true.into());
        }
        let out = match self.0 {
            "says nothing" => Outcome::default(),
            "says something unknown" => Outcome::default().say("invented", &item),
            "remembers calls" => said.reply(CALLS.fetch_add(1, Ordering::SeqCst).into()),
            _ => said,
        };
        Ok(out.change(Change::Put(item)))
    }

    async fn export(&self, _cx: &Cx, item: &Record) -> Result<File> {
        let name = item.text("name");
        let name = if self.0 == "loses spaces on disk" {
            name.trim()
        } else {
            name
        };
        Ok(File {
            name: format!("{}.txt", item.id),
            bytes: name.into(),
        })
    }

    async fn import(&self, cx: &Cx, file: &File, existing: Option<&Record>) -> Result<Outcome> {
        let text = String::from_utf8(file.bytes.clone());
        let text = match self.0 {
            "panics on a damaged file" => text.unwrap(),
            _ => text.map_err(|_| Error::bad_input("file", "is not text"))?,
        };
        let id = existing.map_or_else(|| cx.new_id(), |e| e.id.clone());
        let fields = json!({ "name": text })
            .as_object()
            .cloned()
            .unwrap_or_default();
        Ok(Outcome::default().change(Change::Put(Record {
            kind: "item".into(),
            id,
            fields,
        })))
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        match item {
            Item::Record(r) if self.0 != "cannot be found" => Ok(vec![Piece {
                title: r.text("name").into(),
                ..Piece::default()
            }]),
            _ => Ok(vec![]),
        }
    }
}

async fn found(flaw: &'static str) -> String {
    let steps = if flaw == "is not tried" {
        vec![]
    } else if flaw == "takes a count from people" {
        let input = json!({ "name": " Lee ", "more": [{ "at": 3 }] });
        vec![("add", input), ("see", Value::Null)]
    } else {
        vec![("add", json!({ "name": " Lee " })), ("see", Value::Null)]
    };
    let sample = Sample {
        kind: "list",
        create: Value::Null,
        steps,
    };
    problems(Arc::new(List(flaw)), vec![sample])
        .await
        .join("\n")
}

#[tokio::test]
async fn passes_a_driver_with_no_flaw() {
    assert_eq!(found("").await, "");
}

#[tokio::test]
async fn catches_each_flaw() {
    for (flaw, expected) in [
        ("remembers anything", "knows what happened to"),
        ("remembers it differently", "has another history"),
        ("names two commits the same", "have one ID"),
        ("forgets who it was", "has no name"),
        ("never ends", "is different when read page by page"),
        ("says nothing", "changes something and does not say so"),
        (
            "says something unknown",
            "activity invented is not in the manifest",
        ),
        (
            "remembers calls",
            "gives a different answer the second time",
        ),
        ("makes up a field", "extra: there is no such field"),
        (
            "provides a missing field",
            "provides people from item.nope, which does not exist",
        ),
        ("invents a shape", "not a shape anybody knows"),
        ("forgets the page", "is different when listed page by page"),
        ("reads anything", "read something at"),
        ("starts anywhere", "is different when read from the middle"),
        (
            "tells everyone what you saw",
            "tells everyone about something personal",
        ),
        ("changes with Read", "no access: this needs Write"),
        ("wakes nobody", "runner nope is not in the manifest"),
        (
            "tells something unknown",
            "notice nope is not in the manifest",
        ),
        ("loses spaces on disk", "different after export and import"),
        ("panics on a damaged file", "the driver panicked"),
        ("cannot be found", "scrape finds no text anywhere"),
        ("is not tried", "no sample uses action add"),
        (
            "closes what everybody finds",
            "item is closed, and is a file on disk",
        ),
        (
            "closes what everybody finds",
            "item is closed, and fits a shape, by which everybody finds it",
        ),
        (
            "closes what everybody finds",
            "scrape gives a text for a item, which is closed",
        ),
        (
            "closes what everybody finds",
            "item is closed, and an action of the kind may wait",
        ),
        (
            "looks past a name",
            "item.name keeps count, and action add takes it from people",
        ),
        (
            "takes a count from people",
            "item.at keeps count, and action add takes it from people",
        ),
    ] {
        let found = found(flaw).await;
        assert!(
            found.contains(expected),
            "{flaw}: expected {expected:?}, got {found:?}"
        );
    }
}

/// A page of text, working except for one flaw. Nothing but writing to it gives
/// it any contents, so the kit has to do that.
struct Page(&'static str);

#[async_trait]
impl Driver for Page {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "page".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                Kind::file("page", "Page"),
                Kind {
                    holds_nodes: true,
                    ..Kind::file("shelf", "Shelf")
                },
            ],
        }
    }

    async fn scrape(&self, cx: &Cx, _item: &Item) -> Result<Vec<Piece>> {
        let bytes = cx.contents().await?.unwrap_or_default();
        let text = match (self.0, String::from_utf8(bytes)) {
            ("reads only text", Err(e)) => return Err(Error::broken(e.to_string())),
            ("panics on what is no text", Err(e)) => panic!("{e}"),
            ("cannot be found", _) => String::new(),
            (_, read) => read.unwrap_or_default(),
        };
        if self.0 == "chokes on nothing" && text.is_empty() {
            return Err(Error::broken("there is no first line"));
        }
        Ok(vec![Piece {
            text,
            ..Piece::default()
        }])
    }
}

#[tokio::test]
async fn writes_to_a_file_that_has_no_actions() {
    let plain = |kind| Sample {
        kind,
        create: Value::Null,
        steps: vec![],
    };
    for (flaw, expected) in [
        ("", ""),
        ("reads only text", "with no text at all in it"),
        ("reads only text", "with a letter cut in half in it"),
        ("panics on what is no text", "the driver panicked"),
        ("chokes on nothing", "with nothing in it"),
        ("cannot be found", "page: scrape finds no text anywhere"),
    ] {
        let samples = vec![plain("page"), plain("shelf")];
        let found = problems(Arc::new(Page(flaw)), samples).await.join("\n");
        let caught = match expected {
            "" => found.is_empty(),
            _ => found.contains(expected) && !found.contains("shelf"),
        };
        assert!(caught, "{flaw}: expected {expected:?}, got {found:?}");
    }
}
