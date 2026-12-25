//! Doing the steps of a run.
//!
//! A run that goes on after a pause or a restart begins at its first step again.
//! What was done is not done twice: each thing it does has an ID made from the run
//! and the step, and whoever is asked again gives the first answer. So nothing has
//! to be kept that could be lost, and the values of earlier steps are there
//! without being written down where others could read them.

use crate::plan::{Does, Plan, Step, holds, node_of};
use crate::source::{self, attached, kind_at};
use crate::times::Clock;
use crate::value::Scope;
use crate::{fit, stored};
use nbk_driver::*;
use std::collections::BTreeMap;

/// How many things one step is done for at most.
const EACH: usize = 200;
/// How many things one run does at most.
const MOST: usize = 1000;
/// How often something that does not answer is asked again, longer each time.
const TRIES: i64 = 6;
/// How many runs are done before others get their turn.
const AT_ONCE: usize = 20;

/// How a run went on.
enum Flow {
    /// To the next step.
    On,
    /// What comes after this in the same list is left out.
    Skip,
    End(End),
}

enum End {
    Wait(Time),
    Failed(Failed),
    /// Something does not answer. It is asked again later.
    Later(String),
}

/// What went wrong.
struct Failed {
    step: String,
    /// What people call that step.
    title: String,
    error: String,
    field: Option<String>,
    /// In words, with what may only be told to whoever it acts for.
    why: String,
}

struct Walk<'a> {
    cx: &'a Cx,
    run: Record,
    scope: Scope,
    /// What each step did, by its place.
    log: Fields,
    changes: Vec<i64>,
    done: usize,
    /// Whether it did anything, also if that changed nothing.
    did: bool,
    kinds: BTreeMap<String, Option<Kind>>,
}

fn failed(step: &Step, error: &str, field: Option<String>, why: impl Into<String>) -> Flow {
    Flow::End(End::Failed(Failed {
        step: step.id.clone(),
        title: match step.title.as_str() {
            "" => step.id.clone(),
            title => title.to_owned(),
        },
        error: error.into(),
        field,
        why: why.into(),
    }))
}

/// A value that could not be put together.
fn bad(step: &Step, e: Error) -> Flow {
    match e {
        Error::BadInput { field, why } => failed(step, "bad_input", Some(field), why),
        e => failed(step, "broken", None, e.to_string()),
    }
}

