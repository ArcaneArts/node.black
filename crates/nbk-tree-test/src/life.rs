//! The life of one node, from the first day to the last.

use crate::Sample;
use crate::stage::Stage;
use nbk_core::{Caller, Error};
use nbk_driver::{Driver, Kind, Level, SyncWay, Undo, Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The most that is looked at of anything.
const MOST: usize = 100;

/// What there is in a node for somebody: its contents, its records by type, and
/// what its driver lists.
type State = BTreeMap<String, Value>;

/// Who uses the actions of a sample.
#[derive(Clone, Copy, PartialEq)]
pub enum By {
    /// For each one, somebody with exactly the level it needs. What belongs to
    /// one person may be missing for the next, and then it is left out.
    Each,
    /// One person for all of them.
    One,
}

struct Life {
    stage: Stage,
    by: By,
    /// Whether it had trouble from the first moment, such as an inbox that is
    /// connected to nothing.
    stuck: bool,
    kind: Kind,
    /// The node, by its ref.
    at: String,
    /// The ID that the last action answered with. For records that only the driver
    /// reads there is no other way to know one.
    last: Value,
    wrong: Vec<String>,
}

pub async fn live(driver: Arc<dyn Driver>, sample: Sample, by: By) -> Vec<String> {
    let Some(kind) = driver.manifest().kind(sample.kind).cloned() else {
        return vec!["is not in the manifest".into()];
    };
    let stage = match Stage::new(driver).await {
        Ok(stage) => stage,
        Err(e) => return vec![format!("the tree does not take this driver: {e}")],
    };
    let input = match sample.create {
        Value::Null => json!({}),
        input => stage.linked(&input),
    };
    let new = json!({ "in": "/", "name": "A sample", "kind": kind.id, "input": input });
    let made = stage.run(&stage.dana, "create", new).await;
    let at = made.map(|made| made["entry"]["ref"].as_str().unwrap_or_default().to_owned());
    let at = match at {
        Ok(at) => at,
        Err(e) => return vec![format!("could not be made: {e}")],
    };
    let mut life = Life {
        stage,
        by,
        stuck: false,
        kind,
        at,
        last: Value::Null,
        wrong: Vec::new(),
    };
    life.stuck = !life.health().await["stuck"].is_null();
    life.look().await;
    for (action, input) in sample.steps {
        let input = life.stage.linked(&input);
        life.act(action, input).await;
    }
    if life.kind.sync == SyncWay::File && !life.kind.holds_nodes {
        life.write().await;
    }
    life.sync().await;
    life.work().await;
    let Life { wrong, .. } = life.end().await;
    wrong
}

impl Life {
    fn wrong(&mut self, what: impl Into<String>) {
        self.wrong.push(what.into());
    }

    async fn ask(&self, who: &Caller, id: &str, mut input: Value) -> nbk_core::Result<Value> {
        input["ref"] = match input["ref"].take() {
            Value::Null => self.at.as_str().into(),
            at => at,
        };
        self.stage.run(who, id, input).await
    }

    /// Everything somebody can see in the node.
    async fn state(&self, who: &Caller) -> nbk_core::Result<State> {
        let mut out = State::new();
        let described = self.ask(who, "describe", json!({})).await?;
        let kind = &described["kind"];
        for def in kind["records"].as_array().into_iter().flatten() {
            if def["closed"] == json!(true) {
                continue;
            }
            let kind = def["id"].as_str().unwrap_or_default();
            // Undo leaves what only keeps count as it is.
            let fields = def["fields"].as_array().into_iter().flatten();
            let counts = fields.filter(|field| field["keeps_count"] == json!(true));
            let counts: Vec<_> = counts.filter_map(|field| field["id"].as_str()).collect();
            let mut all = Vec::new();
            let mut after = Value::Null;
            loop {
                let query = json!({ "kind": kind, "limit": 200, "after": after });
                let page = self.ask(who, "query", json!({ "query": query })).await?;
                let mut items = page["items"].as_array().cloned().unwrap_or_default();
                for item in &mut items {
                    if let Some(fields) = item["fields"].as_object_mut() {
                        fields.retain(|field, _| !counts.contains(&field.as_str()));
                    }
                }
                after = match items.last().filter(|_| page["more"] == json!(true)) {
                    Some(last) => json!({ "values": [], "id": last["id"] }),
                    None => Value::Null,
                };
                all.extend(items);
                if after.is_null() {
                    break;
                }
            }
            out.insert(format!("records of {kind}"), all.into());
        }
        if self.kind.sync == SyncWay::File && !self.kind.holds_nodes {
            let read = self.ask(who, "read", json!({})).await?;
            // Nothing yet, and nothing in it any more, are the same.
            let some = read["bytes"].as_u64().unwrap_or(0) > 0;
            let blob = if some {
                read["blob"]["id"].clone()
            } else {
                Value::Null
            };
            out.insert("contents".into(), blob);
        }
        if !self.kind.holds_nodes {
            out.insert("list".into(), self.listed(who).await?.into());
        }
        Ok(out)
    }

    /// Every path that the driver lists, with what it is.
    async fn listed(&self, who: &Caller) -> nbk_core::Result<Vec<Value>> {
        let mut folders = vec![self.at.clone()];
        let mut out = Vec::new();
        while let Some(at) = folders.pop() {
            let page = self
                .ask(who, "list", json!({ "ref": at, "limit": MOST }))
                .await?;
            for it in page["items"].as_array().into_iter().flatten() {
                if out.len() >= MOST {
                    return Ok(out);
                }
                let at = it["ref"].as_str().unwrap_or_default().to_owned();
                out.push(json!({ "ref": at, "kind": it["kind"], "bytes": it["bytes"] }));
                if it["holds_nodes"] == json!(true) {
                    folders.push(at);
                }
            }
        }
        Ok(out)
    }

    /// The same, or nothing if it cannot be looked at, which is written down.
    async fn seen(&mut self, who: &Caller) -> State {
        match self.state(who).await {
            Ok(state) => state,
            Err(e) => {
                self.wrong(format!("cannot be looked at: {e}"));
                State::new()
            }
        }
    }

    /// Asks everything that only looks, as somebody who may only read, and as
    /// somebody who may not even do that.
    async fn look(&mut self) {
        let (lee, nora) = (self.stage.lee.clone(), self.stage.nora.clone());
        let before = self.seen(&lee).await;
        for def in self.kind.records.clone().iter().filter(|def| def.closed) {
            let dana = self.stage.dana.clone();
            let ask = json!({ "query": { "kind": def.id, "limit": 1 } });
            if let Ok(page) = self.ask(&dana, "query", ask).await {
                self.wrong(format!("{} is closed, and a query gives {page}", def.id));
            }
        }
        for op in ["get", "describe", "get_status", "history", "backlinks"] {
            if let Err(e) = self.ask(&lee, op, json!({})).await {
                self.wrong(format!("{op} fails for somebody with Read: {e}"));
            }
            match self.ask(&nora, op, json!({})).await {
                Err(Error::NoAccess { .. }) => {}
                other => self.wrong(format!("{op} tells somebody without access {other:?}")),
            }
        }
        let list = before.get("list").and_then(Value::as_array).cloned();
        for it in list.unwrap_or_default() {
            let at = it["ref"].clone();
            let is_file = it["kind"] == json!("file");
            if is_file && let Err(e) = self.ask(&lee, "read", json!({ "ref": at })).await {
                self.wrong(format!("{at} is listed and cannot be read: {e}"));
            }
        }
        for def in self
            .kind
            .records
            .clone()
            .iter()
            .filter(|def| def.file.is_some())
        {
            let all = before.get(&format!("records of {}", def.id));
            for record in all
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(MOST)
            {
                let id = record["id"].as_str().unwrap_or_default();
                let at = nbk_core::Ref::record(self.node(), &*def.id, id).to_string();
                if let Err(e) = self.ask(&lee, "read", json!({ "ref": at })).await {
                    self.wrong(format!("a {} cannot be read as a file: {e}", def.id));
                }
            }
        }
        if self.seen(&lee).await != before {
            self.wrong("something is different after only looking");
        }
        self.quiet("while only looking");
    }

    fn node(&self) -> nbk_core::NodeId {
        let at = self.at.parse::<nbk_core::Ref>();
        at.map(|at| at.node)
            .unwrap_or_else(|e| panic!("{}: {e}", self.at))
    }

    /// Whoever runs the server should have heard nothing.
    fn quiet(&mut self, when: &str) {
        for trouble in self.stage.trouble() {
            self.wrong(format!("there was trouble {when}: {trouble}"));
        }
    }

    /// Uses an action as somebody who may, and tries it as somebody who may not.
    async fn act(&mut self, action: &str, mut input: Value) {
        // People may have defined something in the step before.
        let kind = self.ask(&self.stage.dana, "describe", json!({})).await;
        let described = kind.unwrap_or_default();
        let kind = described["kind"].clone();
        let inside = json!(described["entry"]["inside"].as_i64().unwrap_or(0));
        let defs = kind["actions"].as_array().cloned().unwrap_or_default();
        let Some(def) = defs.into_iter().find(|def| def["id"] == json!(action)) else {
            return self.wrong(format!(
                "a sample uses action {action}, which it does not have"
            ));
        };
        let needs: Level = serde_json::from_value(def["needs"].clone()).unwrap_or(Level::Write);
        let undo: Undo = serde_json::from_value(def["undo"].clone()).unwrap_or_default();
        let (who, not_they) = self.stage.people(needs);
        let (mut who, not_they) = (who.clone(), not_they.clone());
        if self.by == By::One {
            who = self.stage.dana.clone();
        }
        let other = self.stage.another(&who).clone();
        let (before, others_before) = (self.seen(&who).await, self.seen(&other).await);

        let mut call = json!({ "action": action });
        let is_closed = |on: &str| self.kind.record(on).is_some_and(|def| def.closed);
        if let Some(on) = def["on"].as_str().filter(|on| is_closed(on)) {
            if self.last.is_null() {
                return self.wrong(format!(
                    "no action has said the ID of a {on} yet, to try action {action} on"
                ));
            }
            call["on"] = self.last.clone();
        } else if let Some(on) = def["on"].as_str() {
            // The newest one, as in the other half of the test.
            let all = before
                .get(&format!("records of {on}"))
                .and_then(Value::as_array);
            let ids = all
                .into_iter()
                .flatten()
                .filter_map(|record| record["id"].as_str());
            let Some(newest) = ids.max() else {
                if self.by == By::One {
                    self.wrong(format!("there is no {on} to try action {action} on"));
                }
                return;
            };
            call["on"] = newest.into();
        } else if def["below"] == json!(true) {
            let at = input.as_object_mut().and_then(|input| input.remove("at"));
            let path = at.as_ref().and_then(Value::as_str).unwrap_or_default();
            call["ref"] = nbk_core::Ref::path(self.node(), path).to_string().into();
        }
        if !input.is_null() {
            call["input"] = input;
        }
        if def["stands"] == json!(true) {
            // They let it act for them, and say what they have seen.
            call["base"] = inside;
        }

        if def["anyone"] != json!(true) {
            match self.ask(&not_they, "call", call.clone()).await {
                Err(Error::NoAccess { .. }) => {}
                other => self.wrong(format!(
                    "action {action} needs {needs:?}, and without it the answer is {other:?}"
                )),
            }
        }
        if self.seen(&who).await != before {
            self.wrong(format!(
                "action {action} did something for somebody who may not"
            ));
        }
        self.stage.wait(1000);
        let done = match self.ask(&who, "call", call.clone()).await {
            Ok(done) => done,
            Err(e) => return self.wrong(format!("action {action} failed on its sample: {e}")),
        };
        for said in [&done["reply"]["id"], &done["reply"]["ids"][0]] {
            if said.is_string() {
                self.last = said.clone();
            }
        }
        let after = self.seen(&who).await;
        let change = done["change"].clone();
        if change.is_null() {
            if after != before {
                self.wrong(format!(
                    "action {action} changed something without a number"
                ));
            }
            return self.quiet(&format!("with action {action}"));
        }
        self.told(action, &change, &other, &others_before).await;
        if undo == Undo::Never {
            self.stays(action, &change, &who, &after).await;
        } else {
            let done = self
                .back_and_forth(action, &change, &who, &before, &after)
                .await;
            if undo == Undo::Driver
                && let Some(done) = done
            {
                // As in the other half, the next step begins where this one did.
                self.undo(&who, &done).await;
                let when = format!("after undoing action {action} twice");
                self.is_like(&who, &before, &when).await;
            }
            if def["stands"] == json!(true) {
                self.stand_again(action, call, &who).await;
            }
        }
        self.look().await;
        self.quiet(&format!("with action {action}"));
    }

    /// Undo turned it off, and no undo turns it on again. What comes next in the
    /// sample may need somebody behind it.
    async fn stand_again(&mut self, action: &str, mut call: Value, who: &Caller) {
        self.stage.wait(1000);
        let described = self.ask(who, "describe", json!({})).await;
        call["base"] = described.unwrap_or_default()["entry"]["inside"].take();
        if let Err(e) = self.ask(who, "call", call).await {
            self.wrong(format!(
                "action {action} fails after it was taken back: {e}"
            ));
        }
    }

    /// Either everybody else reads what somebody did, or it was only theirs and
    /// nobody notices.
    async fn told(&mut self, action: &str, change: &Value, other: &Caller, before: &State) {
        let history = self.ask(other, "history", json!({ "limit": 5 })).await;
        let history = history.unwrap_or_default();
        let items = history["items"].as_array().into_iter().flatten();
        let line = items
            .into_iter()
            .find(|it| it["change"] == *change)
            .cloned();
        match line {
            Some(line) if line["said"].as_array().is_none_or(Vec::is_empty) => {
                self.wrong(format!(
                    "action {action} changes something and does not say so"
                ));
            }
            Some(_) => {}
            None if self.seen(other).await != *before => {
                self.wrong(format!(
                    "others see what action {action} did, and not who did it"
                ));
            }
            None => {}
        }
    }

    async fn undo(&mut self, who: &Caller, changes: &Value) -> Value {
        let input = json!({ "changes": changes });
        match self.stage.run(who, "undo", input).await {
            Ok(undone) => undone,
            Err(e) => {
                self.wrong(format!("undo fails: {e}"));
                Value::Null
            }
        }
    }

    /// Something that reached outside stays, and undo says why.
    async fn stays(&mut self, action: &str, change: &Value, who: &Caller, after: &State) {
        let undone = self.undo(who, &json!([change])).await;
        let why = &undone["skipped"][0]["why"]["why"];
        if *why != json!("cannot_be_undone") {
            self.wrong(format!(
                "undo of action {action}, which reached outside, says {undone}"
            ));
        }
        if self.seen(who).await != *after {
            self.wrong(format!("undo changed something about action {action}"));
        }
    }

    /// Takes a change back, and that back as well. Returns what did the last.
    async fn back_and_forth(
        &mut self,
        action: &str,
        change: &Value,
        who: &Caller,
        before: &State,
        after: &State,
    ) -> Option<Value> {
        let undone = self.undo(who, &json!([change])).await;
        if undone["changes"] != json!([change]) {
            self.wrong(format!("action {action} cannot be taken back: {undone}"));
            return None;
        }
        self.is_like_but_on(who, before, &format!("after undoing action {action}"))
            .await;
        let again = self.undo(who, &undone["by"]).await;
        if again["changes"] != undone["by"] {
            self.wrong(format!("undoing action {action} cannot be undone: {again}"));
            return None;
        }
        self.is_like_but_on(
            who,
            after,
            &format!("after undoing the undo of action {action}"),
        )
        .await;
        Some(again["by"].clone())
    }

    /// The same, but for who stands behind it. That is nothing undo brings back, so
    /// what the driver works out from it can be another.
    async fn is_like_but_on(&mut self, who: &Caller, expected: &State, when: &str) {
        if self.kind.acts_by.is_empty() {
            return self.is_like(who, expected, when).await;
        }
        let now = self.seen(who).await;
        let (now, expected) = (self.written(&now), self.written(expected));
        self.are_like(&now, &expected, when);
    }

    /// Everything but what the driver works out.
    fn written(&self, state: &State) -> State {
        let mut state = state.clone();
        for def in &self.kind.records {
            let all = state.get_mut(&format!("records of {}", def.id));
            let all = all.and_then(Value::as_array_mut).into_iter().flatten();
            for fields in all.filter_map(|record| record["fields"].as_object_mut()) {
                fields.retain(|id, _| !def.fields.iter().any(|f| f.worked_out && f.id == *id));
            }
        }
        state
    }

    async fn is_like(&mut self, who: &Caller, expected: &State, when: &str) {
        let now = self.seen(who).await;
        self.are_like(&now, expected, when);
    }

    fn are_like(&mut self, now: &State, expected: &State, when: &str) {
        let parts = expected
            .iter()
            .filter(|(part, was)| now.get(*part) != Some(was));
        let parts: Vec<_> = parts.map(|(part, _)| part.clone()).collect();
        for part in parts {
            self.wrong(format!("{when}, the {part} are not what they were"));
        }
    }

    /// Somebody writes the file, with no action.
    async fn write(&mut self) {
        let (sam, lee) = (self.stage.sam.clone(), self.stage.lee.clone());
        let before = self.seen(&sam).await;
        let text = "# Roof\n\nThe roof is done.\n";
        let refused = self.ask(&lee, "write", json!({ "text": text })).await;
        if !matches!(refused, Err(Error::NoAccess { .. })) {
            self.wrong(format!(
                "somebody with Read writes it, and hears {refused:?}"
            ));
        }
        if let Err(e) = self.ask(&sam, "write", json!({ "text": text })).await {
            return self.wrong(format!("cannot be written: {e}"));
        }
        let read = self.ask(&lee, "read", json!({})).await.unwrap_or_default();
        if read["text"] != json!(text) {
            self.wrong(format!("what was written reads as {read}"));
        }
        let last = self
            .ask(&sam, "history", json!({ "limit": 1 }))
            .await
            .unwrap_or_default();
        let change = last["items"][0]["change"].clone();
        let after = self.seen(&sam).await;
        self.back_and_forth("write", &change, &sam, &before, &after)
            .await;
        self.look().await;
    }

    /// A device sends back every record as it got it. That changes nothing.
    async fn sync(&mut self) {
        if self.kind.sync == SyncWay::File {
            return;
        }
        let dana = self.stage.dana.clone();
        let before = self.seen(&dana).await;
        for def in self.kind.records.clone() {
            let all = before.get(&format!("records of {}", def.id)).cloned();
            for mut record in all
                .iter()
                .filter_map(Value::as_array)
                .flatten()
                .take(MOST)
                .cloned()
            {
                for field in def.fields.iter().filter(|field| field.worked_out) {
                    if let Some(fields) = record["fields"].as_object_mut() {
                        fields.remove(&field.id);
                    }
                }
                let merge = json!({ "base": 0, "changes": [{ "put": record }] });
                match self.ask(&dana, "merge", merge).await {
                    Ok(merged) if merged["replaced"] != json!([]) => {
                        self.wrong(format!("the same {} counts as another one", def.id));
                    }
                    Ok(_) => {}
                    Err(e) => self.wrong(format!("a device cannot send a {} back: {e}", def.id)),
                }
            }
        }
        self.is_like(&dana, &before, "after a device sent everything back")
            .await;
    }

    async fn health(&self) -> Value {
        let status = self.ask(&self.stage.lee, "get_status", json!({})).await;
        status.unwrap_or_default()["health"].take()
    }

    /// Time passes, and runners do what they do.
    async fn work(&mut self) {
        for _ in 0..3 {
            self.stage.wait(60_000);
            if let Err(e) = self.stage.tree.tend_once().await {
                self.wrong(format!("runners cannot run: {e}"));
            }
        }
        let health = self.health().await;
        if !self.stuck && !health["stuck"].is_null() {
            self.wrong(format!("is stuck when nobody does anything: {health}"));
        }
        self.quiet("while runners ran");
    }

    /// The program ends and starts again. Then the node goes to the trash, comes
    /// back, and is removed for good.
    async fn end(mut self) -> Self {
        let (dana, lee) = (self.stage.dana.clone(), self.stage.lee.clone());
        let (all, some) = (self.seen(&dana).await, self.seen(&lee).await);
        let stage = match self.stage.again() {
            Ok(stage) => stage,
            Err(e) => panic!("the tree does not start again: {e}"),
        };
        let mut this = Self { stage, ..self };
        this.is_like(&dana, &all, "after a restart").await;
        this.is_like(&lee, &some, "after a restart").await;
        for op in ["trash", "restore"] {
            if let Err(e) = this.ask(&dana, op, json!({})).await {
                this.wrong(format!("{op} fails: {e}"));
            }
        }
        this.is_like(&dana, &all, "after it was in the trash").await;
        for op in ["trash", "delete"] {
            if let Err(e) = this.ask(&dana, op, json!({})).await {
                this.wrong(format!("{op} fails: {e}"));
            }
        }
        let gone = this.ask(&dana, "get", json!({})).await;
        if !matches!(gone, Err(Error::NotFound { .. })) {
            this.wrong(format!("after it was removed, the answer is {gone:?}"));
        }
        this.quiet("at the end");
        this
    }
}
