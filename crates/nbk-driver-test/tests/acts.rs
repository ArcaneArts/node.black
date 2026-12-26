//! The smallest node that does something in another one: it writes down in one
//! place what arrives in another. Copy this for anything that acts for somebody.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;

struct Forward {
    flaw: &'static str,
}

#[async_trait]
impl Driver for Forward {
    fn manifest(&self) -> Manifest {
        let place = |id: &str, name: &str| FieldDef::new(id, name, Holds::Node).required();
        let way = || vec![place("from", "From"), place("to", "To")];
        let turn_on = ActionDef::new("turn_on", "Turn on").input(way());
        Manifest {
            id: "forward".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![
                    RecordDef::new("way", way()),
                    // What it did. Nothing of what was in there, because whoever
                    // can open this may not be able to open that.
                    RecordDef::new(
                        "done",
                        vec![
                            FieldDef::new("because", "Because of", Holds::Node).required(),
                            FieldDef::new("changes", "Changes", Holds::Any),
                            FieldDef::new("error", "What went wrong", Holds::Text),
                        ],
                    ),
                ],
                actions: vec![
                    // Whoever uses it is told that it will act for them.
                    match self.flaw {
                        "does not say so" => turn_on,
                        _ => turn_on.stands(),
                    },
                    ActionDef::new("turn_off", "Turn off").stands(),
                ],
                activity: vec![
                    ActivityDef::new("on", "turned it on"),
                    ActivityDef::new("off", "turned it off"),
                    ActivityDef::new("did", "passed something on"),
                ],
                runners: vec![RunnerDef::new("hear", When::Elsewhere)],
                // If a word of this changes, it does nothing until somebody turns it
                // on again.
                acts_by: match self.flaw {
                    "says nothing" => vec![],
                    _ => vec!["way".into()],
                },
                ..Kind::records("forward", "Forward")
            }],
        }
    }

    async fn act(&self, _cx: &Cx, call: &Call) -> Result<Outcome> {
        let mut way = Record::new("way", "way");
        if call.action == "turn_off" {
            return Ok(Outcome::default().say("off", &way).stand(Stand::Down));
        }
        way.fields = call.input.clone();
        let places = ["from", "to"].map(|at| way.text(at).to_owned()).into();
        let stand = Stand::Behind {
            places,
            // It adds something there, so whoever turns it on needs Write.
            changes: vec![way.text("to").to_owned()],
            avatar: None,
        };
        Ok(Outcome::default().say("on", &way).put(way).stand(stand))
    }

    async fn run(&self, cx: &Cx, _runner: &str, memo: Value) -> Result<Outcome> {
        let news = cx.happened(memo.as_i64(), 100).await?;
        let mut out = Outcome {
            // Saved with everything below, or not at all.
            memo: json!(news.last),
            ..Outcome::default()
        };
        let Some(way) = cx.find("way", "way").await? else {
            return Ok(out);
        };
        for it in news.items {
            let Done::Added { record } = &it.what else {
                continue;
            };
            // Two of these that feed each other come to an end here.
            if it.node != way.text("from") || it.rounds > 2 {
                continue;
            }
            let title = json!({ "title": record.text("title") });
            let input = json!({ "ref": way.text("to"), "action": "add", "input": title });
            let id = format!("{}-{}", it.number, record.id);
            let ran = cx
                .ask(Errand {
                    op: "call".into(),
                    input: input.as_object().cloned().unwrap_or_default(),
                    // The same whenever it is asked again, so it is done once.
                    id: id.clone(),
                    rounds: it.rounds,
                    ..Errand::default()
                })
                .await?;
            let because = format!("{}#{}/{}", it.node, record.kind, record.id);
            let done = Record::new("done", id).with("because", because);
            let error = ran.refused.map(|refused| refused.error);
            let done = done
                .with("changes", json!(ran.changes))
                .with("error", json!(error));
            out = out.say("did", &done).put(done);
        }
        Ok(out)
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(record) = item else {
            return Ok(vec![]);
        };
        Ok(vec![Piece {
            text: format!("{} {}", record.kind, record.id),
            ..Piece::default()
        }])
    }
}

fn way() -> Value {
    json!({ "from": "node:mail", "to": "node:bugs" })
}

async fn found(flaw: &'static str) -> String {
    let sample = Sample {
        kind: "forward",
        create: Value::Null,
        steps: vec![("turn_on", way()), ("turn_off", Value::Null)],
    };
    let found = problems(Arc::new(Forward { flaw }), vec![sample]).await;
    found.join("\n")
}

#[tokio::test]
async fn it_says_that_it_acts_for_somebody() {
    assert_eq!(found("").await, "");
    let quiet = found("does not say so").await;
    assert!(quiet.contains("lets the node act for you"), "{quiet}");
    let nothing = found("says nothing").await;
    assert!(nothing.contains("nothing says what it does"), "{nothing}");
    assert!(nothing.contains("waits for other places"), "{nothing}");
}

fn mail(id: &str, rounds: u32) -> Happening {
    Happening {
        number: 0,
        at: 0,
        node: "node:mail".into(),
        kind: "list".into(),
        places: vec!["node:mail".into()],
        what: Done::Added {
            record: Record::new("thing", id).with("title", "Boat leaks"),
        },
        user: None,
        rounds,
        through: None,
    }
}

#[tokio::test]
async fn it_passes_on_what_arrives_and_comes_to_an_end() {
    let rig = Rig::create(Arc::new(Forward { flaw: "" }), "forward", Value::Null).await;
    let rig = rig.unwrap();
    rig.act(Level::Write, "turn_on", None, way()).await.unwrap();
    assert_eq!(rig.behind().unwrap().stopped, None);

    rig.happens(mail("m1", 0));
    rig.happens(mail("m2", 3));
    rig.run("hear").await.unwrap();
    rig.run("hear").await.unwrap();
    let errands = rig.errands();
    assert_eq!(errands.len(), 1);
    assert_eq!(errands[0].input["input"]["title"], "Boat leaks");

    // What went wrong is written down, and only which kind of mistake it was.
    rig.will_run(Ran {
        refused: Some(Refused {
            error: "no_access".into(),
            field: None,
            why: "no access: this needs Write".into(),
            stopped: None,
        }),
        ..Ran::default()
    });
    rig.happens(mail("m3", 0));
    rig.run("hear").await.unwrap();
    let done = rig.records("done");
    assert_eq!(done.last().unwrap().text("error"), "no_access");

    // Somebody changes where it goes, on a device.
    let to = Record::new("way", "way").with("to", "node:mine");
    rig.from_device(Change::Patch(to)).await.unwrap();
    assert_eq!(rig.behind().unwrap().stopped, Some(Stopped::Changed));
}
