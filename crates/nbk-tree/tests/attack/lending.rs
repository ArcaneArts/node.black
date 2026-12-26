//! Nodes that act for somebody, and whoever would like to have what that person
//! has. Dana lets a puppet act for them. Jo may change the puppet and the folder
//! it is in, and cannot open the vault.

use crate::ground::{Door, Ground, come_in, sign_in};
use nbk_core::{Accounts, Caller};
use nbk_driver::*;
use std::sync::Arc;

type Did<T> = nbk_driver::Result<T>;

/// Does what its rules say when something happens, or when somebody presses. A
/// rule called "slowly" holds it up twice: before it reads them, and after.
pub struct Puppets(pub Arc<Door>);

#[async_trait]
impl Driver for Puppets {
    fn manifest(&self) -> Manifest {
        let text = |id: &str| FieldDef::new(id, id, Holds::Text);
        let any = |id: &str| FieldDef::new(id, id, Holds::Any);
        let does = vec![text("op").required(), any("input")];
        let puppet = Kind {
            records: vec![
                RecordDef::new("rule", does.clone()),
                RecordDef::new("press", does.clone()),
                RecordDef::new("switch", vec![text("nth")]),
                RecordDef::new("note", vec![any("ran")]),
            ],
            actions: vec![
                ActionDef::new("on", "Turn on")
                    .stands()
                    .input(vec![any("places").required()]),
                ActionDef::new("who", "Who").needs(Level::Read),
                ActionDef::new("name", "Name").input(vec![text("at").required()]),
            ],
            activity: vec![ActivityDef::new("did", "did something")],
            runners: vec![
                RunnerDef::new("hear", When::Elsewhere),
                RunnerDef::new("pressed", When::Asked),
            ],
            acts_by: vec!["rule".into()],
            ..Kind::records("puppet", "Puppet")
        };
        Manifest {
            id: "puppets".into(),
            version: "0".into(),
            contract: CONTRACT,
            kinds: vec![puppet],
        }
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Did<Outcome> {
        if call.action == "who" {
            return Ok(Outcome::default().reply(json!(cx.behind().await?)));
        }
        if call.action == "name" {
            let at = call.input["at"].as_str().unwrap();
            return Ok(Outcome::default().reply(json!(cx.named(at).await?)));
        }
        let places = call.input["places"].as_array().unwrap().iter();
        let places = places.map(|at| at.as_str().unwrap().to_owned()).collect();
        let switch = Record::new("switch", "switch").with("nth", cx.new_id());
        let stand = Stand::Behind {
            places,
            changes: vec![],
            avatar: None,
        };
        let out = Outcome::default().say("did", &switch).put(switch);
        Ok(out.stand(stand))
    }

    /// Whatever somebody presses on a device is done as well.
    async fn follow(&self, cx: &Cx, _edits: &[Edit]) -> Did<Outcome> {
        Ok(Outcome::default().wake("pressed", cx.now))
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Did<Outcome> {
        let mut out = Outcome::default();
        let kind = if runner == "hear" { "rule" } else { "press" };
        let mut happened = vec![(0, 0)];
        if runner == "hear" {
            let news = cx.happened(memo.as_i64(), 100).await?;
            out.memo = json!(news.last);
            happened = news.items.iter().map(|it| (it.number, it.rounds)).collect();
        }
        let slowly = !happened.is_empty() && cx.find(kind, "slowly").await?.is_some();
        let wait = async || {
            if slowly {
                self.0.arrived.add_permits(1);
                self.0.open.acquire().await.unwrap().forget();
            }
        };
        wait().await;
        let all = cx.all(Query::of(kind, 0)).await?;
        wait().await;
        for (number, rounds) in happened {
            for one in all.iter().filter(|one| one.id != "slowly") {
                let press = kind == "press";
                let errand = Errand {
                    op: one.text("op").into(),
                    input: one.fields["input"].as_object().cloned().unwrap_or_default(),
                    // Whoever presses on a device chooses the ID.
                    id: match press {
                        true => one.id.clone(),
                        false => format!("{number}-{}", one.id),
                    },
                    with: press.then(|| format!("press/{}", one.id)),
                    rounds,
                    ..Errand::default()
                };
                let ran = cx.ask(errand).await?;
                out = out.put(Record::new("note", cx.new_id()).with("ran", json!(ran)));
                if press {
                    out = out.remove(one);
                }
            }
        }
        Ok(out)
    }
}

/// A folder both can change with a puppet in it, somewhere things arrive, and a
/// vault for Dana alone.
struct Scene {
    ground: Ground,
    jo: Caller,
    puppet: String,
    inbox: String,
    vault: String,
}

fn add(board: &str, title: &str) -> Value {
    json!({ "ref": board, "action": "add", "input": { "title": title } })
}

fn rule(id: &str, input: &Value) -> Value {
    json!({ "put": { "kind": "rule", "id": id, "fields": { "op": "call", "input": input } } })
}

impl Scene {
    async fn new() -> Self {
        let ground = Ground::new().await;
        let jo = ground.person("Jo").await;
        ground.make("/", "shared", "folder").await;
        ground.share("/shared", "jo", "write").await;
        let puppet = ground.make("/shared", "Helper", "puppet").await;
        let inbox = ground.make("/", "inbox", "board").await;
        let vault = ground.make("/", "vault", "board").await;
        Self {
            ground,
            jo,
            puppet,
            inbox,
            vault,
        }
    }

    /// Changes what is in the puppet, the way a device that was away does.
    async fn merge(&self, who: &Caller, changes: Value) {
        let merge = json!({ "ref": self.puppet, "base": 1_000_000, "changes": changes });
        self.ground.ok(who, "merge", merge).await;
    }

    async fn on(&self, places: Value) {
        self.on_for(&self.ground.dana, places).await;
    }

    async fn on_for(&self, who: &Caller, places: Value) {
        let rules = json!({ "ref": self.puppet, "query": { "kind": "rule" } });
        let seen = self.ground.ok(who, "query", rules).await["rev"].clone();
        let input = json!({ "places": places });
        let on = json!({ "ref": self.puppet, "action": "on", "input": input, "base": seen });
        self.ground.ok(who, "call", on).await;
    }

    /// Jo presses it, posts something a little later, and it acts for Jo. All of it
    /// ends up in a list.
    async fn busy_for(&self, jo: &Caller, list: &str) {
        self.merge(jo, json!([rule("r", &add(list, "copied"))]))
            .await;
        self.on_for(jo, json!([self.inbox, list])).await;
        let later = json!({ "ref": list, "action": "post_later", "input": { "text": "posted" } });
        self.ground.ok(jo, "call", later).await;
        let fields = json!({ "op": "call", "input": add(list, "pressed") });
        let press = json!([{ "put": { "kind": "press", "id": "p", "fields": fields } }]);
        self.merge(jo, press).await;
        self.arrives().await;
    }

    /// How a person signs in goes from one avatar to another.
    async fn move_person(&self, who: &Caller, from: &str, to: &str) -> Caller {
        let to = json!({ "user": from, "way": "person", "to": to });
        self.ground.ok(who, "take_way_in", to.clone()).await;
        let to = self.ground.tree.account(to["to"].as_str().unwrap()).await;
        sign_in(&self.ground.tree, &to.unwrap().id).await
    }

    async fn stopped(&self) -> Value {
        let who = json!({ "ref": self.puppet, "action": "who" });
        self.ground.ok(&self.ground.dana, "call", who).await["reply"]["stopped"].clone()
    }

    async fn arrives(&self) {
        let new = add(&self.inbox, "something");
        self.ground.ok(&self.ground.dana, "call", new).await;
    }

    async fn tend(&self) {
        for _ in 0..3 {
            self.ground.wait(2000);
            self.ground.tree.tend_once().await.unwrap();
        }
    }

    async fn titles(&self, board: &str) -> Vec<String> {
        let notes = json!({ "ref": board, "query": { "kind": "note", "limit": 100 } });
        let notes = self.ground.ok(&self.ground.dana, "query", notes).await;
        let all = notes["items"].as_array().unwrap().iter();
        all.map(|it| {
            it["fields"]["title"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
    }
}

/// "If anybody changed a word of it, it does nothing until somebody turns it on
/// again." Jo changes it, and changes it back once it has read that. What it does
/// then is not what Dana has seen, and by now nothing looks different. The same if
/// Dana looks at what is there again and turns it on, while it is still at it.
#[tokio::test(flavor = "multi_thread")]
async fn changing_it_and_changing_it_back_lends_nothing() {
    for (more, again) in [(false, false), (true, false), (false, true)] {
        let it = Scene::new().await;
        let good = rule("good", &add(&it.inbox, "as Dana said"));
        let slowly = rule("slowly", &json!({}));
        it.merge(&it.ground.dana, json!([good, slowly])).await;
        it.on(json!([it.inbox, it.vault])).await;
        it.arrives().await;
        it.ground.wait(2000);
        let tree = it.ground.tree.clone();
        let at_work = tokio::spawn(async move { tree.tend_once().await });
        let arrived = async || it.ground.door.arrived.acquire().await.unwrap().forget();
        arrived().await;
        // Another rule, or another text in the one that is there.
        let id = if more { "more" } else { "good" };
        let evil = rule(id, &add(&it.vault, "as Jo said"));
        it.merge(&it.jo, json!([evil])).await;
        it.ground.door.open.add_permits(1);
        // It has read all of them.
        arrived().await;
        let back = match more {
            true => json!([{ "remove": { "kind": "rule", "id": "more" } }]),
            false => json!([good]),
        };
        it.merge(&it.jo, back).await;
        if again {
            it.on(json!([it.inbox, it.vault])).await;
        }
        it.ground.door.open.add_permits(100);
        at_work.await.unwrap().unwrap();
        it.tend().await;
        assert_eq!(it.titles(&it.vault).await, [""; 0], "{more} {again}");
        let expected = if again { Value::Null } else { json!("changed") };
        assert_eq!(it.stopped().await, expected, "{more} {again}");
        // Dana looks at it, and it works again.
        it.on(json!([it.inbox, it.vault])).await;
        assert_eq!(it.stopped().await, Value::Null);
        it.arrives().await;
        it.tend().await;
        let said = it.titles(&it.inbox).await;
        assert!(said.contains(&"as Dana said".to_owned()), "{said:?}");
    }
}

/// Set off by hand it does no more than whoever pressed, also with what an action
/// leaves for later. Jo may only read the board, and what is written there for
/// later is posted by whoever wrote it, if they may.
#[tokio::test(flavor = "multi_thread")]
async fn what_waits_has_no_more_than_whoever_pressed() {
    let it = Scene::new().await;
    it.ground.share(&it.inbox, "jo", "read").await;
    it.on(json!([it.inbox])).await;
    let later = json!({ "ref": it.inbox, "action": "post_later", "input": { "text": "by Jo" } });
    let fields = json!({ "op": "call", "input": later });
    let press = json!({ "put": { "kind": "press", "id": "p1", "fields": fields } });
    it.merge(&it.jo, json!([press])).await;
    it.tend().await;
    assert_eq!(it.titles(&it.inbox).await, [""; 0]);
}

/// Every errand has an ID, and with the same one the first answer comes again. Jo
/// presses with an ID that Dana used, and must not get what Dana was told.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_is_only_for_whoever_pressed() {
    let it = Scene::new().await;
    it.on(json!([it.vault])).await;
    let press = |title: &str| {
        let fields = json!({ "op": "call", "input": add(&it.vault, title) });
        json!([{ "put": { "kind": "press", "id": "p1", "fields": fields } }])
    };
    it.merge(&it.ground.dana, press("by Dana")).await;
    it.tend().await;
    assert_eq!(it.titles(&it.vault).await, ["by Dana"]);
    it.merge(&it.jo, press("by Jo")).await;
    it.tend().await;
    let notes = json!({ "ref": it.puppet, "query": { "kind": "note", "limit": 100 } });
    let notes = it.ground.ok(&it.jo, "query", notes).await;
    let all = notes["items"].as_array().unwrap().iter();
    let mut told: Vec<_> = all
        .map(|it| &it["fields"]["ran"]["refused"]["error"])
        .collect();
    told.sort_by_key(|error| error.to_string());
    assert_eq!(told, [&json!("no_access"), &Value::Null], "{notes}");
    assert_eq!(it.titles(&it.vault).await, ["by Dana"]);
}

/// Dana throws it away. Whoever takes it out again has not asked Dana.
#[tokio::test(flavor = "multi_thread")]
async fn taking_it_out_of_the_trash_does_not_turn_it_on() {
    for (thrown, how) in [
        ("/shared/Helper", "restore"),
        ("/shared/Helper", "undo"),
        ("/shared/more", "restore"),
    ] {
        let it = Scene::new().await;
        if thrown == "/shared/more" {
            it.ground.make("/shared", "more", "folder").await;
            let into = json!({ "ref": it.puppet, "to": "/shared/more" });
            it.ground.ok(&it.ground.dana, "move", into).await;
        }
        let good = rule("good", &add(&it.vault, "for Dana"));
        it.merge(&it.ground.dana, json!([good])).await;
        it.on(json!([it.inbox, it.vault])).await;
        let node = it.ground.at(thrown).await;
        it.ground
            .ok(&it.ground.dana, "trash", json!({ "ref": node }))
            .await;
        if how == "undo" {
            let history = json!({ "ref": node, "limit": 1 });
            let last = it.ground.ok(&it.jo, "history", history).await;
            let back = json!({ "changes": [last["items"][0]["change"]] });
            it.ground.ok(&it.jo, "undo", back).await;
        } else {
            it.ground
                .ok(&it.jo, "restore", json!({ "ref": node }))
                .await;
        }
        it.arrives().await;
        it.tend().await;
        assert_eq!(it.titles(&it.vault).await, [""; 0], "{how} {thrown}");
        // Whoever had it on can hear why it does nothing.
        assert_eq!(it.stopped().await, "changed", "{how} {thrown}");
    }
}

/// Jo may only read a folder, and puts a link to something in it where new things
/// are written to. What arrives there would be changed by Dana, for Jo.
#[tokio::test(flavor = "multi_thread")]
async fn it_does_not_go_where_somebody_put_a_link() {
    let it = Scene::new().await;
    it.ground.share(&it.vault, "jo", "read").await;
    let link = json!({ "in": "/shared", "to": it.vault, "name": "new" });
    let link = it.ground.ok(&it.jo, "link", link).await;
    // An automation says "in whatever is new there", and gets the ref of that.
    let good = rule("good", &add(link["ref"].as_str().unwrap(), "by Jo"));
    it.merge(&it.ground.dana, json!([good])).await;
    it.on(json!([it.inbox, "/shared", it.vault])).await;
    it.arrives().await;
    it.tend().await;
    assert_eq!(it.titles(&it.vault).await, [""; 0]);
    // One that Dana named goes where Dana saw that it goes.
    it.on(json!([it.inbox, link["ref"]])).await;
    it.arrives().await;
    it.tend().await;
    assert_eq!(it.titles(&it.vault).await, ["by Jo"]);
}

/// "Acting as somebody ends when your own rights do." Dana presses while acting as
/// Jo. Before it is done, Dana does not run the organization any more.
#[tokio::test(flavor = "multi_thread")]
async fn a_press_ends_with_whoever_acted_as_somebody() {
    let it = Scene::new().await;
    let ada = it.ground.person("Ada").await;
    it.ground.share("/", "ada", "admin").await;
    let jos = it.ground.make("/shared", "list", "board").await;
    let rules = json!({ "ref": it.puppet, "query": { "kind": "rule" } });
    let seen = it.ground.ok(&ada, "query", rules).await["rev"].clone();
    let on =
        json!({ "ref": it.puppet, "action": "on", "input": { "places": [jos] }, "base": seen });
    it.ground.ok(&ada, "call", on).await;
    let as_jo = it.ground.dana_as("jo").await;
    let press = |id: &str| {
        let fields = json!({ "op": "call", "input": add(&jos, id) });
        json!([{ "put": { "kind": "press", "id": id, "fields": fields } }])
    };
    it.merge(&as_jo, press("in time")).await;
    it.tend().await;
    it.merge(&as_jo, press("too late")).await;
    it.ground.unshare("/", "dana").await;
    it.tend().await;
    let notes = json!({ "ref": jos, "query": { "kind": "note", "limit": 100 } });
    let notes = it.ground.ok(&ada, "query", notes).await.to_string();
    assert!(
        notes.contains("in time") && !notes.contains("too late"),
        "{notes}"
    );
}

/// Two feed each other, and what each of them writes waits a moment before it is
/// there. How many were behind it must not be forgotten on the way.
#[tokio::test(flavor = "multi_thread")]
async fn a_circle_ends_also_if_it_takes_its_time() {
    let it = Scene::new().await;
    let other = it.ground.make("/", "Other", "puppet").await;
    for (puppet, to) in [(&it.puppet, &it.vault), (&other, &it.inbox)] {
        let later = json!({ "ref": to, "action": "post_later", "input": { "text": "again" } });
        let merge = json!({ "ref": puppet, "base": 0, "changes": [rule("r", &later)] });
        let done = it.ground.ok(&it.ground.dana, "merge", merge).await;
        let input = json!({ "places": [it.inbox, it.vault] });
        let on = json!({ "ref": puppet, "action": "on", "input": input, "base": done["rev"] });
        it.ground.ok(&it.ground.dana, "call", on).await;
    }
    it.arrives().await;
    for _ in 0..25 {
        it.tend().await;
    }
    let many = it.titles(&it.vault).await.len();
    for _ in 0..5 {
        it.tend().await;
    }
    assert_eq!(it.titles(&it.vault).await.len(), many, "it never ends");
    assert!(many >= 2, "{many}");
}

/// Jo cannot open the vault, and moves what they can: the place it works in, and it
/// itself. What has the old name then is another place.
#[tokio::test(flavor = "multi_thread")]
async fn moving_what_is_around_it_lends_nothing() {
    let it = Scene::new().await;
    let out = it.ground.make("/shared", "out", "board").await;
    let by_name = add("/shared/out", "for this one");
    it.merge(&it.ground.dana, json!([rule("r", &by_name)]))
        .await;
    it.on(json!([it.inbox, "/shared/out", it.vault])).await;
    let away = json!({ "ref": out, "name": "old" });
    it.ground.ok(&it.jo, "move", away).await;
    let new = it.ground.make_as(&it.jo, "/shared", "out", "board").await;
    it.arrives().await;
    it.tend().await;
    assert_eq!(it.titles(&new).await, [""; 0]);
    // Home, where only Jo decides, is closed to it.
    let home = json!({ "ref": it.puppet, "to": "/avatars/jo" });
    let moved = it.ground.run(&it.jo, "move", home).await;
    assert!(moved.is_err(), "{moved:?}");
    assert_eq!(it.titles(&it.vault).await, [""; 0]);
}

/// Somebody types where something is, and a driver gets the ref of that. It must not
/// tell Jo anything that `get` does not.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_leads_nowhere_that_is_closed() {
    let it = Scene::new().await;
    let link = json!({ "in": "/shared", "to": it.vault, "name": "door" });
    let link = it.ground.ok(&it.ground.dana, "link", link).await["ref"].clone();
    let name = async |at: &str| {
        let ask = json!({ "ref": it.puppet, "action": "name", "input": { "at": at } });
        let named = it.ground.run(&it.jo, "call", ask).await;
        named.map(|named| named["reply"].clone())
    };
    // The link is Jo's to see, and where it leads is not.
    assert_eq!(name("/shared/door").await, Ok(link));
    for at in [
        "/shared/door/x",
        "/vault",
        "/vault/x",
        "/nothing",
        &it.vault,
    ] {
        let (named, got) = (name(at).await, it.ground.level(&it.jo, at).await);
        assert_eq!((named, got), (Err(crate::ground::NO_READ), None), "{at}");
    }
}

/// "What goes on without somebody ends with the way they came in." Jo leaves an
/// automation, a post that waits and a press behind, and signs in to another avatar.
/// None of it is done as whoever comes to Jo's avatar next, and none while nobody does.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_on_for_whoever_left_the_avatar() {
    for newcomer in [false, true] {
        let it = Scene::new().await;
        let list = it.ground.make("/shared", "list", "board").await;
        it.ground.share(&it.inbox, "jo", "write").await;
        let next = json!({ "name": "Next" });
        it.ground.ok(&it.jo, "add_avatar", next).await;
        it.busy_for(&it.jo, &list).await;
        let jo = it.move_person(&it.jo, "jo", "next").await;
        if newcomer {
            let code = it.ground.code(&it.ground.dana, "jo").await.unwrap();
            come_in(&it.ground.tree, &code).await;
        }
        it.tend().await;
        it.arrives().await;
        it.tend().await;
        assert_eq!(it.titles(&list).await, [""; 0], "a newcomer: {newcomer}");
        assert_eq!(it.stopped().await, "gone", "a newcomer: {newcomer}");
        if newcomer {
            continue;
        }
        // The same person comes back, and not only somebody.
        let again = json!({ "user": "next", "way": "person", "to": "jo" });
        it.ground.ok(&jo, "take_way_in", again).await;
        assert_eq!(it.stopped().await, Value::Null);
        it.arrives().await;
        it.tend().await;
        assert!(it.titles(&list).await.contains(&"copied".to_owned()));
    }
}

/// The same for an AI, whose way in is moved, taken off, cut off, or taken by another
/// one.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_on_for_an_ai_that_is_out() {
    for (op, input) in [
        ("take_way_in", json!({ "way": "mcp", "to": "helper" })),
        ("take_way_in", json!({ "way": "mcp" })),
        ("set_connection", json!({ "on": false })),
        ("connect", json!({ "name": "Another one", "kind": "mcp" })),
    ] {
        let it = Scene::new().await;
        let list = it.ground.make("/shared", "list", "board").await;
        it.ground.share(&it.inbox, "jo", "write").await;
        let helper = json!({ "name": "Helper" });
        it.ground.ok(&it.jo, "add_avatar", helper).await;
        let ai = json!({ "name": "Claude", "kind": "mcp" });
        let (_, ai) = it.ground.connect(&it.jo, ai).await.unwrap();
        it.busy_for(&ai, &list).await;
        let mut input = input;
        if op == "set_connection" {
            input["id"] = json!(ai.connection);
        }
        it.ground.ok(&it.jo, op, input.clone()).await;
        it.tend().await;
        it.arrives().await;
        it.tend().await;
        assert_eq!(it.titles(&list).await, [""; 0], "{op} {input}");
        assert_eq!(it.stopped().await, "gone", "{op} {input}");
    }
}

/// Dana acts as Jo, and does not run the organization any more, or not as Dana. What
/// waits in the name of Jo ends as well.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_goes_on_for_whoever_acted_as_somebody() {
    for moves in [false, true] {
        let it = Scene::new().await;
        let ada = it.ground.person("Ada").await;
        it.ground.share("/", "ada", "admin").await;
        let list = it.ground.make("/shared", "list", "board").await;
        let as_jo = it.ground.dana_as("jo").await;
        let later = json!({ "ref": list, "action": "post_later", "input": { "text": "posted" } });
        it.ground.ok(&as_jo, "call", later).await;
        if moves {
            let next = json!({ "name": "Next" });
            it.ground.ok(&it.ground.dana, "add_avatar", next).await;
            it.move_person(&it.ground.dana, "dana", "next").await;
        } else {
            it.ground.unshare("/", "dana").await;
        }
        it.tend().await;
        let notes = json!({ "ref": list, "query": { "kind": "note" } });
        let notes = it.ground.ok(&ada, "query", notes).await;
        assert_eq!(notes["items"], json!([]), "Dana moved: {moves}");
    }
}
