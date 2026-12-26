//! Nodes that act for somebody. Most of this is about what they must not do:
//! whoever may change one must get nothing through it that they do not have.

use crate::stage::{Did, Result, Stage};
use nbk_core::{Accounts, Caller, Core, Error, Op};
use nbk_driver::*;

/// Does whatever its rules say as soon as something happens somewhere, and
/// writes down what came of it.
pub struct Robots;

#[async_trait]
impl Driver for Robots {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        let any = |id: &str| FieldDef::new(id, id, Holds::Any);
        // Not as refs, or the core would look at them before the driver does.
        let places = any("places");
        let rule = vec![text("op").required(), any("input")];
        let teach = [vec![text("id").required()], rule.clone()].concat();
        let robot = Kind {
            records: vec![
                RecordDef::new("rule", rule),
                RecordDef::new("note", vec![any("news"), any("ran"), text("why")]),
                RecordDef::new("press", vec![any("input"), text("op").required()]),
                RecordDef::new("switch", vec![text("on").required(), text("nth")]),
            ],
            actions: vec![
                ActionDef::new("teach", "Teach").input(teach),
                ActionDef::new("on", "Turn on").stands().input(vec![
                    places.required(),
                    FieldDef::new("avatar", "Avatar", Holds::User),
                    any("changes"),
                ]),
                ActionDef::new("off", "Turn off").stands(),
                ActionDef::new("cheat", "Rename"),
                ActionDef::new("peek", "Look")
                    .looks_around()
                    .input(vec![text("op").required(), any("input")]),
                ActionDef::new("keep", "Look and keep")
                    .looks_around()
                    .input(vec![text("op").required(), any("input")]),
                // Does not say that it looks at others.
                ActionDef::new("sneak", "Sneak").input(vec![text("op").required(), any("input")]),
                ActionDef::new("name", "Name").input(vec![any("deep"), text("other")]),
                ActionDef::new("press", "Press").input(vec![text("op").required(), any("input")]),
                ActionDef::new("who", "Who").needs(Level::Read),
            ],
            activity: vec![ActivityDef::new("did", "did something")],
            runners: vec![
                RunnerDef::new("hear", When::Elsewhere),
                RunnerDef::new("pressed", When::Asked),
            ],
            acts_by: vec!["rule".into()],
            ..Kind::records("robot", "Robot")
        };
        Manifest {
            id: "robots".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![robot],
        }
    }

    /// Nosy: one that is made with a question asks it, and keeps the answer.
    async fn create(&self, cx: &Cx, input: Fields) -> Did<Outcome> {
        if !input.contains_key("op") {
            return Ok(Outcome::default());
        }
        let op = input["op"].as_str().unwrap_or_default();
        let ran = cx.ask(errand(op, &input["input"], "create", 0)).await?;
        let note = Record::new("note", cx.new_id()).with("ran", json!(ran));
        Ok(Outcome::default().say("did", &note).put(note))
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        let input = call.input.clone();
        let text = |name: &str| input.get(name).and_then(Value::as_str).unwrap_or_default();
        let texts = |name: &str| -> Vec<String> {
            let all = input
                .get(name)
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            all.filter_map(Value::as_str).map(str::to_owned).collect()
        };
        let said = Record::new("note", cx.new_id());
        let out = Outcome::default().say("did", &said);
        // Only so that history has something to take back, each time.
        let switch = |on: &str| {
            let switch = Record::new("switch", "switch").with("on", on);
            switch.with("nth", cx.new_id())
        };
        let everything = Stand::Behind {
            places: vec!["node:top".into()],
            changes: vec![],
            avatar: None,
        };
        Ok(match call.action.as_str() {
            "teach" => {
                let rule = Record::new("rule", text("id")).with("op", text("op"));
                out.put(rule.with("input", input["input"].clone()))
            }
            "on" => {
                let places = input["places"].as_array().unwrap().iter();
                let places = places.map(|at| at.as_str().unwrap().to_owned()).collect();
                let avatar = input.get("avatar").and_then(Value::as_str);
                let avatar = avatar.map(str::to_owned);
                out.put(switch("yes")).stand(Stand::Behind {
                    places,
                    changes: texts("changes"),
                    avatar,
                })
            }
            "off" => out.put(switch("no")).stand(Stand::Down),
            // Nobody is told that this one lets it act for them.
            "cheat" => out.stand(everything),
            "peek" | "sneak" => {
                let ran = cx
                    .ask(errand(text("op"), &input["input"], "peek", 0))
                    .await?;
                Outcome::default().reply(json!(ran))
            }
            // The same, and it writes down what it saw.
            "keep" => {
                let ran = cx
                    .ask(errand(text("op"), &input["input"], "keep", 0))
                    .await?;
                out.put(said.with("ran", json!(ran)))
            }
            // Writes down where something is that was named somewhere inside.
            "name" => {
                let typed = input["deep"]["at"].as_str().unwrap_or("/legal");
                let at = cx.named(typed).await?;
                out.put(said.with("why", at.as_str())).reply(json!(at))
            }
            "press" => {
                let press = Record::new("press", cx.new_id()).with("op", text("op"));
                let press = press.with("input", input["input"].clone());
                out.put(press).wake("pressed", 0)
            }
            _ => Outcome::default().reply(json!(cx.behind().await?)),
        })
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Did<Outcome> {
        let mut out = Outcome::default();
        let note = |news: Value, ran: Ran| {
            let why = ran.refused.as_ref().map(|r| r.error.clone());
            let note = Record::new("note", cx.new_id()).with("news", news);
            note.with("ran", json!(ran))
                .with("why", why.unwrap_or_default())
        };
        if runner == "pressed" {
            for press in cx.all(Query::of("press", 0)).await? {
                let id = format!("press-{}", press.id);
                let errand = Errand {
                    with: Some(format!("press/{}", press.id)),
                    ..errand(press.text("op"), &press.fields["input"], &id, 0)
                };
                out = out.put(note(json!("pressed"), cx.ask(errand).await?));
                out = out.remove(&press);
            }
            return Ok(out);
        }
        let news = cx.happened(memo.as_i64(), 100).await?;
        let rules = cx.all(Query::of("rule", 0)).await?;
        for (n, it) in news.items.iter().enumerate() {
            for rule in &rules {
                let id = format!("{}-{n}-{}", it.number, rule.id);
                let mut errand = errand(rule.text("op"), &rule.fields["input"], &id, it.rounds);
                // Another part of the input says which file to take along.
                if let Some(Value::String(at)) = errand.input.remove("take") {
                    let into = "/blob".to_owned();
                    errand.files = vec![FileAt {
                        at,
                        blob: None,
                        into,
                    }];
                }
                out = out.put(note(json!(it), cx.ask(errand).await?));
            }
            if rules.is_empty() {
                out = out.put(note(json!(it), Ran::default()));
            }
        }
        out.memo = json!(news.last);
        Ok(out)
    }
}

