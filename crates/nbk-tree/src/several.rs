//! Several actions in one step: all of them, or none.

use crate::Inner;
use crate::acting::{Asked, Vetted, all, defined, kind_of};
use crate::drivers::{Work, stored as with_ours};
use crate::find::Found;
use crate::people::Me;
use nbk_core::*;
use nbk_driver::{Kind, Outcome, SyncWay, Undo, Value};
use nbk_store::{Base, By, Saved};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The most actions in one step.
const MOST: usize = 1000;

impl Inner {
    pub fn call_all(
        &self,
        me: &Me,
        by: &By,
        at: &Found,
        ask: op::CallAll,
        work: &Work,
    ) -> Result<CalledAll> {
        at.whole()?;
        if ask.calls.is_empty() || ask.calls.len() > MOST {
            let why = format!("must be 1 to {MOST} actions");
            return Err(Error::bad_input("calls", why));
        }
        let known = self.drivers.get(&at.entry.kind)?;
        if known.kind.sync == SyncWay::Own {
            // What an action did in a folder cannot be taken back if a later one
            // fails.
            let what = format!("several actions in one step in a {}", known.kind.name);
            return Err(Error::unsupported(what));
        }
        let base = ask.base.map(Base::Whole);
        let saved = self.change(me, by, &at.place.id, base, work, |me, now, eyes, cx| {
            let mut kind = self.kind_of(&now.place, &now.entry)?;
            let mut replies: Vec<Value> = Vec::new();
            let mut named: BTreeMap<&str, usize> = BTreeMap::new();
            let mut whole = Vetted {
                outcome: Outcome::default(),
                kind: known.stored.clone(),
                personal: true,
                notices: vec![],
                also: vec![],
                undo: Undo::Automatic,
                needs: None,
                goes_by: vec![],
                stand: None,
            };
            for (n, call) in ask.calls.iter().enumerate() {
                let which = |e: Error| match e {
                    // Which one it was, so that whoever sent them can correct it.
                    Error::BadInput { field, why } => {
                        Error::bad_input(format!("calls[{n}].{field}"), why)
                    }
                    e => e,
                };
                let def = kind.action(&call.action);
                if def.is_some_and(|def| def.stands) {
                    // They have to have seen what is there, and not what the calls
                    // before it are about to make of it.
                    let why = "lets it act for somebody, so it has to be sent by itself";
                    return Err(Error::bad_input(format!("calls[{n}].action"), why));
                }
                if def.is_some_and(|def| def.looks_around) {
                    // The answers of a step are kept, and what it saw must not be.
                    let why = "looks around in other nodes, so it has to be sent by itself";
                    return Err(Error::bad_input(format!("calls[{n}].action"), why));
                }
                let outside = def.map(|def| &def.undo);
                if ask.calls.len() > 1 && outside.is_some_and(|undo| *undo != Undo::Automatic) {
                    let why = "cannot be taken back, so it has to be sent by itself";
                    return Err(Error::bad_input(format!("calls[{n}].action"), why));
                }
                let mut input = Value::Object(call.input.clone());
                let mut on = call.on.clone().map_or(Value::Null, Value::from);
                for value in [&mut input, &mut on] {
                    fill(value, &named, &replies);
                }
                let one = Asked {
                    action: &call.action,
                    on: on.as_str(),
                    input: input.as_object().cloned().unwrap_or_default(),
                    part: None,
                    base: None,
                };
                let vetted = self.one_call(me, now, known, &kind, one, (cx, eyes), work);
                let Vetted {
                    mut outcome,
                    kind: stored,
                    personal,
                    notices,
                    undo,
                    needs,
                    ..
                } = vetted.map_err(which)?;
                if !outcome.opened.is_empty() {
                    // The answers of a step are kept, and the calls after it could
                    // write down somewhere what this one shows.
                    let why = "shows something hidden, so it has to be sent by itself";
                    return Err(Error::bad_input(format!("calls[{n}].action"), why));
                }
                eyes.go_ahead(&outcome.changes);
                if let Some(by) = &known.kind.defined_by
                    && outcome.changes.iter().any(|c| kind_of(c) == Some(by))
                {
                    // The next one is checked by the fields there are now.
                    kind = Arc::new(defined(known, all(eyes, by)?)?);
                }
                replies.push(std::mem::take(&mut outcome.reply));
                if let Some(name) = &call.name {
                    named.insert(name, n);
                }
                whole.personal &= personal || outcome.changes.is_empty();
                whole.outcome.changes.extend(outcome.changes);
                whole.outcome.activity.extend(outcome.activity);
                whole.outcome.wakes.extend(outcome.wakes);
                whole.outcome.jobs.extend(outcome.jobs);
                whole.notices.extend(notices);
                whole.undo = undo;
                // All of it is taken back at once, so whoever does could have done
                // each of them.
                whole.needs = whole.needs.max(needs);
                whole.kind = stored;
            }
            whole.personal &= !whole.outcome.changes.is_empty();
            if known.kind.defined_by.is_some() {
                whole.kind = Arc::new(with_ours(&Kind::clone(&kind)));
            }
            whole.outcome.reply = replies.into();
            Ok(whole)
        })?;
        // Actions that show what is in there, and nothing else.
        let shown = saved.reply.as_array().into_iter().flatten();
        if saved.change.is_none() && shown.into_iter().any(|reply| !reply.is_null()) {
            self.was_read(me, at);
        }
        Ok(called_all(saved))
    }
}

/// What a step did, from what it saved.
pub(crate) fn called_all(saved: Saved) -> CalledAll {
    CalledAll {
        replies: match saved.reply {
            Value::Array(all) => all,
            _ => vec![],
        },
        rev: saved.rev,
        change: saved.change,
    }
}

/// Puts what earlier calls answered in the place of their names.
fn fill(value: &mut Value, named: &BTreeMap<&str, usize>, replies: &[Value]) {
    match value {
        Value::String(text) => {
            let Some(asked) = text.strip_prefix('@') else {
                return;
            };
            let mut parts = asked.split('.');
            let reply = parts.next().and_then(|name| named.get(name));
            let Some(reply) = reply.and_then(|n| replies.get(*n)) else {
                return;
            };
            let found = parts.try_fold(reply, |at, field| at.get(field));
            *value = found.cloned().unwrap_or_default();
        }
        Value::Array(all) => all.iter_mut().for_each(|one| fill(one, named, replies)),
        Value::Object(fields) => {
            fields
                .iter_mut()
                .for_each(|(_, one)| fill(one, named, replies));
        }
        _ => {}
    }
}
