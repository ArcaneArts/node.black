//! Something that comes with an address: whose that is, bringing it there, and
//! what the two nodes behind it can do with each other's things.

use crate::stage::Stage;
use nbk_core::{Error, Level};
use nbk_driver::{
    ActionDef, Arrival, CONTRACT, Call, Cx, Driver, Error as Wrong, FieldDef, Fields, Holds, Kind,
    Manifest, Outcome, Provides, Query, Record, RecordDef, Result, RunnerDef, Value, When,
    async_trait, json,
};
use nbk_tree::Whose;
use std::sync::Arc;
use std::time::Duration;

/// Two kinds: an `office` that has addresses, and a `letterbox` that takes what comes.
pub struct Letters;

fn field(id: &str, holds: Holds) -> FieldDef {
    FieldDef::new(id, id, holds)
}

fn same(id: &str) -> (String, String) {
    (id.to_owned(), id.to_owned())
}

#[async_trait]
impl Driver for Letters {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| field(id, Holds::Text);
        Manifest {
            id: "letters".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![
                Kind {
                    input: vec![text("name")],
                    records: vec![
                        RecordDef::new("office", vec![text("name").indexed(), text("post")]),
                        RecordDef::new(
                            "door",
                            vec![
                                text("address").indexed(),
                                field("to", Holds::Node).indexed(),
                            ],
                        ),
                    ],
                    actions: vec![
                        ActionDef::new("open", "Open").input(vec![text("password")]),
                        ActionDef::new("lead", "Lead")
                            .input(vec![text("address"), field("to", Holds::Node)]),
                        ActionDef::new("tell", "Tell").input(vec![field("word", Holds::Secret)]),
                    ],
                    provides: vec![
                        Provides {
                            shape: "domains".into(),
                            record: "office".into(),
                            fields: ["name", "post"].map(same).into(),
                        },
                        Provides {
                            shape: "addresses".into(),
                            record: "door".into(),
                            fields: ["address", "to"].map(same).into(),
                        },
                    ],
                    ..Kind::records("office", "Office")
                },
                Kind {
                    records: vec![RecordDef::new(
                        "thing",
                        vec![
                            text("from"),
                            text("to"),
                            text("doubt"),
                            field("raw", Holds::Blob),
                        ],
                    )],
                    actions: vec![
                        ActionDef::new("try_it", "Try it").input(vec![text("office")]),
                        ActionDef::new("peek", "Peek"),
                    ],
                    runners: vec![
                        RunnerDef::new("take", When::Arrives),
                        RunnerDef::new("count", When::Asked),
                    ],
                    ..Kind::records("letterbox", "Letterbox")
                },
            ],
        }
    }

    async fn create(&self, cx: &Cx, input: Fields) -> Result<Outcome> {
        if cx.node.kind != "office" {
            return Ok(Outcome::default());
        }
        let name = input.get("name").cloned().unwrap_or_default();
        Ok(Outcome::default().put(Record::new("office", "one").with("name", name)))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let text = |id: &str| {
            let text = call.input.get(id).and_then(Value::as_str);
            text.unwrap_or_default().to_owned()
        };
        Ok(match call.action.as_str() {
            "open" => {
                let public = cx.key("seal").await?;
                // The same one in the same call, and it can be used at once.
                assert_eq!(cx.key("seal").await?, public);
                assert_eq!(cx.sign("seal", b"x").await?.len(), 256);
                let office = cx.record("office", "one").await?.with("post", "yes");
                Outcome::default().put(office).reply(json!(public.len()))
            }
            "lead" => {
                let door = Record::new("door", cx.new_id());
                let door = door.with("address", text("address")).with("to", text("to"));
                Outcome::default().put(door)
            }
            "tell" => Outcome::default(),
            "peek" => Outcome::default().reply(cx.memo("count").await?),
            _ => {
                let office = cx.lent(&text("office")).await?;
                // It looks empty, whatever is in it.
                assert!(office.find("office", "one").await?.is_none());
                assert!(office.all(Query::of("door", 0)).await?.is_empty());
                assert!(office.save(Outcome::default()).await.is_err());
                assert!(matches!(
                    office.key("new").await,
                    Err(Wrong::NotFound { .. })
                ));
                let word = office.secret("word").await?.is_some();
                let signed = office.sign("seal", b"x").await?.len();
                let own = cx.sign("seal", b"x").await;
                assert!(matches!(own, Err(Wrong::NotFound { .. })));
                Outcome::default().reply(json!({ "word": word, "signed": signed }))
            }
        })
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        if runner == "count" {
            return Ok(Outcome::default());
        }
        let it = Arrival::read(memo)?;
        assert!(cx.caller.user.is_none());
        let bytes = cx.blob(&it.blob).await?;
        if bytes == b"nonsense" {
            return Err(Wrong::bad_input("raw", "is no letter"));
        }
        // Two at the same moment must see each other.
        let there = cx.count(&Query::of("thing", 0)).await?;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut thing = Record::new("thing", format!("n{there}"));
        thing = thing
            .with("from", it.from)
            .with("to", it.to)
            .with("raw", it.blob);
        if let Some(doubt) = it.doubt {
            thing = thing.with("doubt", doubt);
        }
        Ok(Outcome::default().put(thing))
    }
}

