//! A runner beside the turns at a folder. Copying everything somewhere else can
//! take minutes, and only reads. So nobody has to wait for it.

use nbk_driver::*;
use nbk_driver_test::{Rig, Sample, problems};
use std::sync::Arc;
use tokio::sync::Notify;

/// A box of files that is copied to another place. Works, except for one flaw.
#[derive(Default)]
struct Shelf {
    flaw: &'static str,
    /// Lets the runner go on, in the test that needs it to wait.
    go: Option<Arc<Notify>>,
}

fn wrong(e: std::io::Error) -> Error {
    Error::broken(e.to_string())
}

/// What the last copy had in it.
fn copy(text: String) -> Record {
    Record::new("copy", "last").with("has", text)
}

#[async_trait]
impl Driver for Shelf {
    fn manifest(&self) -> Manifest {
        let has = || FieldDef::new("has", "Has", Holds::Text);
        let sync = match self.flaw {
            "has no folder" => SyncWay::Records,
            _ => SyncWay::Own,
        };
        Manifest {
            id: "shelf".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![RecordDef::new("copy", vec![has()])],
                actions: vec![
                    ActionDef::new("forget", "Forget the last copy").input(vec![has().required()]),
                ],
                activity: vec![
                    ActivityDef::new("copied", "copied {has}"),
                    ActivityDef::new("forgot", "forgot the last copy"),
                ],
                runners: vec![RunnerDef::new("copy", When::Every(60)).beside()],
                ..Kind::new("shelf", "Shelf", sync)
            }],
        }
    }

    async fn create(&self, cx: &Cx, _input: Fields) -> Result<Outcome> {
        if self.flaw != "has no folder" {
            std::fs::write(cx.folder().await?.join("a"), "one").map_err(wrong)?;
        }
        Ok(Outcome::default())
    }

    async fn act(&self, _cx: &Cx, call: &Call) -> Result<Outcome> {
        let new = copy(call.input["has"].as_str().unwrap_or_default().into());
        Ok(Outcome::default().say("forgot", &new).put(new))
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(copy) = item else {
            return Ok(vec![]);
        };
        Ok(vec![Piece {
            text: copy.text("has").into(),
            ..Piece::default()
        }])
    }

    async fn run(&self, cx: &Cx, _runner: &str, _memo: Value) -> Result<Outcome> {
        let folder = cx.folder().await?;
        let mut names = Vec::new();
        for entry in std::fs::read_dir(&folder).map_err(wrong)? {
            names.push(entry.map_err(wrong)?.file_name().display().to_string());
        }
        // This is where the files go somewhere else, and where it takes long.
        if let Some(go) = &self.go {
            go.notified().await;
        }
        if self.flaw == "leaves something in the folder" {
            std::fs::write(folder.join("copied"), "").map_err(wrong)?;
        }
        names.sort();
        let new = copy(names.join(" "));
        Ok(Outcome::default().say("copied", &new).put(new))
    }
}

async fn found(flaw: &'static str) -> String {
    let sample = Sample {
        kind: "shelf",
        create: Value::Null,
        steps: vec![("forget", json!({ "has": "nothing" }))],
    };
    let driver = Shelf { flaw, go: None };
    problems(Arc::new(driver), vec![sample]).await.join("\n")
}

#[tokio::test]
async fn it_may_only_read_the_folder() {
    assert_eq!(found("").await, "");
    let changes = found("leaves something in the folder").await;
    assert!(
        changes.contains("runner copy changes the folder"),
        "{changes}"
    );
    let nowhere = found("has no folder").await;
    assert!(nowhere.contains("and there is no folder"), "{nowhere}");
}

/// Actions go on meanwhile. What they change is never overwritten: the runner
/// is refused, and asked again.
#[tokio::test]
async fn an_action_during_the_run_wins() {
    let go = Arc::new(Notify::new());
    let driver = Shelf {
        flaw: "",
        go: Some(go.clone()),
    };
    let rig = Rig::create(Arc::new(driver), "shelf", Value::Null).await;
    let rig = rig.unwrap();
    let has = || rig.records("copy")[0].text("has").to_owned();
    let meanwhile = async {
        let input = json!({ "has": "nothing" });
        rig.act(Level::Write, "forget", None, input).await.unwrap();
        go.notify_one();
    };
    let (run, ()) = tokio::join!(rig.run("copy"), meanwhile);
    assert!(matches!(run, Err(Error::Conflict { .. })), "{run:?}");
    assert_eq!(has(), "nothing");
    go.notify_one();
    rig.run("copy").await.unwrap();
    assert_eq!(has(), "a");
}
