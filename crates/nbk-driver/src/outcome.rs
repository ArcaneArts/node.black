use crate::{Blob, Fields, JobAsk, Record, Stand, Time};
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
    /// What whoever uses this action gets to see, for the log of who opened what.
    ///
    /// Everything somebody reads through an action is in there as one line that
    /// says "opened it". For what is hidden, that is not enough. The line is on
    /// disk before the answer leaves the server, and the answer is kept nowhere.
    /// So an outcome with one of these changes nothing, and the action has to be
    /// sent by itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub opened: Vec<Opened>,
    /// When to run a runner again.
    #[serde(default)]
    pub wakes: Vec<Wake>,
    /// What to run on a computer, once this is saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<JobAsk>,
    /// For runners: what to hand to the next run, saved with the changes.
    pub memo: Value,
    /// Whether whoever uses this action lets the node act for them from now on.
    /// Only for a kind that [acts](crate::Kind::acts_by) and an action that says
    /// so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stand: Option<Stand>,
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
    /// Who did it, if that was not the caller. Only [`Driver::settle`] may say
    /// so, because it finds out later what happened in a folder. An empty text
    /// is for nobody who has an account here.
    ///
    /// [`Driver::settle`]: crate::Driver::settle
    #[serde(default)]
    pub by: Option<String>,
}

/// Something that was opened, see [`Outcome::opened`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Opened {
    /// What they did with it: a line for the activity list from the manifest,
    /// such as `copied something`. It has no place for a value.
    pub id: String,
    /// What it was, the rest of a ref after the node: `#entry/e1`. Without it, the
    /// node as a whole. Whoever may read the log sees this, so it must not say
    /// more than an ID.
    pub about: Option<String>,
}

/// Tells somebody that something happened. The core shows it, keeps it until it
/// was seen, and sends it to their devices. Before that, the driver is asked
/// whether they [want](crate::Driver::wants) it.
///
/// Not told are people who silenced this node, whoever did the thing, and people
/// who cannot open the node unless the notice
/// [`reaches`](crate::NoticeDef::reaches) them. What an AI does on your account
/// was not you, and neither was what a runner does. If one outcome has several
/// notices about the same thing, each person gets the first that is for them. So
/// put "mentioned you" before "somebody wrote".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Notice {
    /// Who.
    pub to: To,
    /// Which notice, from the manifest.
    pub id: String,
    /// The values that go in its text.
    pub values: Fields,
    /// What it is about, so pressing it leads there: the rest of a ref, after
    /// the node. `#event/ev1` is a record, `/main/src/lib.rs` something the
    /// driver lists.
    pub about: Option<String>,
    /// A file to go with it, such as an invitation to put in a calendar.
    #[serde(default)]
    pub file: Option<Blob>,
}

/// Who gets a [`Notice`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum To {
    /// One user, by ID.
    User(String),
    /// Everyone who can open the node.
    Everyone,
    /// Everyone who can open the node and is using node.black right now. The
    /// core knows who that is.
    Here,
    /// Whoever has Admin on the node.
    Admins,
}

/// Asks for a runner to run at a moment. If the runner was already going to run
/// sooner, that stays. When it runs, the wake is used up, so a runner with more
/// to do asks again. Each person has wakes of their own, next to those of the
/// node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Wake {
    /// The runner's ID from the manifest.
    pub runner: String,
    /// When. A moment that has passed means as soon as possible.
    pub at: Time,
    /// Whether to run as whoever asks now, with their personal records and the
    /// level they have by then. That is how something can wait without anybody
    /// else seeing it, such as a message to send tomorrow. Nothing runs if they
    /// cannot open the node any more.
    #[serde(default)]
    pub mine: bool,
}

impl Activity {
    /// A line about what the caller did.
    pub fn new(id: &str, values: Fields) -> Self {
        let id = id.into();
        Self {
            id,
            values,
            by: None,
        }
    }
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
        self.activity.push(Activity::new(id, about.fields.clone()));
        self
    }
    /// Says what whoever uses this gets to see, see [`Outcome::opened`].
    pub fn opened(mut self, id: &str, about: Option<&Record>) -> Self {
        self.opened.push(Opened {
            id: id.into(),
            about: about.map(|r| format!("#{}/{}", r.kind, r.id)),
        });
        self
    }
    /// Tells somebody, with values from a record.
    pub fn tell(mut self, to: To, id: &str, about: &Record) -> Self {
        self.notices.push(Notice {
            to,
            id: id.into(),
            values: about.fields.clone(),
            about: Some(format!("#{}/{}", about.kind, about.id)),
            file: None,
        });
        self
    }
    /// Adds a file to the last notice.
    pub fn with_file(mut self, file: Blob) -> Self {
        if let Some(last) = self.notices.last_mut() {
            last.file = Some(file);
        }
        self
    }
    /// Asks for a runner to run at a moment, by itself.
    pub fn wake(mut self, runner: &str, at: Time) -> Self {
        self.wakes.push(Wake {
            runner: runner.into(),
            at,
            mine: false,
        });
        self
    }
    /// Asks for a runner to run at a moment as the caller, see [`Wake::mine`].
    pub fn wake_me(mut self, runner: &str, at: Time) -> Self {
        self.wakes.push(Wake {
            runner: runner.into(),
            at,
            mine: true,
        });
        self
    }
    /// Starts a job once this is saved.
    pub fn job(mut self, job: JobAsk) -> Self {
        self.jobs.push(job);
        self
    }
    /// Whoever uses this action lets the node act for them, see
    /// [`Outcome::stand`].
    pub fn stand(mut self, stand: Stand) -> Self {
        self.stand = Some(stand);
        self
    }
    /// Sets the answer.
    pub fn reply(mut self, reply: Value) -> Self {
        self.reply = reply;
        self
    }
}
