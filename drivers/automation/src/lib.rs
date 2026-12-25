//! Automations: when this happens, do these things.
//!
//! An automation is a node. What starts it and its steps are records, and so are
//! its runs. It acts for whoever turned it on, and only while it is exactly what
//! they turned on. The core sees to that, see "Nodes that act for somebody" in
//! `docs/DESIGN.md`. This driver never knows more than what it is given.
//!
//! - `plan` reads what it does, and refuses what could not run.
//! - `value` puts values into texts, and `fit` makes them fit.
//! - `hear` starts runs, when something happens or a time comes.
//! - `work` does the steps, each once.
//! - `trial` says what would happen.

mod fit;
mod hear;
mod manifest;
mod plan;
mod source;
mod times;
mod trial;
mod value;
mod work;

use nbk_driver::*;
use plan::{Plan, When};
use source::look;

/// How many of several things a trial shows.
const EACH_TRIED: usize = 5;

/// Adds the kind `automation`.
pub struct Automations;

/// The records that say what it does and what its steps are called.
const PLAN: [&str; 3] = ["start", "step", "title"];

/// What it does as it is kept, and a short name for exactly that. A run belongs to
/// one version.
async fn stored(cx: &Cx) -> Result<(Vec<Record>, String)> {
    let mut records = Vec::new();
    for kind in PLAN {
        records.extend(cx.all(Query::of(kind, 0)).await?);
    }
    let of = version(&records);
    Ok((records, of))
}

/// Whether two of them do the same, whatever the steps are called.
fn same(a: &[Record], b: &[Record]) -> bool {
    version(a) == version(b)
}