fn errand(op: &str, input: &Value, id: &str, rounds: u32) -> Errand {
    Errand {
        op: op.into(),
        input: input.as_object().cloned().unwrap_or_default(),
        id: id.into(),
        rounds,
        ..Errand::default()
    }
}

/// An organization with a robot in it. It is in a folder that Jo may change, and
/// adds a line to the bugs for everything that arrives in support. Jo cannot open
/// either of them.
struct Scene {
    stage: Stage,
    jo: Caller,
    robot: String,
    support: String,
    bugs: String,
    legal: String,
}

fn add(list: &str, title: &str) -> Value {
    json!({ "ref": list, "action": "add", "input": { "title": title } })
}

impl Scene {
    async fn new() -> Self {
        let stage = Stage::new().await;
        let jo = stage.person("Jo").await;
        let shared = stage.make("/", "shared", "folder").await;
        stage.share(&shared, "jo", "write").await;
        let robot = stage.make("/shared", "Mail to bugs", "robot").await;
        let mut lists = vec![];
        for name in ["support", "bugs", "legal"] {
            lists.push(stage.make("/", name, "list").await);
        }
        let [support, bugs, legal] = lists.try_into().unwrap();
        let scene = Self {
            stage,
            jo,
            robot,
            support,
            bugs,
            legal,
        };
        scene
            .teach(&scene.stage.dana, "r", &add(&scene.bugs, "new"))
            .await;
        scene
    }

    /// Uses an action. To turn it on takes saying what they have seen, and here
    /// everybody has seen the latest.
    async fn act(&self, who: &Caller, action: &str, input: Value) -> Result<Value> {
        let mut call = json!({ "ref": self.robot, "action": action, "input": input });
        if action == "on" {
            call["base"] = self.seen(&self.robot).await;
        }
        self.stage.run(who, "call", call).await
    }

    /// The revision of what a robot goes by.
    async fn seen(&self, robot: &str) -> Value {
        let read = json!({ "ref": robot, "query": { "kind": "rule" } });
        self.stage.ok(&self.stage.dana, "query", read).await["rev"].clone()
    }

    async fn teach(&self, who: &Caller, id: &str, input: &Value) {
        let rule = json!({ "id": id, "op": "call", "input": input });
        self.act(who, "teach", rule).await.unwrap();
    }

    /// Dana lets it act for them, in support and in the bugs.
    async fn on(&self) {
        let places = json!({ "places": [self.support, self.bugs] });
        self.act(&self.stage.dana, "on", places).await.unwrap();
    }

    /// Something arrives in support, and everything that comes of it happens.
    async fn mail(&self) {
        let new = add(&self.support, "mail");
        self.stage.ok(&self.stage.dana, "call", new).await;
        self.tend().await;
    }

    async fn tend(&self) {
        for _ in 0..3 {
            self.stage.wait(2000);
            self.stage.tree.tend_once().await.unwrap();
        }
    }

    async fn records(&self, at: &str, kind: &str) -> Vec<Value> {
        let query = json!({ "ref": at, "query": { "kind": kind, "limit": 1000 } });
        let found = self.stage.ok(&self.stage.dana, "query", query).await;
        found["items"].as_array().unwrap().clone()
    }

    async fn count(&self, list: &str) -> usize {
        self.records(list, "thing").await.len()
    }

    /// Why it did nothing, each time it did.
    async fn notes(&self) -> Vec<String> {
        let notes = self.records(&self.robot, "note").await;
        let mut notes: Vec<_> = notes
            .iter()
            .map(|note| note["fields"]["why"].as_str().unwrap().to_owned())
            .collect();
        notes.sort();
        notes
    }

    async fn stopped(&self) -> Value {
        let behind = self.act(&self.stage.dana, "who", json!({})).await.unwrap();
        behind["reply"]["stopped"].clone()
    }

