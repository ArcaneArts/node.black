//! The parts of the contract that only some drivers use, on the stand-in core.

use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;

/// A table whose fields are made by whoever uses it, that also sends its rows
/// to another server later, and has a folder.
struct Table;

#[async_trait]
impl Driver for Table {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        Manifest {
            id: "table".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![
                    RecordDef::new("field", vec![text("name").required()]),
                    RecordDef::new("row", vec![]),
                ],
                actions: vec![
                    ActionDef::new("send", "Send later").input(vec![FieldDef::new(
                        "at",
                        "When",
                        Holds::Time,
                    )]),
                    ActionDef::new("sign_in", "Sign in").input(vec![FieldDef::new(
                        "password",
                        "Password",
                        Holds::Secret,
                    )]),
                ],
                activity: vec![
                    ActivityDef::new("sent", "sent {what}"),
                    ActivityDef::new("arrived", "sent files"),
                ],
                runners: vec![RunnerDef::new("send", When::Asked)],
                defined_by: Some("field".into()),
                ..Kind::new("table", "Table", SyncWay::Own)
            }],
        }
    }

    fn kind(&self, base: &Kind, defined: &[Record]) -> Result<Kind> {
        let mut kind = base.clone();
        for row in kind.records.iter_mut().filter(|r| r.id == "row") {
            let field = |f: &Record| FieldDef::new(&f.id, f.text("name"), Holds::Text);
            row.fields = defined.iter().map(field).collect();
        }
        Ok(kind)
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        match call.action.as_str() {
            "send" => {
                let at = call.input["at"].as_i64().unwrap_or(cx.now);
                Ok(Outcome::default().wake("send", at))
            }
            _ => Ok(Outcome::default().reply(call.input["password"].clone())),
        }
    }

    async fn run(&self, cx: &Cx, _runner: &str, _memo: Value) -> Result<Outcome> {
        let password = cx.secret("password").await?.unwrap_or_default();
        let ask = Ask {
            method: "POST".into(),
            path: "https://example.com/in".into(),
            query: String::new(),
            headers: vec![("authorization".into(), format!("Bearer {password}"))],
            body: Body::empty(),
        };
        let answer = cx.fetch(ask).await?;
        let sent = Record::new("row", "").with("what", i64::from(answer.status));
        Ok(Outcome::default().say("sent", &sent))
    }

    fn answers(&self, ask: &Ask) -> Option<Level> {
        (ask.path == "upload").then_some(Level::Write)
    }

    async fn answer(&self, cx: &Cx, mut ask: Ask) -> Result<Answer> {
        let mut bytes = Vec::new();
        let copied = tokio::io::copy(&mut ask.body.from, &mut bytes).await;
        copied.map_err(|e| Error::broken(e.to_string()))?;
        let to = cx.folder().await?.join("upload");
        std::fs::write(to, &bytes).map_err(|e| Error::broken(e.to_string()))?;
        Ok(Answer {
            status: 200,
            headers: vec![],
            body: Body::of("thanks"),
        })
    }

    async fn settle(&self, cx: &Cx) -> Result<Outcome> {
        let there = cx.folder().await?.join("upload").exists();
        let known = cx.find("field", "upload").await?.is_some();
        if there == known {
            return Ok(Outcome::default());
        }
        let field = Record::new("field", "upload").with("name", "Upload");
        Ok(Outcome::default().say("arrived", &field).put(field))
    }
}

async fn table() -> Rig {
    Rig::create(Arc::new(Table), "table", Value::Null)
        .await
        .unwrap()
}

#[tokio::test]
async fn people_define_the_fields() {
    let rig = table().await;
    let row = || Record::new("row", "r1").with("color", "blue");
    let refused = rig.from_device(Change::Put(row())).await;
    assert_eq!(
        refused,
        Err(Error::bad_input("color", "there is no such field"))
    );
    let field = Record::new("field", "color").with("name", "Color");
    rig.from_device(Change::Put(field)).await.unwrap();
    rig.from_device(Change::Put(row())).await.unwrap();
    let kind = rig.kind().unwrap();
    assert_eq!(kind.record("row").unwrap().fields[0].name, "Color");

    // Without the field, its value stays as it is, and the rest can change.
    let name = Record::new("field", "name").with("name", "Name");
    rig.from_device(Change::Put(name)).await.unwrap();
    let gone = Change::Remove {
        kind: "field".into(),
        id: "color".into(),
    };
    rig.from_device(gone).await.unwrap();
    let named = Record::new("row", "r1").with("name", "Boat");
    rig.from_device(Change::Patch(named)).await.unwrap();
    assert_eq!(rig.records("row")[0].text("color"), "blue");
    let other = Record::new("row", "r1").with("color", "red");
    assert!(rig.from_device(Change::Patch(other)).await.is_err());
}

