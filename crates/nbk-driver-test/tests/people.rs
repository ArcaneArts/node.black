//! What a driver can do for one person at a time: wait for them without anybody
//! seeing it, ask what they want to hear, and keep others off what they made.

use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;

/// A wall that people put words on, now or later.
struct Wall;

#[async_trait]
impl Driver for Wall {
    fn manifest(&self) -> Manifest {
        let text = || FieldDef::new("text", "Text", Holds::Text).required();
        let at = || FieldDef::new("at", "When", Holds::Time).required();
        let by = FieldDef::new("by", "By", Holds::User).required();
        Manifest {
            id: "wall".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![
                    RecordDef::new("word", vec![text(), by]),
                    RecordDef::new("later", vec![text(), at()]).personal(),
                    RecordDef::new("quiet", vec![]).personal(),
                ],
                actions: vec![
                    ActionDef::new("write", "Write").input(vec![text()]),
                    ActionDef::new("shout", "Shout").input(vec![text()]),
                    ActionDef::new("call", "Call").input(vec![text()]),
                    ActionDef::new("wait", "Write later").input(vec![text(), at()]),
                    ActionDef::new("hush", "Hear nothing").needs(Level::Read),
                ],
                activity: vec![ActivityDef::new("wrote", "wrote something")],
                notices: vec![
                    NoticeDef::new("wrote", "{by} wrote {text}"),
                    NoticeDef::new("called", "{by} called {text}"),
                ],
                runners: vec![RunnerDef {
                    id: "later".into(),
                    when: When::Asked,
                }],
                ..Kind::records("wall", "Wall")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let text = call.input.get("text").and_then(Value::as_str);
        let text = text.unwrap_or_default();
        Ok(match call.action.as_str() {
            "write" => write(cx, text, To::Everyone),
            "shout" => write(cx, text, To::Here),
            // Whoever is here hears it as being here, and everyone else too.
            "call" => {
                let mut out = write(cx, text, To::Here);
                let mut all = out.notices[0].clone();
                (all.to, all.id) = (To::Everyone, "called".into());
                out.notices.push(all);
                out
            }
            "wait" => {
                let mut later = Record::new("later", cx.new_id());
                later.fields = call.input.clone();
                let at = later.number("at").unwrap_or(cx.now);
                Outcome::default().put(later).wake_me("later", at)
            }
            _ => Outcome::default().put(Record::new("quiet", "all")),
        })
    }

    async fn run(&self, cx: &Cx, _runner: &str, _memo: Value) -> Result<Outcome> {
        let mut out = Outcome::default();
        if cx.caller.user.is_none() {
            return Ok(out);
        }
        for later in cx.all(Query::of("later", 0)).await? {
            let word = write(cx, later.text("text"), To::Everyone);
            out.changes.extend(word.changes);
            out.activity.extend(word.activity);
            out.notices.extend(word.notices);
            out = out.remove(&later);
        }
        Ok(out)
    }

    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        for edit in edits.iter().filter(|e| e.after.is_none()) {
            let Some(before) = edit.before.as_ref().filter(|r| r.kind == "word") else {
                continue;
            };
            // Nobody is undo, which may bring back or remove anything.
            let theirs = |user: &String| user != before.text("by");
            if cx.caller.user.as_ref().is_some_and(theirs) && cx.caller.level < Level::Admin {
                let needs = Level::Admin;
                return Err(Error::NoAccess { needs });
            }
        }
        Ok(())
    }

    async fn wants(&self, cx: &Cx, _notice: &Notice) -> Result<bool> {
        Ok(cx.find("quiet", "all").await?.is_none())
    }
}

fn write(cx: &Cx, text: &str, to: To) -> Outcome {
    let by = cx.caller.user.clone().unwrap_or_default();
    let word = Record::new("word", cx.new_id())
        .with("text", text)
        .with("by", by);
    Outcome::default()
        .say("wrote", &word)
        .tell(to, "wrote", &word)
        .put(word)
}

async fn wall() -> Rig {
    let rig = Rig::create(Arc::new(Wall), "wall", Value::Null).await;
    let rig = rig.unwrap();
    rig.give("sam", Some(Level::Admin));
    rig.give("dana", Some(Level::Write));
    rig.give("lee", Some(Level::Read));
    rig
}

