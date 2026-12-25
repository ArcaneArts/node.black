//! Changing one value in a file with settings, for an AI, a script and anybody
//! without the screen. The screen does the same with the same code, in the text
//! that is open there.
//!
//! What it says about it, here and in the activity list, names the place and never
//! the value. Files like these have passwords in them.

use crate::Files;
use nbk_driver::*;
use nbk_formats::settings::{Does, Done, ENDINGS, Wish, is_known};
use nbk_live::Change as Step;
use nbk_live::bytes::open;

/// More than anybody writes by hand.
const LARGEST: u64 = 8 << 20;

pub fn action() -> ActionDef {
    let one_of = |all: &[&str]| Holds::OneOf(all.iter().map(|one| (*one).to_owned()).collect());
    ActionDef::new("set_value", "Change a value in a file with settings").input(vec![
        FieldDef::new("at", "Where, such as /server/ports/0", Holds::Text).required(),
        FieldDef::new(
            "value",
            "New value: \"a text\", a number, true, false or null",
            Holds::Any,
        ),
        FieldDef::new(
            "typed",
            "Or as you would type it, such as 1.20 or nginx:1.21",
            Holds::Text,
        ),
        FieldDef::new(
            "does",
            "Add to a list or take from it, in place of setting",
            one_of(&["set", "add", "take"]),
        ),
        FieldDef::new(
            "as",
            "How the file is written, if its name does not say",
            one_of(&ENDINGS),
        ),
    ])
}

pub fn activity() -> Vec<ActivityDef> {
    vec![
        ActivityDef::new("set_value", "changed {at}"),
        ActivityDef::new("added_value", "added something to {at}"),
        ActivityDef::new("took_value", "took something out of {at}"),
    ]
}

impl Files {
    pub(crate) async fn change_settings(&self, cx: &Cx, call: &Call) -> Result<Outcome> {
        let text = |id: &str| {
            call.input
                .get(id)
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let (does, line) = match text("does").as_deref() {
            Some("add") => (Does::Add, "added_value"),
            Some("take") => (Does::Take, "took_value"),
            _ => (Does::Set, "set_value"),
        };
        let name = match text("as") {
            Some(ending) => format!("it.{ending}"),
            None => cx.node.name.clone(),
        };
        if !is_known(&name) {
            let why = format!(
                "its name does not say how it is written: {}",
                ENDINGS.join(", ")
            );
            return Err(Error::bad_input("as", why));
        }
        let held = self.room.read(cx, LARGEST).await?;
        if !held.all && !held.bytes.is_empty() {
            return Err(Error::bad_input(
                "ref",
                "this file is too large to change a value in it",
            ));
        }
        // Encoding and line ends are put aside, and come back when it is saved.
        let (mut now, mut form) = open(&held.bytes);
        let wish = Wish {
            name,
            at: text("at").unwrap_or_default(),
            does,
            value: call.input.get("value").cloned(),
            typed: text("typed"),
        };
        let (puts, at, on) = match self.reader.settings(&now, wish).await? {
            Done::Refused { field, why } => return Err(Error::bad_input(field, why)),
            Done::Changed { puts, at, line } => (puts, at, line),
        };
        let units = |text: &str| nbk_live::length(text);
        for put in puts.iter().rev() {
            let (from, to) = (units(&now[..put.from]), units(&now[..put.to]));
            let step = Step::replace(units(&now), from, to, &put.text);
            now = step.apply(&now).map_err(|e| Error::broken(e.to_string()))?;
            form.follow(&step);
        }
        let bytes = form.save(&now);
        if open(&bytes) != (now, form) {
            // An old encoding has no way to write some letters, and the whole file
            // would have to become another one.
            let why = "the encoding of this file has no such letter";
            return Err(Error::bad_input("value", why));
        }
        let place = if at.is_empty() { "the file" } else { &at };
        let said = Activity::new(line, Fields::from_iter([("at".into(), place.into())]));
        let blob = cx.put_blob("contents", bytes).await?;
        Ok(Outcome {
            reply: json!({ "at": at, "line": on }),
            changes: vec![Change::Contents(blob)],
            activity: vec![said],
            ..Outcome::default()
        })
    }
}
