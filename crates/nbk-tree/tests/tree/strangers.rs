//! What a door learns at which nobody signs in, and what a driver learns about
//! nodes that are not its own: that there is one of a shape, and nothing else.

use crate::stage::Stage;
use nbk_core::Error;
use nbk_driver::{
    ActionDef, CONTRACT, Call, Cx, Driver, FieldDef, Fields, Holds, Kind, Manifest, Outcome,
    Provides, Record, RecordDef, Result, Value, async_trait, json,
};
use std::sync::atomic::Ordering;

/// Has a name that the world may ask for, and a key.
pub struct Posts;

#[async_trait]
impl Driver for Posts {
    fn manifest(&self) -> Manifest {
        let field = |id: &str, holds| FieldDef::new(id, id, holds);
        let name = || field("called", Holds::Text);
        Manifest {
            id: "posts".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                input: vec![name(), field("key", Holds::Secret)],
                records: vec![
                    RecordDef::new("sign", vec![name().indexed()]),
                    RecordDef::new("mine", vec![name()]).personal(),
                ],
                actions: vec![
                    ActionDef::new("who_has", "Who has it").input(vec![name()]),
                    ActionDef::new("prove", "Prove it").input(vec![name()]),
                ],
                provides: vec![Provides {
                    shape: "domains".into(),
                    record: "sign".into(),
                    fields: [("name".to_owned(), "called".to_owned())].into(),
                }],
                ..Kind::records("post", "Post")
            }],
        }
    }

    async fn create(&self, _: &Cx, input: Fields) -> Result<Outcome> {
        let mut sign = Record::new("sign", "one");
        sign.fields
            .extend(input.get("called").map(|v| ("called".into(), v.clone())));
        Ok(Outcome::default().put(sign))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let name = call.input.get("called").cloned().unwrap_or_default();
        let reply = match call.action.as_str() {
            "who_has" => json!(cx.known("domains", "name", name).await?),
            _ => {
                let bytes = name.as_str().unwrap_or_default().as_bytes().to_vec();
                let mac = cx.mac("key", &bytes).await?;
                mac.iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
                    .into()
            }
        };
        Ok(Outcome::default().reply(reply))
    }
}

async fn post(stage: &Stage, at: &str, name: &str, called: &str) -> String {
    // The key in the second test of RFC 4231 for HMAC with SHA-256, in Base64.
    let input = json!({ "called": called, "key": "SmVmZQ==" });
    let new = json!({ "in": at, "name": name, "kind": "post", "input": input });
    let made = stage.ok(&stage.dana, "create", new).await;
    made["entry"]["ref"].as_str().unwrap().to_owned()
}

async fn ask(stage: &Stage, at: &str, action: &str, called: &str) -> Value {
    let input = json!({ "ref": at, "action": action, "input": { "called": called } });
    stage.ok(&stage.dana, "call", input).await["reply"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shape_is_found_wherever_it_is_and_not_in_the_trash() {
    let stage = Stage::new().await;
    let folder = stage.make("/", "attic", "folder").await;
    let one = post(&stage, "/", "one", "a.test").await;
    // The clock stands still here, and the one that was made first is in front.
    stage.clock.fetch_add(1000, Ordering::SeqCst);
    let two = post(&stage, &folder, "two", "b.test").await;
    let id = |at: &str| at.trim_start_matches("node:").to_owned();
    let has = |found: &Value| found.as_array().unwrap().len();
    let found = ask(&stage, &one, "who_has", "b.test").await;
    assert_eq!(
        found,
        json!([{
            "node": id(&two), "id": "one", "fields": { "name": "b.test" }
        }])
    );
    assert_eq!(has(&ask(&stage, &one, "who_has", "c.test").await), 0);

    let served = |stage: &Stage| {
        let tree = stage.tree.clone();
        async move {
            let all = tree.served("domains").await.unwrap();
            all.into_iter().map(|one| one.node).collect::<Vec<_>>()
        }
    };
    assert_eq!(served(&stage).await, [id(&one), id(&two)]);
    // The folder around it went to the trash, and it with that.
    stage
        .ok(&stage.dana, "trash", json!({ "ref": folder }))
        .await;
    assert_eq!(served(&stage).await, [id(&one)]);
    assert_eq!(has(&ask(&stage, &one, "who_has", "b.test").await), 0);
    assert!(stage.tree.served("people").await.unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_door_gets_what_it_asks_for_by_name_and_no_secret() {
    let stage = Stage::new().await;
    let one = post(&stage, "/", "one", "a.test").await;
    let id = one.trim_start_matches("node:");
    let signs = stage.tree.records_for_strangers(id, "sign").await.unwrap();
    assert_eq!(signs[0].text("called"), "a.test");
    for not in ["mine", "nothing", "_remark"] {
        let e = stage.tree.records_for_strangers(id, not).await;
        assert!(matches!(e, Err(Error::Broken { .. })), "{not}: {e:?}");
    }
    let says = "what do ya want for nothing?";
    let known = "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843";
    assert_eq!(ask(&stage, &one, "prove", says).await, known);
    let mac = stage.tree.mac_for_door(id, "key", says.as_bytes()).await;
    let mac: String = mac
        .unwrap()
        .unwrap()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(mac, known);
    let none = stage.tree.mac_for_door(id, "other", b"x").await.unwrap();
    assert_eq!(none, None);
}