#[tokio::test]
async fn what_waits_for_one_person_is_seen_by_nobody_else() {
    let rig = wall().await;
    let (now, at) = (rig.now(), rig.now() + 60_000);
    for (user, at) in [("dana", at), ("sam", at + 5_000)] {
        let later = json!({ "text": format!("from {user}"), "at": at });
        let asked = rig.act_as(user, Level::Write, "wait", None, later);
        asked.await.unwrap();
    }
    assert_eq!(rig.wakes().len(), 0);
    assert_eq!(rig.wakes_of("dana")["later"], at);
    assert_eq!(rig.wakes_of("sam")["later"], at + 5_000);
    let lee = rig.cx("lee", Level::Read);
    assert_eq!(lee.all(Query::of("later", 0)).await.unwrap(), []);
    // By itself the runner finds nothing.
    rig.run("later").await.unwrap();
    assert_eq!(rig.records("word"), []);

    rig.wake_until(at).await.unwrap();
    let words = rig.records("word");
    assert_eq!(words.len(), 1);
    assert_eq!(
        (words[0].text("text"), words[0].text("by")),
        ("from dana", "dana")
    );
    rig.wake_until(now + 120_000).await.unwrap();
    assert_eq!(rig.records("word").len(), 2);
    assert_eq!(rig.records("later"), []);
}

#[tokio::test]
async fn a_run_has_the_access_its_person_has_by_then() {
    let rig = wall().await;
    for user in ["dana", "sam"] {
        let later = json!({ "text": "hello", "at": rig.now() + 1_000 });
        let asked = rig.act_as(user, Level::Write, "wait", None, later);
        asked.await.unwrap();
    }
    rig.give("sam", None);
    rig.give("dana", Some(Level::Read));
    let needs = Level::Write;
    let refused = rig.wake_until(rig.now() + 5_000).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    rig.wake_until(rig.now() + 5_000).await.unwrap();
    assert_eq!(rig.records("word"), []);
    assert_eq!(rig.records("later").len(), 2);
}

#[tokio::test]
async fn people_choose_what_they_hear() {
    let rig = wall().await;
    rig.act_as("lee", Level::Read, "hush", None, Value::Null)
        .await
        .unwrap();
    rig.is_here("dana", true);
    rig.is_here("lee", true);
    let say = async |user, action, text| {
        let said = rig.act_as(user, Level::Write, action, None, json!({ "text": text }));
        said.await.unwrap();
    };
    say("dana", "write", "one").await;
    say("sam", "shout", "two").await;
    // Not dana's own, nothing for lee, and sam is not here for the second.
    assert_eq!(rig.told("sam"), ["dana wrote one"]);
    assert_eq!(rig.told("dana"), ["sam wrote two"]);
    assert_eq!(rig.told("lee"), Vec::<String>::new());
    // What a runner does was done by nobody, so its person hears of it too.
    let later = json!({ "text": "three", "at": rig.now() });
    let asked = rig.act_as("dana", Level::Write, "wait", None, later);
    asked.await.unwrap();
    rig.wake_until(rig.now()).await.unwrap();
    assert_eq!(rig.told("dana"), ["sam wrote two", "dana wrote three"]);
}

#[tokio::test]
async fn nobody_hears_twice_about_the_same_thing() {
    let rig = wall().await;
    rig.is_here("dana", true);
    let call = rig.act(Level::Write, "call", None, json!({ "text": "all" }));
    call.await.unwrap();
    assert_eq!(rig.told("dana"), ["sam wrote all"]);
    assert_eq!(rig.told("lee"), ["sam called all"]);
    assert_eq!(rig.notices().len(), 2);
}

#[tokio::test]
async fn the_driver_sees_what_is_about_to_be_removed() {
    let rig = wall().await;
    let wrote = rig.act(Level::Write, "write", None, json!({ "text": "mine" }));
    wrote.await.unwrap();
    let word = rig.records("word").remove(0);
    let remove = || Change::Remove {
        kind: "word".into(),
        id: word.id.clone(),
    };
    let needs = Level::Admin;
    let refused = rig.from_device_of("dana", remove()).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    assert_eq!(rig.records("word").len(), 1);
    rig.from_device_of("sam", remove()).await.unwrap();
    assert_eq!(rig.records("word"), []);
}