impl Walk<'_> {
    fn with(&self) -> Option<String> {
        let press = self.run.text("press");
        (!press.is_empty()).then(|| format!("press/{press}"))
    }

    fn note(&mut self, at: &str, what: Value) {
        self.log.insert(at.to_owned(), what);
    }

    async fn steps(&mut self, all: &[Step], inside: &str) -> Result<Flow> {
        for step in all {
            let at = format!("{inside}{}", step.id);
            match Box::pin(self.step(step, &at)).await? {
                Flow::On => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::On)
    }

    async fn step(&mut self, step: &Step, at: &str) -> Result<Flow> {
        self.done += 1;
        if self.done > MOST {
            let why = format!("one run does at most {MOST} things");
            return Ok(failed(step, "too_many", None, why));
        }
        match &step.does {
            Does::Do(op, input) => self.operation(step, at, op, input).await,
            Does::Find {
                at: place,
                record,
                only,
                most,
            } => {
                let place = match self.scope.text(place) {
                    Ok(place) => place,
                    Err(e) => return Ok(bad(step, e)),
                };
                let query = json!({ "ref": place, "query": { "kind": record, "limit": 1000 } });
                let ran = match self.ask("query", query, "", vec![]).await {
                    Ok(ran) => ran,
                    Err(e) => return Ok(Flow::End(End::Later(e.to_string()))),
                };
                if let Some(refused) = ran.refused {
                    return Ok(refused_by(self.cx, step, refused));
                }
                let mut found = Vec::new();
                for item in ran.answer["items"].as_array().into_iter().flatten() {
                    let Ok(record) = serde_json::from_value::<Record>(item.clone()) else {
                        continue;
                    };
                    let value = Value::Object(source::of_record(node_of(&place), &record));
                    let outer = self.scope.values.insert("each".into(), value.clone());
                    let fits = holds(only, &self.scope);
                    self.back(outer);
                    match fits {
                        Ok(true) => found.push(value),
                        Ok(false) => {}
                        Err(e) => return Ok(bad(step, e)),
                    }
                    if found.len() == *most {
                        break;
                    }
                }
                // How many there are is not for everybody who can open this.
                self.did |= !found.is_empty();
                self.note(at, json!({ "state": "done" }));
                self.scope.values.insert(step.id.clone(), found.into());
                Ok(Flow::On)
            }
            Does::Tell { who, text } => self.tell(step, at, who, text).await,
            Does::Wait(time) => {
                let until = match self.log.get(at).and_then(|it| it["until"].as_i64()) {
                    Some(until) => until,
                    None => self.cx.now + time,
                };
                Ok(self.wait(at, until))
            }
            Does::Until(until) => match self.scope.text(until) {
                Ok(text) => match self.moment(&text) {
                    Some(until) => Ok(self.wait(at, until)),
                    None => Ok(failed(
                        step,
                        "bad_input",
                        Some("until".into()),
                        "is no time",
                    )),
                },
                Err(e) => Ok(bad(step, e)),
            },
            Does::OnlyIf(only) => {
                // What was decided before a pause stays.
                let known = self.log.get(at).map(|it| it["state"] == "done");
                let fits = match known {
                    Some(known) => known,
                    None => match holds(only, &self.scope) {
                        Ok(fits) => fits,
                        Err(e) => return Ok(bad(step, e)),
                    },
                };
                self.note(
                    at,
                    json!({ "state": if fits { "done" } else { "skipped" } }),
                );
                Ok(if fits { Flow::On } else { Flow::Skip })
            }
            Does::Each(over, steps) => {
                let all = match self.scope.fill(over) {
                    Ok(Value::Array(all)) => all,
                    Ok(Value::Null) => vec![],
                    Ok(one) => vec![one],
                    Err(e) => return Ok(bad(step, e)),
                };
                if all.len() > EACH {
                    let why = format!(
                        "there are {} of them, and at most {EACH} are done",
                        all.len()
                    );
                    return Ok(failed(step, "too_many", None, why));
                }
                self.did |= !all.is_empty();
                self.note(at, json!({ "state": "done" }));
                for (n, one) in all.into_iter().enumerate() {
                    let outer = self.scope.values.insert("each".into(), one);
                    let flow = self.steps(steps, &format!("{at}.{n}.")).await?;
                    self.back(outer);
                    if let Flow::End(end) = flow {
                        return Ok(Flow::End(end));
                    }
                }
                Ok(Flow::On)
            }
        }
    }

    /// Puts back what `each` was before.
    fn back(&mut self, outer: Option<Value>) {
        match outer {
            Some(outer) => self.scope.values.insert("each".into(), outer),
            None => self.scope.values.remove("each"),
        };
    }

    fn moment(&self, text: &str) -> Option<Time> {
        text.trim()
            .parse()
            .ok()
            .or_else(|| self.scope.clock.start_of(text.trim()))
    }

    fn wait(&mut self, at: &str, until: Time) -> Flow {
        let over = until <= self.cx.now;
        let state = if over { "done" } else { "waiting" };
        self.note(at, json!({ "state": state, "until": until }));
        match over {
            true => Flow::On,
            false => Flow::End(End::Wait(until)),
        }
    }

    async fn ask(&self, op: &str, input: Value, id: &str, files: Vec<FileAt>) -> Result<Ran> {
        let errand = Errand {
            op: op.into(),
            input: input.as_object().cloned().unwrap_or_default(),
            id: match id {
                "" => String::new(),
                id => format!("{}.{id}", self.run.id),
            },
            rounds: u32::try_from(self.run.number("rounds").unwrap_or_default()).unwrap_or(0),
            with: self.with(),
            files,
        };
        self.cx.ask(errand).await
    }

    async fn operation(
        &mut self,
        step: &Step,
        at: &str,
        op: &str,
        written: &Value,
    ) -> Result<Flow> {
        // What people read there must not call anybody because of what arrived.
        self.scope.loud = op != "call" && op != "comment";
        let filled = self.scope.fill(written);
        self.scope.loud = true;
        let mut input = match filled {
            Ok(input) => input,
            Err(e) => return Ok(bad(step, e)),
        };
        // Before anything else touches it, so that both are still alike.
        let files = match fit::files(written, &mut input) {
            Ok(files) => files,
            Err(e) => return Ok(bad(step, e)),
        };
        if op == "call" {
            let node = node_of(input["ref"].as_str().unwrap_or_default()).to_owned();
            if !self.kinds.contains_key(&node) {
                let kind = kind_at(self.cx, &node, self.with().as_deref()).await;
                let kind = match kind {
                    Ok(kind) => kind,
                    Err(e) => return Ok(Flow::End(End::Later(e.to_string()))),
                };
                self.kinds.insert(node.clone(), kind);
            }
            let kind = self.kinds.get(&node).and_then(Option::as_ref);
            let action = kind.and_then(|kind| kind.action(input["action"].as_str()?));
            if let Some(action) = action {
                let clock = &self.scope.clock;
                fit::input(&action.input, &written["input"], &mut input["input"], clock);
            }
            on_one(&mut input);
        }
        let ran = match self.ask(op, input, at, files).await {
            Ok(ran) => ran,
            Err(e) => return Ok(Flow::End(End::Later(e.to_string()))),
        };
        if let Some(refused) = ran.refused {
            return Ok(refused_by(self.cx, step, refused));
        }
        let mut value = answered(op, &ran);
        // Many actions only answer with an ID, and later steps want to say what it
        // is called.
        let made = value["ref"].as_str().filter(|made| made.contains('#'));
        if let Some(made) = made.map(str::to_owned) {
            match source::of_item(self.cx, &made, self.with().as_deref()).await {
                Ok(Some(Value::Object(record))) => {
                    for (name, field) in record {
                        let there = &mut value[name.as_str()];
                        if there.is_null() {
                            *there = field;
                        }
                    }
                }
                Ok(_) => {}
                Err(e) => return Ok(Flow::End(End::Later(e.to_string()))),
            }
        }
        let mut said = json!({ "state": "done", "changes": ran.changes });
        if let Some(made) = value["ref"].as_str() {
            said["ref"] = made.into();
        }
        self.note(at, said);
        self.changes.extend(ran.changes);
        self.scope.values.insert(step.id.clone(), value);
        Ok(Flow::On)
    }

    /// Tells somebody. It is saved together with that it was done, so it happens
    /// once.
    async fn tell(&mut self, step: &Step, at: &str, who: &Value, text: &str) -> Result<Flow> {
        self.did = true;
        if self.log.contains_key(at) {
            return Ok(Flow::On);
        }
        // Everything else is refused if it was turned off or changed meanwhile. This
        // goes out without anybody being asked.
        let behind = self.cx.behind().await?;
        if behind.is_none_or(|behind| behind.stopped.is_some()) {
            return Ok(Flow::End(End::Wait(self.cx.now)));
        }
        let (who, text) = match (self.scope.fill(who), self.scope.text(text)) {
            (Ok(who), Ok(text)) => (who, text),
            (Err(e), _) | (_, Err(e)) => return Ok(bad(step, e)),
        };
        let who = match who {
            Value::Array(all) => all,
            one => vec![one],
        };
        let mut out = Outcome::default();
        for one in who
            .iter()
            .filter_map(Value::as_str)
            .filter(|one| !one.is_empty())
        {
            let to = match one {
                "everyone" => To::Everyone,
                "admins" => To::Admins,
                user => match self.cx.person(user).await? {
                    Some(person) => To::User(person.id),
                    None => {
                        let why = format!("there is no user {user}");
                        return Ok(failed(step, "bad_input", Some("who".into()), why));
                    }
                },
            };
            out.notices.push(Notice {
                to,
                id: "told".into(),
                values: json!({ "text": text })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                about: None,
                file: None,
            });
        }
        self.note(at, json!({ "state": "done" }));
        let kept = Record::new("run", self.run.id.clone()).with("log", self.log.clone());
        self.cx.save(out.patch(kept)).await?;
        Ok(Flow::On)
    }
}