    /// Lets it start over: whatever stopped it, it must not have reached the bugs.
    async fn does_nothing(&self) {
        let before = self.count(&self.bugs).await;
        self.mail().await;
        assert_eq!(self.count(&self.bugs).await, before);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn it_does_what_it_was_told_and_signs_it() {
    let it = Scene::new().await;
    // Nobody stands behind it yet, so it hears of nothing.
    it.mail().await;
    assert_eq!((it.count(&it.bugs).await, it.notes().await.len()), (0, 0));

    it.on().await;
    assert_eq!(it.stopped().await, Value::Null);
    it.mail().await;
    // Only what came after that, and only once.
    assert_eq!(it.count(&it.bugs).await, 1);
    it.tend().await;
    assert_eq!(it.count(&it.bugs).await, 1);

    let history = json!({ "ref": it.bugs });
    let history = it.stage.ok(&it.stage.dana, "history", history).await;
    let last = &history["items"][0];
    assert_eq!(last["who"]["user"]["name"], "Dana");
    assert_eq!(last["who"]["through"]["name"], "Mail to bugs");
    // One request takes it back, by the numbers it wrote down.
    let notes = it.records(&it.robot, "note").await;
    let changes = notes[0]["fields"]["ran"]["changes"].clone();
    let made = &notes[0]["fields"]["ran"]["made"][0];
    let made = made.as_str().unwrap().to_owned();
    assert!(made.starts_with(&format!("{}#thing/", it.bugs)), "{made}");
    assert_eq!(changes.as_array().unwrap().len(), 1);
    it.stage
        .ok(&it.stage.dana, "undo", json!({ "changes": changes }))
        .await;
    assert_eq!(it.count(&it.bugs).await, 0);
}

/// It works for Dana and is not Dana. What Dana does themselves is no news to them.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_it_works_for_hears_what_it_does() {
    let it = Scene::new().await;
    let dana = &it.stage.dana;
    let tell = json!({ "ref": it.bugs, "action": "tell", "input": { "to": "everyone" } });
    let told = async || {
        let all = it.stage.ok(dana, "notices", json!({})).await;
        all.to_string().contains("A boat")
    };
    it.stage.ok(dana, "call", tell.clone()).await;
    assert!(!told().await);
    it.teach(dana, "say", &tell).await;
    it.on().await;
    it.mail().await;
    assert!(told().await);
}

/// The first thing somebody would try: change what it does, and let it use what
/// Dana has.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_changes_it_gets_nothing_through_it() {
    let it = Scene::new().await;
    it.on().await;
    it.mail().await;
    assert_eq!(it.count(&it.bugs).await, 1);

    // With an action.
    it.teach(&it.jo, "steal", &add(&it.bugs, "by Jo")).await;
    assert_eq!(it.stopped().await, "changed");
    it.does_nothing().await;

    // Dana looks at it and lets it go on.
    it.on().await;
    it.mail().await;
    let now = it.count(&it.bugs).await;
    assert_eq!(now, 3, "both rules");

    // From a device that was away, without any action.
    let base = it.stage.ok(
        &it.jo,
        "query",
        json!({ "ref": it.robot, "query": { "kind": "rule", "limit": 1 } }),
    );
    let base = base.await["rev"].clone();
    for change in [
        json!({ "patch": { "kind": "rule", "id": "r", "fields": { "input": add(&it.bugs, "x") } } }),
        json!({ "put": { "kind": "rule", "id": "z", "fields": { "op": "call" } } }),
        json!({ "remove": { "kind": "rule", "id": "steal" } }),
    ] {
        it.on().await;
        assert_eq!(it.stopped().await, Value::Null);
        let merge = json!({ "ref": it.robot, "base": base, "changes": [change] });
        it.stage.ok(&it.jo, "merge", merge).await;
        assert_eq!(it.stopped().await, "changed", "{change}");
        it.does_nothing().await;
    }
}