#[tokio::test]
async fn the_earliest_wake_counts_and_a_secret_stays_secret() {
    let rig = table().await;
    let now = rig.now();
    let said = rig.act(
        Level::Write,
        "sign_in",
        None,
        json!({ "password": "hunter2" }),
    );
    assert!(!said.await.unwrap().to_string().contains("hunter2"));
    for at in [now + 5_000, now + 2_000, now + 9_000] {
        let later = json!({ "at": at });
        rig.act(Level::Write, "send", None, later).await.unwrap();
    }
    assert_eq!(rig.wakes()["send"], now + 2_000);
    rig.will_answer(Answer {
        status: 202,
        headers: vec![],
        body: Body::empty(),
    });
    rig.wake_until(now + 60_000).await.unwrap();
    assert_eq!(rig.activity(), ["sent 202"]);
    assert_eq!(rig.now(), now + 60_000);
    let asked = "POST https://example.com/in\nauthorization: Bearer hunter2";
    assert_eq!(rig.asked(), [asked]);
}

#[tokio::test]
async fn a_protocol_of_its_own_settles_afterwards() {
    let rig = table().await;
    let ask = || Ask {
        method: "POST".into(),
        path: "upload".into(),
        query: String::new(),
        headers: vec![],
        body: Body::of("hello"),
    };
    let refused = rig.ask(Level::Read, ask()).await;
    let needs = Level::Write;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    for _ in 0..2 {
        let done = rig.ask(Level::Write, ask()).await.unwrap();
        assert_eq!(done, (200, b"thanks".to_vec()));
    }
    assert_eq!(rig.records("field").len(), 1);
    assert_eq!(rig.activity(), ["sent files"]);
}

#[tokio::test]
async fn finds_sorts_and_counts() {
    let rig = table().await;
    for id in ["state", "name", "tags"] {
        let field = Record::new("field", id).with("name", id);
        rig.from_device(Change::Put(field)).await.unwrap();
    }
    let rows = [
        ("1", "open", "banana"),
        ("2", "done", "Apple"),
        ("3", "open", "cherry"),
        ("4", "", "date"),
    ];
    for (id, state, name) in rows {
        let row = Record::new("row", id).with("name", name);
        let row = if state.is_empty() {
            row
        } else {
            row.with("state", state)
        };
        rig.from_device(Change::Put(row)).await.unwrap();
    }
    let cx = rig.cx("sam", Level::Read);
    let ids = async |q: Query| -> String {
        let found = cx.records(&q).await.unwrap();
        found.into_iter().map(|r| r.id).collect()
    };
    let all = || Query::of("row", 10);
    assert_eq!(ids(all().up("name")).await, "2134");
    assert_eq!(ids(all().down("name")).await, "4312");
    // Missing counts as lowest.
    assert_eq!(ids(all().up("state").down("name")).await, "4231");
    assert_eq!(ids(all().only("state", Is::Equal, "open")).await, "13");
    assert_eq!(ids(all().only("state", Is::Not, "open")).await, "24");
    assert_eq!(ids(all().only("state", Is::Missing, ())).await, "4");
    assert_eq!(ids(all().only("name", Is::Has, "AN")).await, "1");
    assert_eq!(ids(all().only("name", Is::AtLeast, "c")).await, "34");
    let some = json!(["Apple", "date"]);
    assert_eq!(ids(all().only("name", Is::OneOf, some)).await, "24");

    assert_eq!(ids(all().up("state").empty_last()).await, "2134");
    let either = Test::any(vec![
        Test::only("state", Is::Equal, "done"),
        Test::only("name", Is::Has, "an"),
    ]);
    assert_eq!(ids(all().test(either)).await, "12");
    let some = json!(["4", "1", "9"]);
    assert_eq!(ids(all().only(ID, Is::OneOf, some)).await, "14");
    assert_eq!(cx.find_all("row", &["2", "x"]).await.unwrap().len(), 1);

    let counts = cx.tally(&all(), Some("state"), &[]).await.unwrap();
    let counts: Vec<_> = counts.into_iter().map(|t| (t.value, t.count)).collect();
    let expected = [(Value::Null, 1), ("done".into(), 1), ("open".into(), 2)];
    assert_eq!(counts, expected);
    assert_eq!(cx.count(&all()).await.unwrap(), 4);
}

/// A vault asks for this before it gives anything out.
#[tokio::test]
async fn somebody_shows_who_they_are_and_not_for_long() {
    use std::time::Duration;
    let rig = table().await;
    let minute = Duration::from_secs(60);
    let proved = |user: &str| rig.cx(user, Level::Admin).proved(minute);
    assert_eq!(proved("sam"), Err(Error::Prove));
    rig.proves("sam");
    assert_eq!(proved("sam"), Ok(()));
    assert_eq!(proved("lee"), Err(Error::Prove));
    rig.wait(60_000);
    assert_eq!(proved("sam"), Ok(()));
    rig.wait(1);
    assert_eq!(proved("sam"), Err(Error::Prove));
    let long = rig.cx("sam", Level::Admin).proved(60 * minute);
    assert_eq!(long, Ok(()));
    // Neither an AI nor a runner can.
    let ai = Caller {
        ai: true,
        proved: Some(rig.now()),
        ..rig.cx("sam", Level::Admin).caller
    };
    assert_eq!(rig.cx_for(ai).proved(minute), Err(Error::Prove));
    let runner = rig.cx_for(Caller::nobody());
    assert_eq!(runner.proved(minute), Err(Error::Prove));
}
