//! What the first drivers asked for, each with the reason they needed it.

use nbk_driver::*;
use nbk_driver_test::Rig;
use std::sync::Arc;

/// A poll with tasks and letters: a bit of every driver.
struct Poll;

#[async_trait]
impl Driver for Poll {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        let who = FieldDef::new("who", "Who", Holds::User).required();
        Manifest {
            id: "poll".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![Kind {
                records: vec![
                    RecordDef::new("vote", vec![who, text("choice")]).of("who"),
                    RecordDef::new("answer", vec![text("text")]),
                    RecordDef::new(
                        "task",
                        vec![
                            text("title").required(),
                            text("status"),
                            FieldDef::new("length", "Length", Holds::Number).worked_out(),
                        ],
                    ),
                    RecordDef::new("log", vec![text("text")]),
                ],
                actions: vec![
                    ActionDef::new("ask", "Is it open").anyone(),
                    ActionDef::new("fill_in", "Fill in")
                        .input(vec![text("text")])
                        .anyone()
                        .adds("answer"),
                    ActionDef::new("cheat", "Cheat").anyone(),
                    ActionDef::new("close", "Close"),
                    ActionDef::new("invite", "Invite").input(vec![FieldDef::new(
                        "who",
                        "Who",
                        Holds::User,
                    )]),
                ],
                activity: vec![ActivityDef::new("did", "did something")],
                notices: vec![
                    NoticeDef::new("done", "{title} is done"),
                    NoticeDef::new("invited", "you are invited").reaches(),
                ],
                runners: vec![RunnerDef {
                    id: "send".into(),
                    when: When::Always,
                }],
                ..Kind::records("poll", "Poll")
            }],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let answer = Record {
            fields: call.input.clone(),
            ..Record::new("answer", cx.new_id())
        };
        Ok(match call.action.as_str() {
            "ask" => Outcome::default().reply("yes".into()),
            "fill_in" => Outcome::default().say("did", &answer).put(answer),
            "invite" => {
                let who = call.input["who"].as_str().unwrap_or_default().to_owned();
                let file = cx
                    .put_blob("invitations", b"BEGIN:VCALENDAR".to_vec())
                    .await?;
                let out = Outcome::default().tell(To::User(who), "invited", &answer);
                out.with_file(file)
            }
            _ => Outcome::default()
                .say("did", &answer)
                .put(Record::new("log", "l").with("text", "changed")),
        })
    }

    async fn follow(&self, cx: &Cx, edits: &[Edit]) -> Result<Outcome> {
        let mut out = Outcome::default();
        for edit in edits {
            let done = |r: &Option<Record>| r.as_ref().is_some_and(|r| r.text("status") == "done");
            let task = edit.after.as_ref();
            if let Some(task) = task.filter(|_| done(&edit.after) && !done(&edit.before)) {
                let log = Record::new("log", cx.new_id()).with("text", task.text("title"));
                out = out.tell(To::Everyone, "done", task).put(log);
            }
        }
        Ok(out)
    }

    async fn show(&self, _cx: &Cx, records: Vec<Record>) -> Result<Vec<Record>> {
        let length = |r: Record| {
            let length = r.text("title").len();
            r.with("length", length)
        };
        Ok(records.into_iter().map(length).collect())
    }

    async fn run(&self, cx: &Cx, _runner: &str, memo: Value) -> Result<Outcome> {
        let after = memo.as_i64().unwrap_or_default();
        for moved in cx.changed("task", after, 100).await? {
            let Some(task) = cx.find("task", &moved.id).await? else {
                continue;
            };
            if task.text("status") == "sending" {
                // The program ended while this was on its way.
                let unsure = Record::new("task", &task.id).with("status", "unsure");
                cx.save(Outcome::default().say("did", &task).patch(unsure))
                    .await?;
                continue;
            }
            if task.text("status") != "send" {
                continue;
            }
            let sending = Record::new("task", &task.id).with("status", "sending");
            let mut out = Outcome::default().say("did", &task).patch(sending);
            out.memo = after.into();
            cx.save(out).await?;
            let ask = Ask {
                method: "POST".into(),
                path: "https://example.com".into(),
                query: String::new(),
                headers: vec![],
                body: Body::empty(),
            };
            cx.fetch(ask).await?;
        }
        Ok(Outcome::default())
    }
}

async fn poll() -> Rig {
    let rig = Rig::create(Arc::new(Poll), "poll", Value::Null).await;
    let rig = rig.unwrap();
    for (user, level) in [("sam", Level::Admin), ("lee", Level::Read)] {
        rig.give(user, Some(level));
    }
    rig
}

fn vote(id: &str, who: &str) -> Record {
    Record::new("vote", id).with("who", who)
}

#[tokio::test]
async fn read_is_enough_for_your_own_answer() {
    let rig = poll().await;
    let save = async |level, change| {
        let cx = rig.cx("lee", level);
        rig.save_for_test(&cx, Outcome::default().change(change))
            .await
    };
    let needs = Level::Write;
    let refused = Err(Error::NoAccess { needs });
    save(Level::Read, Change::Put(vote("a", "lee")))
        .await
        .unwrap();
    save(
        Level::Read,
        Change::Patch(Record::new("vote", "a").with("choice", "tea")),
    )
    .await
    .unwrap();
    // Not for somebody else, not in their name, and not handed over.
    let theirs = Change::Put(vote("b", "dana"));
    assert_eq!(save(Level::Read, theirs.clone()).await, refused);
    save(Level::Write, theirs).await.unwrap();
    for change in [
        Change::Patch(Record::new("vote", "b").with("choice", "tea")),
        Change::Put(vote("b", "lee")),
        Change::Patch(Record::new("vote", "a").with("who", "dana")),
        Change::Remove {
            kind: "vote".into(),
            id: "b".into(),
        },
        Change::Put(Record::new("answer", "x")),
    ] {
        assert_eq!(
            save(Level::Read, change.clone()).await,
            refused,
            "{change:?}"
        );
    }
    let mine = Change::Remove {
        kind: "vote".into(),
        id: "a".into(),
    };
    save(Level::Read, mine).await.unwrap();
    assert_eq!(rig.records("vote").len(), 1);
}