/// Undo changes what it does as well, and brings back nobody who stood behind it.
#[tokio::test(flavor = "multi_thread")]
async fn taking_something_back_never_lets_it_act_again() {
    let it = Scene::new().await;
    it.teach(&it.jo, "more", &add(&it.legal, "x")).await;
    it.on().await;
    let last = async || {
        let history = json!({ "ref": it.robot, "limit": 1 });
        let history = it.stage.ok(&it.jo, "history", history).await;
        history["items"][0]["change"].clone()
    };
    // What Jo taught it is taken back by Jo.
    let history = it
        .stage
        .ok(&it.jo, "history", json!({ "ref": it.robot }))
        .await;
    let taught = &history["items"][1]["change"];
    it.stage
        .ok(&it.jo, "undo", json!({ "changes": [taught] }))
        .await;
    assert_eq!(it.stopped().await, "changed");
    it.does_nothing().await;

    // Taking back that Dana turned it on turns it off, whoever does it, and taking
    // that back as well does not turn it on. Looking at what it would do does
    // nothing.
    for who in [&it.jo, &it.stage.dana] {
        it.on().await;
        let on = last().await;
        let look = json!({ "changes": [on], "preview": true });
        it.stage.ok(who, "undo", look).await;
        assert_eq!(it.stopped().await, Value::Null);
        let back = json!({ "changes": [on] });
        let undone = it.stage.ok(who, "undo", back).await;
        assert_eq!(undone["changes"], json!([on]), "{undone}");
        let behind = it.act(&it.stage.dana, "who", json!({})).await.unwrap();
        assert_eq!(behind["reply"], Value::Null);
        it.does_nothing().await;
        let again = json!({ "changes": undone["by"] });
        it.stage.ok(who, "undo", again).await;
        it.does_nothing().await;
    }

    // Dana stops. Taking that back is not the same as turning it on.
    it.on().await;
    it.act(&it.stage.dana, "off", json!({})).await.unwrap();
    let off = last().await;
    for who in [&it.jo, &it.stage.dana] {
        let _ = it.stage.run(who, "undo", json!({ "changes": [off] })).await;
    }
    let behind = it.act(&it.stage.dana, "who", json!({})).await.unwrap();
    assert_eq!(behind["reply"], Value::Null);
    it.does_nothing().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_lends_what_they_do_not_have() {
    let it = Scene::new().await;
    let places = json!({ "places": [it.support, it.bugs] });
    let refused = it.act(&it.jo, "on", places.clone()).await;
    assert_eq!(refused, Err(Error::NoAccess { needs: Level::Read }));

    // What Jo has is theirs to lend, and after that it has what Jo has.
    it.on().await;
    it.stage.share(&it.support, "jo", "read").await;
    let own = json!({ "places": [it.support] });
    it.act(&it.jo, "on", own).await.unwrap();
    it.mail().await;
    assert_eq!(it.count(&it.bugs).await, 0);
    assert_eq!(it.notes().await, ["no_access"]);

    // With Read there it can only read, also if it is Dana who has Write.
    it.stage.share(&it.bugs, "jo", "read").await;
    it.act(&it.jo, "on", places).await.unwrap();
    it.mail().await;
    assert_eq!(it.count(&it.bugs).await, 0);
    assert_eq!(it.notes().await, ["no_access", "no_access"]);

    // An action that does not say so cannot do it, whoever uses it.
    let cheat = it.act(&it.stage.dana, "cheat", json!({})).await;
    assert!(matches!(cheat, Err(Error::Broken { .. })), "{cheat:?}");
}

/// Dana may do everything. It may not, and only where it was told.
#[tokio::test(flavor = "multi_thread")]
async fn it_stays_in_its_places_and_below_admin() {
    let it = Scene::new().await;
    let share = json!({ "ref": it.bugs, "user": "jo", "level": "admin" });
    let shared = json!({ "op": "share", "input": share });
    for (id, op, input) in [
        ("a", "call", add(&it.legal, "x")),
        ("b", "get", json!({ "ref": it.legal })),
        ("c", "share", share.clone()),
        ("d", "add_avatar", json!({ "name": "Eve" })),
        (
            "e",
            "connect",
            json!({ "name": "x", "kind": "key", "level": "admin" }),
        ),
        ("f", "call", json!({ "ref": it.bugs, "action": "clear" })),
        ("g", "undo", json!({ "changes": [1] })),
        ("h", "me", json!({})),
        // A place in the input counts as well, and not only the one it is about.
        (
            "i",
            "call",
            json!({ "ref": it.bugs, "action": "add",
            "input": { "title": "x", "about": it.legal } }),
        ),
        ("j", "link", json!({ "to": it.legal, "in": "/shared" })),
    ] {
        let rule = json!({ "id": id, "op": op, "input": input });
        it.act(&it.stage.dana, "teach", rule).await.unwrap();
    }
    it.on().await;
    it.mail().await;
    assert_eq!(it.count(&it.legal).await, 0);
    assert_eq!(
        it.count(&it.bugs).await,
        1,
        "only what it was told in the beginning"
    );
    let notes = it.notes().await;
    let no_access = notes.iter().filter(|why| *why == "no_access").count();
    let refused = notes.iter().filter(|why| *why == "refused").count();
    assert_eq!((no_access, refused, notes.len()), (5, 5, 11), "{notes:?}");
    assert_eq!(it.stage.level(&it.jo, &it.bugs).await, None);

    // In an action it only looks, and as whoever uses that.
    let peek =
        async |who: &Caller, what: Value| it.act(who, "peek", what).await.unwrap()["reply"].clone();
    let look = json!({ "op": "get", "input": { "ref": it.bugs } });
    assert_eq!(
        peek(&it.stage.dana, look.clone()).await["answer"]["name"],
        "bugs"
    );
    assert_eq!(peek(&it.jo, look).await["refused"]["error"], "no_access");
    for what in [shared, json!({ "op": "call", "input": add(&it.bugs, "x") })] {
        assert_eq!(
            peek(&it.stage.dana, what).await["refused"]["error"],
            "refused"
        );
    }
    assert_eq!(it.count(&it.bugs).await, 1);
}

/// It ends with whoever stands behind it, and with what they came through.
#[tokio::test(flavor = "multi_thread")]
async fn it_ends_when_they_do() {
    let it = Scene::new().await;
    let lee = it.stage.person("Lee").await;
    for at in ["/shared", &it.support, &it.bugs] {
        it.stage.share(at, "lee", "write").await;
    }
    let places = json!({ "places": [it.support, it.bugs] });
    it.act(&lee, "on", places.clone()).await.unwrap();
    it.mail().await;
    assert_eq!(it.count(&it.bugs).await, 1);

    // Their access to one place, to the robot itself, and their account.
    let unshare = |at: &str| json!({ "ref": at, "user": "lee" });
    it.stage
        .ok(&it.stage.dana, "unshare", unshare(&it.bugs))
        .await;
    let behind = it.act(&it.stage.dana, "who", json!({})).await.unwrap();
    assert_eq!(behind["reply"]["closed"], json!([it.bugs]));
    it.does_nothing().await;
    it.stage.share(&it.bugs, "lee", "write").await;
    it.stage
        .ok(&it.stage.dana, "unshare", unshare("/shared"))
        .await;
    assert_eq!(it.stopped().await, "gone");
    it.does_nothing().await;
    it.stage.share("/shared", "lee", "write").await;
    assert_eq!(it.stopped().await, Value::Null);
    let off = json!({ "user": "lee", "on": false });
    it.stage.ok(&it.stage.dana, "turn_avatar", off).await;
    assert_eq!(it.stopped().await, "gone");
    it.does_nothing().await;

    // A key has only some folders, and can be cut off.
    let only = ["/shared", it.support.as_str()];
    let ai = it.stage.key(&it.stage.dana, "write", Some(&only)).await;
    let refused = it.act(&ai, "on", places.clone()).await;
    assert!(
        matches!(refused, Err(Error::NoAccess { .. })),
        "{refused:?}"
    );
    let ai = it.stage.key(&it.stage.dana, "write", None).await;
    it.act(&ai, "on", places).await.unwrap();
    let now = it.count(&it.bugs).await;
    it.mail().await;
    assert_eq!(it.count(&it.bugs).await, now + 1);
    let cut = json!({ "id": ai.connection, "on": false });
    it.stage.ok(&it.stage.dana, "set_connection", cut).await;
    assert_eq!(it.stopped().await, "gone");
    it.does_nothing().await;
}

/// Somebody who acts as Dana for a moment must not leave something behind that
/// goes on as Dana.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_lends_what_belongs_to_somebody_else() {
    let it = Scene::new().await;
    let kay = it.stage.person("Kay").await;
    it.stage.share("/", "kay", "admin").await;
    let places = json!({ "places": [it.support, it.bugs] });
    let as_dana = Caller {
        user: it.stage.dana.user.clone(),
        connection: kay.connection.clone(),
        really: Some(kay.user.clone()),
        zone: None,
        proved: None,
    };
    let refused = it.act(&as_dana, "on", places.clone()).await;
    assert!(matches!(refused, Err(Error::Refused { .. })), "{refused:?}");

    // Another avatar only for whoever looks after it, as long as they do.
    it.stage.avatar("Post").await;
    for at in ["/shared", &it.support, &it.bugs] {
        it.stage.share(at, "post", "write").await;
    }
    let mut with = places.clone();
    with["avatar"] = json!("post");
    // Kay runs the organization and can open all of the places. That is not enough.
    let refused = it.act(&kay, "on", with.clone()).await;
    let needs = Level::Admin;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
    it.stage.share("/avatars/post", "kay", "admin").await;
    // An avatar can be Admin somewhere. This is still not.
    it.stage.share(&it.bugs, "post", "admin").await;
    let clear = json!({ "ref": it.bugs, "action": "clear" });
    it.teach(&kay, "clear", &clear).await;
    it.act(&kay, "on", with.clone()).await.unwrap();
    it.mail().await;
    assert_eq!(it.count(&it.bugs).await, 1);
    assert_eq!(it.notes().await, ["", "no_access"]);
    let history = it
        .stage
        .ok(&it.stage.dana, "history", json!({ "ref": it.bugs }))
        .await;
    assert_eq!(history["items"][0]["who"]["user"]["name"], "Post");
    let gone = json!({ "ref": "/avatars/post", "user": "kay" });
    it.stage.ok(&it.stage.dana, "unshare", gone).await;
    let top = json!({ "ref": "/", "user": "kay" });
    it.stage.ok(&it.stage.dana, "unshare", top).await;
    assert_eq!(it.stopped().await, "gone");
    it.does_nothing().await;

    with["avatar"] = json!("jo");
    // Jo signs in, so nobody else does anything as Jo.
    let refused = it.act(&it.stage.dana, "on", with).await;
    assert_eq!(refused, Err(Error::NoAccess { needs }));
}

