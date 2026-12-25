//! Trying it on something real, without doing anything.
//!
//! It is all worked out for whoever tries it, with what they may open. So it shows
//! them nothing they could not look up, and it says where they, if they turned it
//! on, would not be let in.

use crate::plan::{Does, Plan, Step, holds, node_of};
use crate::source::{kind_at, look, of_item};
use crate::value::{Scope, plain};
use crate::work::scope;
use crate::{EACH_TRIED, fit};
use nbk_driver::*;

struct Trial<'a> {
    cx: &'a Cx,
    scope: Scope,
    out: Vec<Value>,
}

impl Trial<'_> {
    fn say(&mut self, step: &Step, would: Value, wrong: Option<String>) {
        self.out.push(json!({
            "step": step.id, "title": step.title, "would": would, "wrong": wrong,
        }));
    }

    /// Whether to go on with the next step.
    async fn steps(&mut self, all: &[Step]) -> Result<bool> {
        for step in all {
            if !Box::pin(self.step(step)).await? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn step(&mut self, step: &Step) -> Result<bool> {
        match &step.does {
            Does::OnlyIf(only) => {
                let (fits, wrong) = match holds(only, &self.scope) {
                    Ok(fits) => (fits, None),
                    Err(e) => (false, Some(e.to_string())),
                };
                self.say(step, json!({ "does": "only_if", "goes_on": fits }), wrong);
                return Ok(fits);
            }
            Does::Wait(time) => self.say(step, json!({ "does": "wait", "for": time }), None),
            Does::Until(until) => {
                let until = self.scope.text(until)?;
                self.say(step, json!({ "does": "wait", "until": until }), None);
            }
            Does::Tell { who, text } => {
                let (who, text) = (self.scope.fill(who)?, self.scope.text(text)?);
                self.say(
                    step,
                    json!({ "does": "tell", "who": who, "text": text }),
                    None,
                );
            }
            Does::Find { at, record, .. } => {
                let at = self.scope.text(at)?;
                self.say(
                    step,
                    json!({ "does": "find", "at": at, "record": record }),
                    None,
                );
                self.later(step);
            }
            Does::Each(over, steps) => {
                let all = match self.scope.fill(over)? {
                    Value::Array(all) => all,
                    Value::Null => vec![],
                    one => vec![one],
                };
                self.say(
                    step,
                    json!({ "does": "for_each", "times": all.len() }),
                    None,
                );
                for one in all.into_iter().take(EACH_TRIED) {
                    let outer = self.scope.values.insert("each".into(), one);
                    self.steps(steps).await?;
                    match outer {
                        Some(outer) => self.scope.values.insert("each".into(), outer),
                        None => self.scope.values.remove("each"),
                    };
                }
            }
            Does::Do(op, written) => {
                self.operation(step, op, written).await?;
                self.later(step);
            }
        }
        Ok(true)
    }

    /// What this step gives is only there once it has really run.
    fn later(&mut self, step: &Step) {
        let name = match step.title.as_str() {
            "" => &step.id,
            title => title,
        };
        let name = format!("({name})");
        let value = json!({ "ref": name, "name": name, "title": name });
        self.scope.values.insert(step.id.clone(), value);
    }

    async fn operation(&mut self, step: &Step, op: &str, written: &Value) -> Result<()> {
        let mut input = self.scope.fill(written)?;
        let to = if matches!(op, "create" | "link") {
            "in"
        } else {
            "ref"
        };
        let at = plain(&input[to]);
        // Something that an earlier step makes is not there yet.
        if !at.starts_with("node:") {
            self.say(step, json!({ "does": op, "input": input }), None);
            return Ok(());
        }
        let entry = look(self.cx, "get", json!({ "ref": node_of(&at) }), None).await?;
        let level = entry.as_ref().map(|entry| entry["level"].clone());
        let wrong = match level.as_ref().and_then(Value::as_str) {
            None => Some("you cannot open it".to_owned()),
            Some("read") => Some("you can only read there".to_owned()),
            Some(_) if op == "call" => self.fits(&at, written, &mut input).await?,
            Some(_) => None,
        };
        self.say(step, json!({ "does": op, "at": at, "input": input }), wrong);
        Ok(())
    }

    /// Whether an action takes this, as far as that can be told without it.
    async fn fits(&self, at: &str, written: &Value, input: &mut Value) -> Result<Option<String>> {
        let name = plain(&input["action"]);
        let Some(kind) = kind_at(self.cx, node_of(at), None).await? else {
            return Ok(None);
        };
        let Some(action) = kind.action(&name) else {
            return Ok(Some(format!("there is no action {name} there")));
        };
        let written = &written["input"];
        fit::input(
            &action.input,
            written,
            &mut input["input"],
            &self.scope.clock,
        );
        let mut given = input["input"].as_object().cloned().unwrap_or_default();
        // A file is only read when it is really used.
        given.retain(|name, _| !fit::is_file(&written[name.as_str()]));
        let defs: Vec<_> = action
            .input
            .iter()
            .filter(|def| !fit::is_file(&written[&def.id]))
            .cloned()
            .collect();
        Ok(check_fields(&defs, &given).err().map(|e| e.to_string()))
    }
}

/// What it would do with something.
pub(crate) async fn run(cx: &Cx, plan: &Plan, item: Option<&str>) -> Result<Value> {
    let start = match item {
        None => json!({ "happened": cx.now }),
        Some(item) => of_item(cx, item, None)
            .await?
            .ok_or(Error::NoAccess { needs: Level::Read })?,
    };
    let scope = scope(cx, plan, start, cx.now, None).await?;
    let starts = holds(&plan.start.only, &scope)?;
    let mut trial = Trial {
        cx,
        scope,
        out: vec![],
    };
    trial.steps(&plan.steps).await?;
    Ok(json!({ "start": trial.scope.values["start"], "starts": starts, "steps": trial.out }))
}
