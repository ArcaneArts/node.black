use crate::{Blob, Fields, Record};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Someone using an action.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Call {
    /// The action's ID from the manifest.
    pub action: String,
    /// The record it is used on, if the action works on records.
    pub on: Option<Record>,
    /// The input, already checked against the manifest.
    pub input: Fields,
}

/// What a driver wants to happen. The core checks it, then saves all of it or
/// none of it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Outcome {
    /// The answer for the caller.
    pub reply: Value,
    /// What to change.
    pub changes: Vec<Change>,
    /// What to write in the activity list. Anything that changes something
    /// says so here.
    pub activity: Vec<Activity>,
    /// For runners: what to hand to the next run, saved with the changes.
    pub memo: Value,
}

/// One change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Add a record, or replace all of its fields.
    Put(Record),
    /// Change some fields of a record and leave the others alone. Null clears
    /// a field.
    Patch(Record),
    /// Remove a record.
    Remove {
        /// The type of record.
        kind: String,
        /// Its ID.
        id: String,
    },
    /// Replace the node's contents. Only for kinds that sync as a file.
    Contents(Blob),
}

/// One line in the activity list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Activity {
    /// Which line, from the manifest.
    pub id: String,
    /// The values that go in its text.
    pub values: Fields,
}

impl Outcome {
    /// Adds a change.
    pub fn change(mut self, change: Change) -> Self {
        self.changes.push(change);
        self
    }
    /// Adds a line to the activity list, with values from a record.
    pub fn say(mut self, id: &str, about: &Record) -> Self {
        self.activity.push(Activity {
            id: id.into(),
            values: about.fields.clone(),
        });
        self
    }
    /// Sets the answer.
    pub fn reply(mut self, reply: Value) -> Self {
        self.reply = reply;
        self
    }
}