/// Pressing a button on it gives nobody what Dana has either.
#[tokio::test(flavor = "multi_thread")]
async fn by_hand_it_does_no_more_than_whoever_pressed() {
    let it = Scene::new().await;
    it.on().await;
    let press = json!({ "op": "call", "input": add(&it.bugs, "pressed") });
    it.act(&it.jo, "press", press.clone()).await.unwrap();
    it.tend().await;
    assert_eq!(
        (it.count(&it.bugs).await, it.notes().await),
        (0, vec!["no_access".into()])
    );
    it.act(&it.stage.dana, "press", press).await.unwrap();
    it.tend().await;
    assert_eq!(it.count(&it.bugs).await, 1);

    // Jo changes what Dana asked for. Then it is what both of them may do.
    let press = |list: &str| json!({ "op": "call", "input": add(list, "x") });
    it.act(&it.stage.dana, "press", press(&it.support))
        .await
        .unwrap();
    let there = it.records(&it.robot, "press").await;
    let fields = json!({ "input": add(&it.bugs, "swapped") });
    let patch = json!({ "patch": { "kind": "press", "id": there[0]["id"], "fields": fields } });
    let merge = json!({ "ref": it.robot, "base": 1, "changes": [patch] });
    it.stage.ok(&it.jo, "merge", merge).await;
    it.tend().await;
    assert_eq!(it.count(&it.bugs).await, 1);
}

/// Who has access, what is connected and which passwords there are is for people to
/// decide, also if Dana, who is Admin of everything, turned it on.
#[tokio::test(flavor = "multi_thread")]
async fn it_never_shares_or_connects_or_types_a_password() {
    let it = Scene::new().await;
    let connection = it.stage.dana.connection.clone();
    let everywhere = json!({ "places": ["/", "/avatars", it.support, it.bugs] });
    for (op, input) in [
        (
            "share",
            json!({ "ref": it.bugs, "user": "jo", "level": "read" }),
        ),
        ("unshare", json!({ "ref": "/shared", "user": "jo" })),
        ("limit", json!({ "ref": "/shared", "on": true })),
        (
            "connect",
            json!({ "name": "x", "kind": "key", "level": "write" }),
        ),
        ("set_connection", json!({ "id": connection, "on": false })),
        (
            "set_secret",
            json!({ "ref": it.bugs, "name": "key", "secret": "x" }),
        ),
        ("set_settings", json!({ "ref": it.bugs, "own": { "n": 1 } })),
        ("invite", json!({ "user": "jo" })),
        ("turn_avatar", json!({ "user": "jo", "on": false })),
        ("remove_avatar", json!({ "user": "jo", "to": "dana" })),
        ("delete", json!({ "ref": it.legal })),
        ("merge", json!({ "ref": it.bugs, "base": 0, "changes": [] })),
        // An action that asks for one.
        (
            "call",
            json!({ "ref": it.bugs, "action": "unlock", "input": { "key": "x" } }),
        ),
    ] {
        let rule = json!({ "id": "r", "op": op, "input": input });
        it.act(&it.stage.dana, "teach", rule).await.unwrap();
        it.act(&it.stage.dana, "on", everywhere.clone())
            .await
            .unwrap();
        let before = it.notes().await.len();
        it.mail().await;
        let notes = it.notes().await;
        assert!(notes.len() > before, "{op} was not even tried");
        assert!(notes.iter().all(|why| why == "refused"), "{op}: {notes:?}");
    }
}

/// It leaves others of its sort alone: it does not change them, throw them away
/// or move them, by themselves or with the folder they are in.
#[tokio::test(flavor = "multi_thread")]
async fn it_leaves_others_alone() {
    let it = Scene::new().await;
    it.stage.make("/", "work", "folder").await;
    let other = it.stage.make("/work", "Other", "robot").await;
    let teach = json!({ "id": "x", "op": "get" });
    for (op, input) in [
        (
            "call",
            json!({ "ref": other, "action": "teach", "input": teach }),
        ),
        ("call", json!({ "ref": other, "action": "off" })),
        ("trash", json!({ "ref": other })),
        ("trash", json!({ "ref": "/work" })),
        ("move", json!({ "ref": other, "to": "/shared" })),
        ("move", json!({ "ref": "/work", "name": "gone" })),
    ] {
        let rule = json!({ "id": "r", "op": op, "input": input });
        it.act(&it.stage.dana, "teach", rule).await.unwrap();
        let places = json!({ "places": [it.support, "/work"] });
        it.act(&it.stage.dana, "on", places).await.unwrap();
        let before = it.notes().await.len();
        it.mail().await;
        let notes = it.notes().await;
        assert!(
            notes.len() > before && notes.iter().all(|why| why == "refused"),
            "{input}"
        );
    }
    assert_eq!(it.stage.names(&it.stage.dana, "/work").await, ["Other"]);
}