/// `node:k29x#row/r1` says which row an action is for. The action wants its ID.
fn on_one(input: &mut Value) {
    if let Some(Value::Object(on)) = input.get("on") {
        input["on"] = on.get("ref").or(on.get("id")).cloned().unwrap_or_default();
    }
    let on = input["on"].as_str().unwrap_or_default().to_owned();
    if let Some((_, part)) = on.split_once('#')
        && on.starts_with("node:")
    {
        // The core reads the ID out of a ref by itself.
        input["ref"] = format!("{}#{part}", node_of(&on)).into();
        input["on"] = Value::Null;
    }
}

fn refused_by(cx: &Cx, step: &Step, refused: Refused) -> Flow {
    match refused.stopped {
        // It is looked at again at once, and then all of it says why it ended.
        Some(_) => Flow::End(End::Wait(cx.now)),
        None => failed(step, &refused.error, refused.field, refused.why),
    }
}

/// What later steps can use of an answer.
fn answered(op: &str, ran: &Ran) -> Value {
    let answer = &ran.answer;
    let reply = match op {
        "call" => answer["reply"].clone(),
        "create" => answer["entry"].clone(),
        _ => answer.clone(),
    };
    // Of several things that were added, the one that the answer is about.
    let named = |id: &Value| {
        let end = format!("/{}", id.as_str()?);
        ran.made.iter().find(|made| made.ends_with(&end)).cloned()
    };
    let made = named(&reply).or_else(|| {
        ["id", "row", "ref"]
            .iter()
            .find_map(|name| named(&reply[*name]))
    });
    let made = made.or_else(|| ran.made.first().cloned());
    let mut value = match reply {
        Value::Object(reply) => reply,
        Value::Null => Fields::new(),
        other => Fields::from_iter([("reply".to_owned(), other)]),
    };
    if let Some(made) = made {
        value.insert("ref".into(), made.into());
    }
    Value::Object(value)
}