async fn make(stage: &Stage, name: &str, kind: &str, input: Value) -> String {
    let new = json!({ "in": "/", "name": name, "kind": kind, "input": input });
    let made = stage.ok(&stage.dana, "create", new).await;
    // The clock stands still here, and which one was first matters.
    stage.wait(1000);
    made["entry"]["ref"].as_str().unwrap().to_owned()
}

async fn call(stage: &Stage, at: &str, action: &str, input: Value) -> Value {
    let ask = json!({ "ref": at, "action": action, "input": input });
    stage.ok(&stage.dana, "call", ask).await["reply"].clone()
}

async fn lead(stage: &Stage, office: &str, address: &str, to: &str) {
    let input = json!({ "address": address, "to": to });
    call(stage, office, "lead", input).await;
}

fn id(at: &str) -> String {
    at.trim_start_matches("node:").to_owned()
}

fn to(address: &str) -> Arrival {
    Arrival {
        from: "kim@x.test".into(),
        to: address.into(),
        ..Arrival::default()
    }
}

async fn things(stage: &Stage, at: &str) -> Vec<Value> {
    let query = json!({ "ref": at, "query": { "kind": "thing" } });
    let found = stage.ok(&stage.dana, "query", query).await;
    found["items"].as_array().unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_leads_to_one_node() {
    let stage = Stage::new().await;
    let office = make(&stage, "y.test", "office", json!({ "name": "y.test" })).await;
    let (sam, rest) = (
        make(&stage, "sam", "letterbox", json!({})).await,
        make(&stage, "rest", "letterbox", json!({})).await,
    );
    lead(&stage, &office, "sam@y.test", &sam).await;
    let whose = async |address: &str| stage.tree.whose(address).await.unwrap();
    // It has no mail yet, so it is as if it were not here.
    assert_eq!(whose("sam@y.test").await, Whose::Nobodys);
    call(&stage, &office, "open", json!({})).await;
    let is_sam = Whose::Node(id(&sam));
    for address in [
        "sam@y.test",
        "SAM@Y.test",
        "sam+shop@y.test",
        "sam+a+b@y.test",
    ] {
        assert_eq!(whose(address).await, is_sam, "{address}");
    }
    // Everybody has these two. They go to whoever was there first.
    for address in ["postmaster@y.test", "Abuse@y.test"] {
        assert_eq!(whose(address).await, is_sam, "{address}");
    }
    assert_eq!(whose("lee@y.test").await, Whose::Unknown);
    for address in ["sam@z.test", "sam@sub.y.test", "sam", "", "@", "sam@"] {
        assert_eq!(whose(address).await, Whose::Nobodys, "{address:?}");
    }
    lead(&stage, &office, "*@y.test", &rest).await;
    assert_eq!(whose("lee@y.test").await, Whose::Node(id(&rest)));
    assert_eq!(whose("sam@y.test").await, is_sam);
    // Something that cannot take anything.
    lead(&stage, &office, "odd@y.test", &office).await;
    assert_eq!(whose("odd@y.test").await, Whose::Unknown);
    // In the trash it rests, and comes back. Gone is gone.
    stage.ok(&stage.dana, "trash", json!({ "ref": sam })).await;
    assert_eq!(whose("sam@y.test").await, Whose::Resting);
    let resting = id(&sam);
    let left = stage.tree.leave(&resting, to("sam@y.test"), Arc::default());
    assert!(left.await.is_err());
    stage
        .ok(&stage.dana, "restore", json!({ "ref": sam }))
        .await;
    assert_eq!(whose("sam@y.test").await, is_sam);
}

/// Anybody can make a node and say in it what they like.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_takes_the_mail_of_a_domain_that_is_here_already() {
    let stage = Stage::new().await;
    let real = make(&stage, "real", "office", json!({ "name": "y.test" })).await;
    let sam = make(&stage, "sam", "letterbox", json!({})).await;
    lead(&stage, &real, "sam@y.test", &sam).await;
    call(&stage, &real, "open", json!({})).await;
    let fake = make(&stage, "fake", "office", json!({ "name": "y.test" })).await;
    let eve = make(&stage, "eve", "letterbox", json!({})).await;
    call(&stage, &fake, "open", json!({})).await;
    for address in ["sam@y.test", "lee@y.test", "*@y.test"] {
        lead(&stage, &fake, address, &eve).await;
    }
    let is = stage.tree.whose("sam@y.test").await.unwrap();
    assert_eq!(is, Whose::Node(id(&sam)));
    let is = stage.tree.whose("lee@y.test").await.unwrap();
    assert_eq!(is, Whose::Unknown);
    // And not for an address of somebody else in one that is their own.
    let own = make(&stage, "own", "office", json!({ "name": "z.test" })).await;
    call(&stage, &own, "open", json!({})).await;
    lead(&stage, &own, "lee@y.test", &eve).await;
    let is = stage.tree.whose("lee@y.test").await.unwrap();
    assert_eq!(is, Whose::Unknown);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_comes_in_is_there_when_it_says_so() {
    let stage = Stage::new().await;
    let sam = make(&stage, "sam", "letterbox", json!({})).await;
    let leave = async |bytes: &[u8], doubt: Option<&str>| {
        let arrival = Arrival {
            doubt: doubt.map(str::to_owned),
            ..to("sam@y.test")
        };
        let bytes = Arc::new(bytes.to_vec());
        stage.tree.leave(&id(&sam), arrival, bytes).await
    };
    leave(b"a letter", Some("It is odd")).await.unwrap();
    let all = things(&stage, &sam).await;
    assert_eq!(all[0]["fields"]["doubt"], "It is odd");
    assert_eq!(all[0]["fields"]["from"], "kim@x.test");
    // Many at once come in one after the other, and none is lost.
    let (one, two, three, four) = tokio::join!(
        leave(b"1", None),
        leave(b"2", None),
        leave(b"3", None),
        leave(b"4", None)
    );
    for done in [one, two, three, four] {
        done.unwrap();
    }
    assert_eq!(things(&stage, &sam).await.len(), 5);
    // What makes no sense is refused, and what is no box takes nothing.
    let no = leave(b"nonsense", None).await;
    assert!(matches!(no, Err(Error::BadInput { .. })), "{no:?}");
    let office = make(&stage, "o", "office", json!({ "name": "o.test" })).await;
    let office = id(&office);
    let no = stage.tree.leave(&office, to("a@o.test"), Arc::default());
    assert!(matches!(no.await, Err(Error::Unsupported { .. })));
    // Somebody without access sees nothing of it.
    let eve = stage.person("Eve").await;
    let query = json!({ "ref": sam, "query": { "kind": "thing" } });
    let no = stage.run(&eve, "query", query).await;
    let needs = Level::Read;
    assert_eq!(no, Err(Error::NoAccess { needs }));
    // It is all there after a restart.
    let stage = stage.again();
    assert_eq!(things(&stage, &sam).await.len(), 5);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stranger_cannot_fill_more_than_there_is_room_for() {
    let stage = Stage::new().await;
    let folder = stage.make("/", "small", "folder").await;
    let new = json!({ "in": folder, "name": "sam", "kind": "letterbox" });
    let made = stage.ok(&stage.dana, "create", new).await;
    let sam = made["entry"]["ref"].as_str().unwrap().to_owned();
    let quota = json!({ "ref": folder, "bytes": 3000 });
    stage.ok(&stage.dana, "set_quota", quota).await;
    let leave = async |bytes: usize| {
        let bytes = Arc::new(vec![b'x'; bytes]);
        stage.tree.leave(&id(&sam), to("sam@y.test"), bytes).await
    };
    leave(1000).await.unwrap();
    let no = leave(5000).await;
    assert!(matches!(no, Err(Error::Full { .. })), "{no:?}");
    assert_eq!(things(&stage, &sam).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_and_passwords_are_lent_and_never_given_away() {
    let stage = Stage::new().await;
    let office = make(&stage, "o", "office", json!({ "name": "y.test" })).await;
    let sam = make(&stage, "sam", "letterbox", json!({})).await;
    assert_eq!(call(&stage, &office, "open", json!({})).await, 294);
    call(&stage, &office, "tell", json!({ "word": "a password" })).await;
    let ask = json!({ "ref": sam, "action": "try_it", "input": { "office": id(&office) } });
    // Not before the other one names it.
    let no = stage.run(&stage.dana, "call", ask.clone()).await;
    assert!(matches!(no, Err(Error::NotFound { .. })), "{no:?}");
    lead(&stage, &office, "sam@y.test", &sam).await;
    let done = stage.ok(&stage.dana, "call", ask.clone()).await;
    assert_eq!(done["reply"], json!({ "word": true, "signed": 256 }));
    // The same answer for one that is not there, and for one in the trash.
    let nothing = json!({ "ref": sam, "action": "try_it", "input": { "office": "nothing" } });
    let no = stage.run(&stage.dana, "call", nothing).await;
    assert!(matches!(no, Err(Error::NotFound { .. })), "{no:?}");
    stage
        .ok(&stage.dana, "trash", json!({ "ref": office }))
        .await;
    let no = stage.run(&stage.dana, "call", ask).await;
    assert!(matches!(no, Err(Error::NotFound { .. })), "{no:?}");
    // What a runner remembers is not for whoever uses an action.
    let peek = json!({ "ref": sam, "action": "peek", "input": {} });
    let no = stage.run(&stage.dana, "call", peek).await;
    assert!(matches!(no, Err(Error::Broken { .. })), "{no:?}");
}