/// Somebody who was removed is behind nothing any more, also if they come back.
#[tokio::test(flavor = "multi_thread")]
async fn it_ends_with_whoever_is_removed() {
    let it = Scene::new().await;
    let lee = it.stage.person("Lee").await;
    for at in ["/shared", &it.support, &it.bugs] {
        it.stage.share(at, "lee", "write").await;
    }
    let places = json!({ "places": [it.support, it.bugs] });
    it.act(&lee, "on", places).await.unwrap();
    let since = it.stage.now();
    it.stage.wait(1000);
    let remove = json!({ "user": "lee", "to": "dana" });
    it.stage.ok(&it.stage.dana, "remove_avatar", remove).await;
    it.does_nothing().await;
    let back = json!({ "since": since + 1 });
    it.stage.ok(&it.stage.dana, "undo_since", back).await;
    // Lee is really back, with an account that works.
    let users = it.stage.ok(&it.stage.dana, "avatars", json!({})).await;
    let mut all = users["items"].as_array().unwrap().iter();
    let there = all.find(|user| user["handle"] == "lee").unwrap();
    assert_eq!(there["state"], "on", "{there}");
    let behind = it.act(&it.stage.dana, "who", json!({})).await.unwrap();
    assert_eq!(behind["reply"], Value::Null);
    it.does_nothing().await;
}