fn version(records: &[Record]) -> String {
    let mut lines: Vec<_> = records
        .iter()
        .filter(|record| record.kind != "title")
        .map(|record| {
            let fields: std::collections::BTreeMap<_, _> = record.fields.iter().collect();
            format!("{} {} {}", record.kind, record.id, json!(fields))
        })
        .collect();
    lines.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in lines.join("\n").bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn switch(cx: &Cx, on: bool) -> Record {
    Record::new("switch", "switch")
        .with("on", on)
        .with("at", cx.now)
        .with("by", json!(cx.caller.user))
}

/// Turns the paths people typed into refs, which stay when something is renamed.
async fn with_refs(cx: &Cx, records: &mut [Record], old: &[Record]) -> Result<()> {
    for record in records {
        for name in ["at", "to"] {
            let at = record.text(name).to_owned();
            if at.is_empty() || value::is_open(&at) {
                continue;
            }
            let found = look(cx, "get", json!({ "ref": at }), None).await?;
            if let Some(at) = found.as_ref().and_then(|entry| entry["ref"].as_str()) {
                record.fields.insert(name.into(), at.into());
                continue;
            }
            // It leads somewhere they cannot open. If it did before, it stays:
            // somebody else put it there, and has to turn it on.
            let same = |old: &Record| old.id == record.id && old.text(name) == at;
            if !old.iter().any(same) {
                let field = match record.kind.as_str() {
                    "start" => name.to_owned(),
                    _ => format!("{}.{name}", record.id),
                };
                let why = "is nothing that you can open";
                return Err(Error::bad_input(field, why));
            }
        }
    }
    Ok(())
}

/// Lets it act for whoever asks, after a look at whether they may do all of it.
async fn stand(cx: &Cx, plan: &Plan, avatar: Option<String>) -> Result<Stand> {
    let mut places = Vec::new();
    for (at, writes) in plan.places() {
        let found = look(cx, "get", json!({ "ref": at }), None).await?;
        let level = found.map(|entry| entry["level"].clone());
        // An avatar may have more than whoever chose it, or less. It finds out.
        if avatar.is_none() {
            match level {
                None => return Err(Error::bad_input("on", "you cannot open one of its places")),
                Some(level) if writes && level == "read" => {
                    let why = "you can only read in one of the places it changes";
                    return Err(Error::bad_input("on", why));
                }
                Some(_) => {}
            }
        }
        places.push(at);
    }
    Ok(Stand::Behind { places, avatar })
}

/// Everything that has to run once it is on.
fn woken(plan: &Plan, now: Time, out: Outcome) -> Outcome {
    match plan.start.when {
        When::Time(_) => out.wake("clock", now),
        _ => out,
    }
}

async fn save(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let given = |name: &str| input.get(name).cloned().unwrap_or_default();
    let (old, _) = stored(cx).await?;
    let mut new = plan::records(&given("start"), &given("steps"))?;
    with_refs(cx, &mut new, &old).await?;
    let plan = Plan::read(new.clone())?;
    let plan = plan.ok_or_else(|| Error::broken("a plan without a start"))?;
    let places: Vec<_> = plan.places().into_iter().map(|(at, _)| at).collect();
    if let Some(start) = new.iter_mut().find(|record| record.kind == "start") {
        start.fields.insert("places".into(), places.into());
    }
    let mut out = Outcome::default();
    for record in &old {
        if !new
            .iter()
            .any(|it| (&it.kind, &it.id) == (&record.kind, &record.id))
        {
            out = out.remove(record);
        }
    }
    let start = new[0].clone();
    let unchanged = same(&old, &new);
    for record in new {
        if !old.contains(&record) {
            out = out.put(record);
        }
    }
    out = out.say("saved", &start);
    // Only other words. Whoever stands behind it still does.
    if unchanged && given("on").is_null() {
        let on = cx.behind().await?;
        let on = on.is_some_and(|behind| behind.stopped.is_none());
        return Ok(out.reply(json!({ "on": on })));
    }
    out = out.wake("look", cx.now);
    let on = given("on") == true;
    if given("on") == false {
        out = out.stand(Stand::Down).wake("work", cx.now);
    }
    if on {
        let avatar = given("avatar").as_str().map(str::to_owned);
        let stand = stand(cx, &plan, avatar).await?;
        out = out.say("on", &start).stand(stand);
        out = woken(&plan, cx.now, out);
    }
    Ok(out.put(switch(cx, on)).reply(json!({ "on": on })))
}

async fn turn_on(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let (records, _) = stored(cx).await?;
    let plan = Plan::read(records)?;
    let plan = plan.ok_or_else(|| Error::bad_input("on", "it does nothing yet"))?;
    let avatar = input
        .get("avatar")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let stand = stand(cx, &plan, avatar).await?;
    let on = switch(cx, true);
    let out = Outcome::default().say("on", &on).put(on).stand(stand);
    Ok(woken(&plan, cx.now, out).wake("look", cx.now))
}

/// Somebody wants something done now. A runner does it, with no more than they
/// have.
async fn press(cx: &Cx, what: &str, item: Option<&Value>, run: Option<&Record>) -> Result<Outcome> {
    let works = cx
        .behind()
        .await?
        .is_some_and(|behind| behind.stopped.is_none());
    if !works && what != "stop" {
        return Err(Error::bad_input("on", "it is off. Turn it on first"));
    }
    let mut press = Record::new("press", cx.new_id())
        .with("by", json!(cx.caller.user))
        .with("at", cx.now)
        .with("what", what);
    if let Some(item) = item.filter(|item| !item.is_null()) {
        press = press.with("item", item.clone());
    }
    if let Some(run) = run {
        press = press.with("run", run.id.as_str());
    }
    let line = if what == "stop" {
        "stopping"
    } else {
        "pressed"
    };
    let id = press.id.clone();
    let out = Outcome::default().say(line, &press).put(press);
    Ok(out.wake("work", cx.now).reply(json!({ "run": id })))
}

async fn try_it(cx: &Cx, input: &Fields) -> Result<Outcome> {
    let given = |name: &str| input.get(name).cloned().filter(|value| !value.is_null());
    let records = match (given("start"), given("steps")) {
        (None, None) => stored(cx).await?.0,
        (start, steps) => {
            let (kept, _) = stored(cx).await?;
            let (old_start, old_steps) = plan::written(&kept);
            let start = start.unwrap_or(old_start);
            let mut new = plan::records(&start, &steps.unwrap_or(old_steps))?;
            with_refs(cx, &mut new, &kept).await?;
            new
        }
    };
    let plan = Plan::read(records)?;
    let plan = plan.ok_or_else(|| Error::bad_input("start", "it does nothing yet"))?;
    let item = given("item");
    let tried = trial::run(cx, &plan, item.as_ref().and_then(Value::as_str)).await?;
    Ok(Outcome::default().reply(tried))
}

#[async_trait]
impl Driver for Automations {
    fn manifest(&self) -> Manifest {
        manifest::manifest()
    }

    async fn act(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        match (call.action.as_str(), &call.on) {
            ("save", None) => save(cx, &call.input).await,
            ("turn_on", None) => turn_on(cx, &call.input).await,
            ("turn_off", None) => {
                let off = switch(cx, false);
                let out = Outcome::default().say("off", &off).put(off);
                Ok(out.stand(Stand::Down).wake("work", cx.now))
            }
            ("show", None) => {
                let (records, _) = stored(cx).await?;
                let (start, steps) = plan::written(&records);
                let behind = cx.behind().await?;
                let reply = json!({ "start": start, "steps": steps, "behind": behind });
                Ok(Outcome::default().reply(reply))
            }
            ("try", None) => try_it(cx, &call.input).await,
            ("run", None) => press(cx, "run", call.input.get("item"), None).await,
            (what @ ("again" | "stop"), Some(run)) => press(cx, what, None, Some(run)).await,
            (other, _) => Err(Error::unsupported(format!("action {other}"))),
        }
    }

    async fn run(&self, cx: &Cx, runner: &str, memo: Value) -> Result<Outcome> {
        match runner {
            "hear" => hear::hear(cx, memo).await,
            "clock" => hear::clock(cx, memo).await,
            "look" => hear::look(cx, memo).await,
            "work" => work::work(cx).await,
            other => Err(Error::unsupported(format!("runner {other}"))),
        }
    }

    /// Nobody writes a run by hand, or presses a button for somebody else. And
    /// whatever changes what it does, on a device or with undo, leaves something
    /// that can be read.
    async fn check(&self, cx: &Cx, edits: &[Edit]) -> Result<()> {
        let mut plan = false;
        for edit in edits {
            let record = edit.after.as_ref().or(edit.before.as_ref());
            let Some(record) = record else { continue };
            plan |= PLAN.contains(&record.kind.as_str());
            let Some(user) = &cx.caller.user else {
                continue;
            };
            let theirs = record.text("by") == user;
            let mine = match record.kind.as_str() {
                "run" => false,
                "press" => theirs && edit.before.is_none(),
                "switch" => edit.after.is_some() && theirs,
                _ => true,
            };
            if !mine {
                return Err(Error::NoAccess {
                    needs: Level::Admin,
                });
            }
        }
        if !plan {
            return Ok(());
        }
        let (mut records, _) = stored(cx).await?;
        for edit in edits {
            let both = [edit.before.as_ref(), edit.after.as_ref()];
            for record in both.into_iter().flatten() {
                records.retain(|it| (&it.kind, &it.id) != (&record.kind, &record.id));
            }
            let new = edit.after.iter();
            records.extend(new.filter(|r| PLAN.contains(&r.kind.as_str())).cloned());
        }
        Plan::read(records).map(drop)
    }

    /// A device changed what it does. Whoever turned it on should hear.
    async fn follow(&self, cx: &Cx, _edits: &[Edit]) -> Result<Outcome> {
        Ok(Outcome::default().wake("look", cx.now))
    }

    async fn show(&self, cx: &Cx, records: Vec<Record>) -> Result<Vec<Record>> {
        let behind = cx.behind().await?;
        let on = behind
            .as_ref()
            .is_some_and(|behind| behind.stopped.is_none());
        let add = |record: Record| match record.kind.as_str() {
            "start" => record.with("on", on).with("behind", json!(behind)),
            _ => record,
        };
        Ok(records.into_iter().map(add).collect())
    }

    async fn scrape(&self, _cx: &Cx, item: &Item) -> Result<Vec<Piece>> {
        let Item::Record(record) = item else {
            return Ok(vec![]);
        };
        // Runs would fill the search with something nobody looks for.
        let title = match record.kind.as_str() {
            "title" => record.text("text"),
            "step" => record.text("name"),
            _ => return Ok(vec![]),
        };
        Ok(vec![Piece {
            title: title.to_owned(),
            text: record.text("text").to_owned(),
            ..Piece::default()
        }])
    }

    async fn stats(&self, cx: &Cx) -> Result<Vec<Stat>> {
        let mut out = Vec::new();
        for (id, name) in [
            ("done", "Runs"),
            ("failed", "Runs that failed"),
            ("waiting", "Waiting"),
        ] {
            let some = Query::of("run", 0).only("state", Is::Equal, id);
            out.push(Stat {
                id: id.into(),
                name: name.into(),
                count: cx.count(&some).await?,
            });
        }
        Ok(out)
    }

    async fn health(&self, cx: &Cx) -> Result<Health> {
        let stuck = |why: &str, fix: Option<&str>| Health::Stuck {
            why: why.into(),
            fix: fix.map(str::to_owned),
        };
        let Some(behind) = cx.behind().await? else {
            return Ok(Health::Fine);
        };
        if behind.stopped.is_some() {
            return Ok(stuck(
                "it does nothing until somebody turns it on again",
                Some("turn_on"),
            ));
        }
        let last = Query::of("run", 1)
            .only("state", Is::Not, "waiting")
            .down("at");
        let last = cx.records(&last).await?;
        Ok(match last.first() {
            Some(run) if run.text("state") == "failed" => stuck("the last run did not work", None),
            _ => Health::Fine,
        })
    }
}
