use crate::{Blob, Fields, Record, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Someone using an action.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Call {
    /// The action's ID from the manifest.
    pub action: String,
    /// The record it is used on, if the action works on records.
    pub on: Option<Record>,
    /// The path it is used on, if the action works on something the driver
    /// lists.
    pub at: Option<String>,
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
    /// others can see says so here.
    pub activity: Vec<Activity>,
    /// Whom to tell.
    #[serde(default)]
    pub notices: Vec<Notice>,
    /// When to run a runner again.
    #[serde(default)]
    pub wakes: Vec<Wake>,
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

/// Tells somebody that something happened. The core shows it, keeps it until it
/// was seen, sends it to their devices, and leaves it out for people who
/// silenced this node, cannot open it, or did the thing themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Notice {
    /// Who.
    pub to: To,
    /// Which notice, from the manifest.
    pub id: String,
    /// The values that go in its text.
    pub values: Fields,
    /// The record it is about, so pressing it leads there.
    pub about: Option<About>,
}

/// A record, by type and ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct About {
    /// The type of record.
    pub kind: String,
    /// Its ID.
    pub id: String,
}

/// Who gets a [`Notice`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum To {
    /// One user, by ID.
    User(String),
    /// Everyone who can open the node.
    Everyone,
    /// Whoever has Admin on the node.
    Admins,
}

/// Asks for a runner to run at a moment. If the runner was already going to run
/// sooner, that stays. When it runs, the wake is used up, so a runner with more
/// to do asks again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Wake {
    /// The runner's ID from the manifest.
    pub runner: String,
    /// When. A moment that has passed means as soon as possible.
    pub at: Time,
}

impl Outcome {
    /// Adds a change.
    pub fn change(mut self, change: Change) -> Self {
        self.changes.push(change);
        self
    }
    /// Adds a record, or replaces all of its fields.
    pub fn put(self, record: Record) -> Self {
        self.change(Change::Put(record))
    }
    /// Changes some fields of a record.
    pub fn patch(self, record: Record) -> Self {
        self.change(Change::Patch(record))
    }
    /// Removes a record.
    pub fn remove(self, record: &Record) -> Self {
        self.change(Change::Remove {
            kind: record.kind.clone(),
            id: record.id.clone(),
        })
    }
    /// Adds a line to the activity list, with values from a record.
    pub fn say(mut self, id: &str, about: &Record) -> Self {
        self.activity.push(Activity {
            id: id.into(),
            values: about.fields.clone(),
        });
        self
    }
    /// Tells somebody, with values from a record.
    pub fn tell(mut self, to: To, id: &str, about: &Record) -> Self {
        self.notices.push(Notice {
            to,
            id: id.into(),
            values: about.fields.clone(),
            about: Some(About {
                kind: about.kind.clone(),
                id: about.id.clone(),
            }),
        });
        self
    }
    /// Asks for a runner to run at a moment.
    pub fn wake(mut self, runner: &str, at: Time) -> Self {
        self.wakes.push(Wake {
            runner: runner.into(),
            at,
        });
        self
    }
    /// Sets the answer.
    pub fn reply(mut self, reply: Value) -> Self {
        self.reply = reply;
        self
    }
}