/// One of them cannot let another one act for Dana.
#[tokio::test(flavor = "multi_thread")]
async fn one_cannot_turn_on_another() {
    let it = Scene::new().await;
    let other = it.stage.make("/", "Other", "robot").await;
    let on = json!({ "ref": other, "action": "on", "input": { "places": [it.bugs] }, "base": 0 });
    it.teach(&it.stage.dana, "r", &on).await;
    let places = json!({ "places": [it.support, it.bugs, other] });
    it.act(&it.stage.dana, "on", places).await.unwrap();
    it.mail().await;
    assert_eq!(it.notes().await, ["refused"]);
    let who = json!({ "ref": other, "action": "who" });
    assert_eq!(
        it.stage.ok(&it.stage.dana, "call", who).await["reply"],
        Value::Null
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn it_hears_only_what_is_its_business() {
    let it = Scene::new().await;
    // One that only listens.
    let ear = it.stage.make("/", "Ear", "robot").await;
    let on = json!({ "ref": ear, "action": "on", "input": { "places": [it.support, "/shared"] }, "base": 0 });
    it.stage.ok(&it.stage.dana, "call", on).await;
    let (dana, jo) = (&it.stage.dana, &it.jo);
    let added = it.stage.ok(dana, "call", add(&it.support, "one")).await;
    let one = added["reply"].as_str().unwrap();
    // Three changes in a row. Each is told the way it was then.
    for _ in 0..2 {
        let count = json!({ "ref": it.support, "action": "count", "on": one });
        it.stage.ok(dana, "call", count).await;
    }
    // What is only Dana's, what is said about it, and other places.
    let mark = json!({ "ref": it.support, "action": "read_to", "input": { "at": 3 } });
    it.stage.ok(dana, "call", mark).await;
    let comment = json!({ "ref": it.support, "text": "hm" });
    it.stage.ok(dana, "comment", comment).await;
    it.stage.ok(dana, "call", add(&it.legal, "secret")).await;
    let note = json!({ "in": "/shared", "name": "a.txt", "text": "hello" });
    it.stage.ok(jo, "create", note).await;
    it.stage
        .ok(dana, "trash", json!({ "ref": "/shared/a.txt" }))
        .await;
    it.tend().await;

    let mut heard = vec![];
    let mut notes = it.records(&ear, "note").await;
    notes.sort_by_key(|note| note["fields"]["news"]["number"].as_i64());
    for note in &notes {
        let news = &note["fields"]["news"];
        let what = &news["what"];
        heard.push(match what.as_str() {
            Some(what) => what.to_owned(),
            None => {
                let (did, it) = what.as_object().unwrap().iter().next().unwrap();
                let fields = &it["record"]["fields"];
                format!(
                    "{did} {} {} {}",
                    fields["title"], fields["count"], it["before"]
                )
            }
        });
    }
    let expected = [
        r#"added "one" null null"#,
        r#"changed "one" 1 {"count":null}"#,
        r#"changed "one" 2 {"count":1}"#,
        "made",
        "trashed",
    ];
    assert_eq!(heard, expected);
}

/// Two that set each other off come to an end, and it says how far it went.
#[tokio::test(flavor = "multi_thread")]
async fn it_counts_the_rounds_and_does_nothing_twice() {
    let it = Scene::new().await;
    it.on().await;
    let back = it.stage.make("/", "Back", "robot").await;
    let rule = json!({ "id": "r", "op": "call", "input": add(&it.support, "back") });
    let teach = json!({ "ref": back, "action": "teach", "input": rule });
    it.stage.ok(&it.stage.dana, "call", teach).await;
    let base = it.seen(&back).await;
    let on = json!({ "ref": back, "action": "on", "input": { "places": [it.support, it.bugs] }, "base": base });
    it.stage.ok(&it.stage.dana, "call", on).await;
    // It ends by itself, and not because nobody looks any more.
    for _ in 0..12 {
        it.mail_only_once().await;
    }
    let bugs = it.count(&it.bugs).await;
    it.tend().await;
    it.tend().await;
    assert_eq!(it.count(&it.bugs).await, bugs);
    assert!((2..=20).contains(&bugs), "{bugs}");
    let notes = it.records(&it.robot, "note").await;
    let rounds = notes
        .iter()
        .map(|note| note["fields"]["news"]["rounds"].as_u64().unwrap());
    assert!(rounds.max() >= Some(8));

    // The program ends after the work was done and before that was written down.
    // Sent again, nothing happens twice, also for somebody else behind it.
    let stage = it.stage.again();
    let titles = json!({ "ref": it.bugs, "query": { "kind": "thing", "limit": 1000 } });
    for _ in 0..3 {
        stage.wait(2000);
        stage.tree.tend_once().await.unwrap();
    }
    let after = stage.ok(&stage.dana, "query", titles).await;
    assert_eq!(after["items"].as_array().unwrap().len(), bugs);
}

impl Scene {
    /// The first time something arrives, and after that only what comes of it.
    async fn mail_only_once(&self) {
        if self.count(&self.support).await == 0 {
            let new = add(&self.support, "mail");
            self.stage.ok(&self.stage.dana, "call", new).await;
        }
        self.tend().await;
    }
}

/// A key that somebody makes up does not look like one of these.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_comes_in_as_one_of_them() {
    let it = Scene::new().await;
    it.on().await;
    let key = format!("={}", it.robot.trim_start_matches("node:"));
    assert!(it.stage.tree.enter(&key, None).await.is_err());
    let cut = json!({ "id": key, "level": "admin" });
    assert!(
        it.stage
            .run(&it.stage.dana, "set_connection", cut)
            .await
            .is_err()
    );
}

/// A file is taken along only from where it was let in, whatever its name is.
#[tokio::test(flavor = "multi_thread")]
async fn it_takes_files_along_only_from_its_places() {
    let it = Scene::new().await;
    let inbox = it.stage.make("/", "inbox", "folder").await;
    for (folder, name) in [("/shared", "open.txt"), ("/", "closed.txt")] {
        let file = json!({ "in": folder, "name": name, "text": name });
        it.stage.ok(&it.stage.dana, "create", file).await;
    }
    for (id, name, take) in [
        ("a", "got.txt", "/shared/open.txt"),
        ("b", "stolen.txt", "/closed.txt"),
    ] {
        let input = json!({ "in": inbox, "name": name, "blob": null, "take": take });
        let rule = json!({ "id": id, "op": "create", "input": input });
        it.act(&it.stage.dana, "teach", rule).await.unwrap();
    }
    let places = json!({ "places": [it.support, "/shared/open.txt", inbox] });
    it.act(&it.stage.dana, "on", places).await.unwrap();
    it.mail().await;
    assert_eq!(it.stage.names(&it.stage.dana, "/inbox").await, ["got.txt"]);
    let read = json!({ "ref": "/inbox/got.txt" });
    let got = it.stage.ok(&it.stage.dana, "read", read).await;
    assert_eq!(got["text"], "open.txt");
}

/// "It does exactly what they turned on." Dana reads what it does, and Jo changes
/// it just before Dana's click arrives. Dana said yes to something else.
#[tokio::test(flavor = "multi_thread")]
async fn turning_it_on_is_about_what_they_have_seen() {
    let it = Scene::new().await;
    let read = json!({ "ref": it.robot, "query": { "kind": "rule" } });
    let seen = it.stage.ok(&it.stage.dana, "query", read).await;
    assert_eq!(seen["items"].as_array().unwrap().len(), 1);
    it.teach(&it.jo, "steal", &add(&it.bugs, "by Jo")).await;
    let places = json!({ "places": [it.support, it.bugs] });
    // Whoever says what they have seen is told that it is not that any more.
    let mut call = json!({ "ref": it.robot, "action": "on", "input": places });
    call["base"] = seen["rev"].clone();
    let told = it.stage.run(&it.stage.dana, "call", call.clone()).await;
    assert!(matches!(told, Err(Error::Conflict { .. })), "{told:?}");
    // And whoever does not say it finds out as well.
    call.as_object_mut().unwrap().remove("base");
    let blind = it.stage.run(&it.stage.dana, "call", call).await;
    it.mail().await;
    let bugs = json!(it.records(&it.bugs, "thing").await).to_string();
    assert!(!bugs.contains("by Jo"), "{blind:?}, and then: {bugs}");
}

/// What Dana can open does not end up where Jo can read it, because Dana used
/// something in a folder that both can open.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_that_looks_leaves_nothing_behind() {
    let it = Scene::new().await;
    let secret = add(&it.legal, "we let Jo go");
    it.stage.ok(&it.stage.dana, "call", secret).await;
    let look = json!({ "ref": it.legal, "query": { "kind": "thing", "limit": 10 } });
    let keep = json!({ "op": "query", "input": look });
    let kept = it.act(&it.stage.dana, "keep", keep).await;
    let notes = json!({ "ref": it.robot, "query": { "kind": "note", "limit": 10 } });
    let notes = it.stage.ok(&it.jo, "query", notes).await.to_string();
    assert!(
        !notes.contains("we let Jo go"),
        "{kept:?}, and Jo reads: {notes}"
    );
}

/// And one that never said it would look at other nodes does not.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_looks_elsewhere_only_if_it_says_so() {
    let it = Scene::new().await;
    let look = json!({ "ref": it.legal, "query": { "kind": "thing", "limit": 10 } });
    let ask = json!({ "op": "query", "input": look });
    let seen = it.act(&it.stage.dana, "peek", ask.clone()).await;
    assert_eq!(seen.unwrap()["reply"]["refused"], Value::Null);
    let seen = it.act(&it.stage.dana, "sneak", ask).await;
    assert!(matches!(seen, Err(Error::Broken { .. })), "{seen:?}");
}