/// What started a run, looked up again.
async fn start_of(cx: &Cx, run: &Record) -> Result<Option<Value>> {
    let item = run.text("because");
    let press = run.text("press");
    let with = (!press.is_empty()).then(|| format!("press/{press}"));
    // Whoever presses the button has to be able to open it themselves.
    if with.is_some() && !item.is_empty() {
        let theirs = source::of_item(cx, item, with.as_deref()).await?;
        if theirs.is_none() {
            return Ok(None);
        }
    }
    if let Some(number) = run.number("number") {
        let news = cx.happened(Some(number - 1), 1).await?;
        for it in news.items.iter().filter(|it| it.number == number) {
            let value = source::of_happening(cx, it).await?;
            if value["ref"] == item {
                return Ok(Some(value));
            }
        }
    }
    if item.is_empty() {
        return Ok(Some(json!({ "happened": run.number("at") })));
    }
    source::of_item(cx, item, with.as_deref()).await
}

/// Everything there is to put in at the beginning.
pub(crate) async fn scope(
    cx: &Cx,
    plan: &Plan,
    mut start: Value,
    began: Time,
    with: Option<&str>,
) -> Result<Scope> {
    if plan.wants_attached() {
        start["attached"] = attached(cx, &start, with).await?;
    }
    // Without its name. Anybody who can change it can give it another one, and that
    // does not stop it.
    let run = json!({ "at": began, "ref": format!("node:{}", cx.node.id) });
    Ok(Scope {
        values: Fields::from_iter([("start".to_owned(), start), ("run".to_owned(), run)]),
        clock: Clock::new(&plan.start.zone)?,
        loud: true,
    })
}

/// Goes on with one run, and gives what comes of it.
async fn go_on(cx: &Cx, plan: &Plan, run: Record) -> Result<Outcome> {
    let began = run.number("at").unwrap_or(cx.now);
    let press = run.text("press");
    let with = (!press.is_empty()).then(|| format!("press/{press}"));
    let start = start_of(cx, &run).await?;
    let found = start.is_some();
    let scope = scope(cx, plan, start.unwrap_or_default(), began, with.as_deref()).await?;
    let log = run.fields.get("log").and_then(Value::as_object).cloned();
    let mut walk = Walk {
        cx,
        scope,
        log: log.unwrap_or_default(),
        changes: vec![],
        done: 0,
        did: false,
        kinds: BTreeMap::new(),
        run,
    };
    let flow = match found {
        true => walk.steps(&plan.steps, "").await?,
        false => Flow::End(End::Failed(Failed {
            step: "start".into(),
            title: "What started it".into(),
            error: "no_access".into(),
            field: None,
            why: "it is gone, or cannot be opened".into(),
        })),
    };
    let mut out = Outcome::default();
    let mut now = Record::new("run", walk.run.id.clone());
    let did = walk.did || !walk.changes.is_empty();
    now = now.with("log", walk.log).with("changes", walk.changes);
    now = match flow {
        Flow::On | Flow::Skip => {
            let state = if did || matches!(flow, Flow::On) {
                "done"
            } else {
                "nothing"
            };
            now.with("state", state)
                .with("ended", cx.now)
                .with("until", Value::Null)
        }
        Flow::End(End::Wait(until)) => now.with("until", until).with("tries", 0),
        Flow::End(End::Later(what)) => {
            let tries = walk.run.number("tries").unwrap_or_default() + 1;
            if tries > TRIES {
                let title = "A step".to_owned();
                tell_failed(cx, &mut out, &title, &what).await?;
                now.with("state", "failed")
                    .with("error", "unavailable")
                    .with("ended", cx.now)
            } else {
                // Half a minute, a minute, two, and so on.
                let pause = 30_000 << (tries - 1);
                now.with("until", cx.now + pause).with("tries", tries)
            }
        }
        Flow::End(End::Failed(it)) => {
            tell_failed(cx, &mut out, &it.title, &it.why).await?;
            now.with("state", "failed")
                .with("ended", cx.now)
                .with("until", Value::Null)
                .with("error", it.error)
                .with("step", it.step)
                .with("field", json!(it.field))
        }
    };
    Ok(out.patch(now))
}