#[tokio::test]
async fn people_without_access_get_what_was_switched_on() {
    let rig = poll().await;
    let reply = rig.act_from_outside("dana", "ask", Value::Null).await;
    assert_eq!(reply, Ok("yes".into()));
    let text = json!({ "text": "hello" });
    rig.act_from_outside("dana", "fill_in", text).await.unwrap();
    assert_eq!(rig.records("answer").len(), 1);
    let cheat = rig.act_from_outside("dana", "cheat", Value::Null).await;
    assert!(matches!(cheat, Err(Error::Broken { .. })), "{cheat:?}");
    let closed = rig.act_from_outside("dana", "close", Value::Null).await;
    let needs = Level::Read;
    assert_eq!(closed, Err(Error::NoAccess { needs }));
    assert_eq!(rig.records("log"), []);
}

#[tokio::test]
async fn an_invitation_reaches_somebody_who_cannot_open_it() {
    let rig = poll().await;
    let who = json!({ "who": "dana" });
    rig.act(Level::Write, "invite", None, who).await.unwrap();
    assert_eq!(rig.told("dana"), ["you are invited"]);
}

#[tokio::test]
async fn what_follows_is_saved_with_the_change_of_a_device() {
    let rig = poll().await;
    let task = Record::new("task", "t")
        .with("title", "Paint")
        .with("status", "open");
    rig.from_device(Change::Put(task)).await.unwrap();
    assert_eq!(rig.records("log"), []);
    for _ in 0..2 {
        let done = Record::new("task", "t").with("status", "done");
        rig.from_device(Change::Patch(done)).await.unwrap();
    }
    assert_eq!(rig.records("log").len(), 1);
    assert_eq!(rig.told("lee"), ["Paint is done"]);
    // One step, so one undo.
    rig.undo();
    rig.undo();
    assert_eq!(rig.records("log"), []);
}

#[tokio::test]
async fn what_is_worked_out_is_only_shown() {
    let rig = poll().await;
    let task = || Record::new("task", "t").with("title", "Paint");
    let refused = rig.from_device(Change::Put(task().with("length", 9))).await;
    let why = "is worked out and cannot be set";
    assert_eq!(refused, Err(Error::bad_input("length", why)));
    rig.from_device(Change::Put(task())).await.unwrap();
    let all = Query::of("task", 10);
    let shown = rig.shown("lee", &all).await.unwrap();
    assert_eq!(shown[0].number("length"), Some(5));
    assert_eq!(rig.records("task"), [task()]);
}

#[tokio::test]
async fn an_interrupted_run_is_noticed_and_nothing_goes_twice() {
    let rig = poll().await;
    let task = Record::new("task", "t")
        .with("title", "Hello")
        .with("status", "send");
    rig.from_device(Change::Put(task)).await.unwrap();
    let status = || rig.records("task")[0].text("status").to_owned();
    // The other server does not answer, as if the program had ended there.
    rig.run("send").await.unwrap_err();
    assert_eq!(status(), "sending");
    assert_eq!(rig.asked().len(), 1);
    rig.run("send").await.unwrap();
    assert_eq!(status(), "unsure");
    assert_eq!(rig.asked().len(), 1);
    let cx = rig.cx("sam", Level::Write);
    let outside = cx.save(Outcome::default()).await;
    assert!(matches!(outside, Err(Error::Broken { .. })));
}

#[tokio::test]
async fn changes_can_be_followed_one_by_one() {
    let rig = poll().await;
    let task = |id: &str, title: &str| Record::new("task", id).with("title", title);
    for (id, title) in [("a", "1"), ("b", "1"), ("a", "2")] {
        rig.from_device(Change::Put(task(id, title))).await.unwrap();
    }
    let cx = rig.cx("sam", Level::Read);
    let seen = cx.changed("task", 0, 10).await.unwrap();
    let ids = |seen: &[Moved]| -> Vec<(String, bool)> {
        seen.iter().map(|m| (m.id.clone(), m.removed)).collect()
    };
    assert_eq!(ids(&seen), [("b".into(), false), ("a".into(), false)]);
    // An undo is a change like any other.
    rig.undo();
    rig.undo();
    let after = cx.changed("task", seen[1].rev, 10).await.unwrap();
    assert_eq!(ids(&after), [("a".into(), false), ("b".into(), true)]);
}

#[tokio::test]
async fn another_node_can_be_read_by_whoever_can_open_it() {
    let (here, there) = (poll().await, poll().await);
    let task = Record::new("task", "t").with("title", "Paint");
    there.from_device(Change::Put(task)).await.unwrap();
    here.next_to("k29x", &there);
    let title = async |user: &str| {
        let cx = here.cx(user, Level::Read);
        let other = cx.other("node:k29x#task/t").await?;
        Ok(other.record("task", "t").await?.text("title").to_owned())
    };
    assert_eq!(title("lee").await, Ok("Paint".to_owned()));
    let needs = Level::Read;
    assert_eq!(title("dana").await, Err(Error::NoAccess { needs }));
    let nobody = here.cx_for(Caller::nobody());
    let refused = nobody.other("k29x").await.map(|_| ());
    assert_eq!(refused, Err(Error::NoAccess { needs }));
}