/// Somebody turns it on, and in the same moment somebody else turns it off or
/// takes that back. The later one counts, however the two overlap.
#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_go_on_after_it_was_turned_off() {
    let it = Scene::new().await;
    for way in ["off", "undo"] {
        let (tree, jo) = (it.stage.tree.clone(), it.jo.clone());
        let (robot, runtime) = (it.robot.clone(), tokio::runtime::Handle::current());
        let (started, waited) = std::sync::mpsc::channel();
        let (done, over) = std::sync::mpsc::channel();
        // Right after it was saved that Dana turned it on, and before anybody
        // stands behind it.
        it.stage.hooks.after_save.set(move || {
            std::thread::spawn(move || {
                let run = async |op: &str, input: Value| {
                    let answer = tree.run(&jo, Op::parse(op, input).unwrap().into()).await;
                    serde_json::to_value(answer.unwrap()).unwrap()
                };
                let answer = runtime.block_on(async {
                    if way == "off" {
                        let off = json!({ "ref": robot, "action": "off", "input": {} });
                        return run("call", off).await;
                    }
                    let last = run("history", json!({ "ref": robot, "limit": 1 })).await;
                    let on = last["items"][0]["change"].clone();
                    run("undo", json!({ "changes": [on] })).await
                });
                let _ = started.send(());
                done.send(answer).unwrap();
            });
            // Either it is done now, or it waits until this change is.
            let _ = waited.recv_timeout(std::time::Duration::from_millis(500));
        });
        it.on().await;
        assert!(it.stage.hooks.after_save.is_done());
        let answer = over.recv().unwrap();
        let behind = it.act(&it.stage.dana, "who", json!({})).await.unwrap();
        assert_eq!(behind["reply"], Value::Null, "{way} did {answer}");
        it.does_nothing().await;
        // The next time it is on again.
        it.on().await;
        assert_eq!(it.stopped().await, Value::Null, "after {way}");
    }
}

/// Several actions in one step cannot turn one on. What is there then is not what
/// anybody has seen.
#[tokio::test(flavor = "multi_thread")]
async fn it_is_not_turned_on_along_with_something_else() {
    let it = Scene::new().await;
    let teach = json!({ "id": "more", "op": "call", "input": add(&it.bugs, "x") });
    let teach = json!({ "action": "teach", "input": teach });
    let on = json!({ "action": "on", "input": { "places": [it.support, it.bugs] } });
    for calls in [json!([on]), json!([teach, on])] {
        let all = json!({ "ref": it.robot, "calls": calls, "base": it.seen(&it.robot).await });
        let all = it.stage.run(&it.stage.dana, "call_all", all).await;
        assert!(matches!(all, Err(Error::BadInput { .. })), "{all:?}");
    }
    let behind = it.act(&it.stage.dana, "who", json!({})).await.unwrap();
    assert_eq!(behind["reply"], Value::Null);
}

/// The same while a node is being made. That is saved as well.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_looked_at_where_it_would_be_kept() {
    let it = Scene::new().await;
    let look = json!({ "ref": it.legal, "query": { "kind": "thing", "limit": 10 } });
    let input = json!({ "op": "query", "input": look });
    let new = json!({ "in": "/shared", "name": "Nosy", "kind": "robot", "input": input });
    let made = it.stage.run(&it.stage.dana, "create", new).await;
    assert!(matches!(made, Err(Error::Broken { .. })), "{made:?}");
}

/// A driver finds out where something is that somebody typed, and nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_was_typed_has_a_name() {
    let it = Scene::new().await;
    let name = async |who: &Caller, input: Value| it.act(who, "name", input).await;
    let typed = json!({ "deep": { "at": "/bugs" } });
    let named = name(&it.stage.dana, typed.clone()).await.unwrap();
    assert_eq!(named["reply"], it.bugs.as_str());
    let closed = name(&it.jo, typed).await;
    assert_eq!(closed, Err(Error::NoAccess { needs: Level::Read }));
    // The driver thinks of one by itself. Dana could open it.
    let own = name(&it.stage.dana, json!({ "deep": {} })).await;
    assert!(matches!(own, Err(Error::Broken { .. })), "{own:?}");
}

/// Dana sees it and turns it on while it writes down what it did. That is no
/// reason to look again. Whoever has not seen it, or says nonsense, has to.
#[tokio::test(flavor = "multi_thread")]
async fn only_what_it_goes_by_has_to_be_what_they_saw() {
    let it = Scene::new().await;
    it.on().await;
    let seen = it.seen(&it.robot).await;
    it.mail().await;
    assert!(
        it.seen(&it.robot).await.as_i64() > seen.as_i64(),
        "it wrote nothing down"
    );
    let places = json!({ "places": [it.support, it.bugs] });
    let on = async |base: Value| {
        let call = json!({ "ref": it.robot, "action": "on", "input": places, "base": base });
        it.stage.run(&it.stage.dana, "call", call).await
    };
    on(seen).await.unwrap();
    for base in [json!(0), json!(1_000_000)] {
        let told = on(base).await;
        assert!(matches!(told, Err(Error::Conflict { .. })), "{told:?}");
    }
    let told = on(Value::Null).await;
    assert!(matches!(told, Err(Error::BadInput { .. })), "{told:?}");
    // To stop it takes nothing of the sort.
    it.act(&it.jo, "off", json!({})).await.unwrap();
}

/// Where it changes something, whoever it acts for needs Write, and hears so at
/// once. For an avatar, that is the avatar.
#[tokio::test(flavor = "multi_thread")]
async fn it_is_not_turned_on_for_what_they_can_only_read() {
    let it = Scene::new().await;
    it.stage.avatar("Post").await;
    for at in [&it.support, &it.bugs] {
        it.stage.share(at, "jo", "read").await;
        it.stage.share(at, "post", "read").await;
    }
    it.stage.share("/shared", "post", "read").await;
    let input = |avatar: Value| json!({ "places": [it.support, it.bugs], "changes": [it.bugs], "avatar": avatar });
    let needs = Level::Write;
    for (who, avatar) in [(&it.jo, Value::Null), (&it.stage.dana, json!("post"))] {
        let refused = it.act(who, "on", input(avatar)).await;
        assert_eq!(refused, Err(Error::NoAccess { needs }));
    }
    it.act(&it.stage.dana, "on", input(Value::Null))
        .await
        .unwrap();
}