/// Tells whoever it acts for every word of it, and the Admins only that it
/// happened.
async fn tell_failed(cx: &Cx, out: &mut Outcome, step: &str, why: &str) -> Result<()> {
    let notice = |to: To, id: &str, values: Value| Notice {
        to,
        id: id.into(),
        values: values.as_object().cloned().unwrap_or_default(),
        about: Some("#start/start".into()),
        file: None,
    };
    if let Some(behind) = cx.behind().await? {
        let every = json!({ "step": step, "why": why });
        out.notices
            .push(notice(To::User(behind.by), "failed", every));
    }
    let less = json!({ "step": step });
    out.notices.push(notice(To::Admins, "failed_here", less));
    Ok(())
}

/// Ends a run that will not go on.
fn ended(run: &Record, now: Time, why: &str) -> Record {
    Record::new("run", run.id.clone())
        .with("state", "stopped")
        .with("error", why)
        .with("ended", now)
        .with("until", Value::Null)
}

/// What people asked for by hand since the last time.
async fn pressed(cx: &Cx, of: &str) -> Result<()> {
    for press in cx.all(Query::of("press", 0)).await? {
        let old = match press.text("run") {
            "" => None,
            id => cx.find("run", id).await?,
        };
        let mut out = Outcome::default().remove(&press);
        // Whoever pressed on a device chose the ID, and it is the one of a run then.
        if cx.find("run", &press.id).await?.is_some() {
            cx.save(out).await?;
            continue;
        }
        match (press.text("what"), old) {
            ("stop", Some(old)) if old.text("state") == "waiting" => {
                out = out.patch(ended(&old, cx.now, "by_hand"));
            }
            ("again", Some(old)) => {
                let mut run = new_run(&press.id, cx.now, of).with("press", press.id.as_str());
                for name in ["because", "number"] {
                    if let Some(value) = old.fields.get(name) {
                        run = run.with(name, value.clone());
                    }
                }
                out = out.say("ran", &run).put(run);
            }
            ("run", _) => {
                let run = new_run(&press.id, cx.now, of).with("press", press.id.as_str());
                let run = match press.text("item") {
                    "" => run,
                    item => run.with("because", item),
                };
                out = out.say("ran", &run).put(run);
            }
            _ => {}
        }
        cx.save(out).await?;
    }
    Ok(())
}

/// A run that begins now.
pub(crate) fn new_run(id: &str, now: Time, of: &str) -> Record {
    Record::new("run", id)
        .with("state", "waiting")
        .with("at", now)
        .with("until", now)
        .with("of", of)
}

/// The runner that does what is to be done now.
pub(crate) async fn work(cx: &Cx) -> Result<Outcome> {
    let (records, of) = stored(cx).await?;
    pressed(cx, &of).await?;
    let waiting = |limit| {
        let some = Query::of("run", limit).only("state", Is::Equal, "waiting");
        some.up("until")
    };
    let behind = cx.behind().await?;
    let on = behind
        .as_ref()
        .is_some_and(|behind| behind.stopped.is_none());
    let plan = match on {
        true => Plan::read(records).ok().flatten(),
        false => None,
    };
    let due = waiting(AT_ONCE).only("until", Is::Below, cx.now + 1);
    for run in cx.records(&due).await? {
        let out = match &plan {
            None => Outcome::default().patch(ended(&run, cx.now, "off")),
            // It began as something else, and half of each would be neither.
            Some(_) if run.text("of") != of => {
                Outcome::default().patch(ended(&run, cx.now, "changed"))
            }
            Some(plan) => go_on(cx, plan, run).await?,
        };
        // Each by itself, so that one that goes wrong does not hold up others.
        cx.save(out).await?;
    }
    let next = cx.records(&waiting(1)).await?;
    let next = next.first().and_then(|run| run.number("until"));
    Ok(match next {
        Some(next) => Outcome::default().wake("work", next.max(cx.now)),
        None => Outcome::default(),
    })
}
