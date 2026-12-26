use crate::{Error, Fields, Result, Time};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Everything a driver adds, as plain data. The API, CLI, MCP tools, menus and
/// logs are built from this without calling the driver.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Manifest {
    /// A short unique ID, such as `calendar`.
    pub id: String,
    /// The driver's own version.
    pub version: String,
    /// The [`CONTRACT`](crate::CONTRACT) it was written for.
    pub contract: u32,
    /// The kinds of node it adds.
    pub kinds: Vec<Kind>,
}

/// One kind of node. Start from [`Kind::new`] and fill in what it has.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Kind {
    /// Unique across all drivers, such as `calendar`.
    pub id: String,
    /// What people call one of these.
    pub name: String,
    /// Where the truth is.
    pub backing: Backing,
    /// How copies on devices stay in step.
    pub sync: SyncWay,
    /// File endings this kind owns. For a kind that is one file, a file with one
    /// of them becomes a node of this kind when somebody brings it in. For any
    /// other kind the file stays a file, byte for byte, and apps offer to make
    /// one of these from it.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// What making one takes, checked and drawn like the input of an action. An
    /// uploaded file is a [`Holds::Blob`]. Without any of these, whatever
    /// somebody sends goes to [`Driver::create`](crate::Driver::create) as it is,
    /// and no upload is kept for it.
    #[serde(default)]
    pub input: Vec<FieldDef>,
    /// The records kept inside. Only for [`SyncWay::Records`].
    #[serde(default)]
    pub records: Vec<RecordDef>,
    /// What people, programs and AIs can do to it.
    #[serde(default)]
    pub actions: Vec<ActionDef>,
    /// What can show up in its activity.
    #[serde(default)]
    pub activity: Vec<ActivityDef>,
    /// Work it does by itself.
    #[serde(default)]
    pub runners: Vec<RunnerDef>,
    /// The shared shapes it fits, which is how apps find it.
    #[serde(default)]
    pub provides: Vec<Provides>,
    /// What it can tell people.
    #[serde(default)]
    pub notices: Vec<NoticeDef>,
    /// Messages between people who have the node open that nobody saves.
    #[serde(default)]
    pub live: Vec<LiveDef>,
    /// For a kind whose fields people define: the type of record that says what
    /// they are. [`Driver::kind`](crate::Driver::kind) turns those records into
    /// the kind of that one node.
    #[serde(default)]
    pub defined_by: Option<String>,
    /// Whether other nodes can be put in one of these, as in a folder. A kind that
    /// does may have no records of its own.
    #[serde(default)]
    pub holds_nodes: bool,
    /// Whether what is in one of these is a folder on another server. Its files and
    /// folders are ordinary nodes, and the core keeps them in step with what the
    /// driver finds over there, see [`Elsewhere`](crate::Elsewhere). Only for a
    /// kind that [`holds_nodes`](Kind::holds_nodes).
    ///
    /// Making one takes its [`settings`](Kind::settings), and only an Admin of the
    /// node sees them later.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub elsewhere: bool,
    /// What an Admin of the node can set, checked and drawn like the input of an
    /// action. Read with [`Cx::settings`](crate::Cx::settings).
    #[serde(default)]
    pub settings: Vec<FieldDef>,
    /// Whether nodes of this kind stay out of lists such as "Shared with me",
    /// because an app of their own shows them, such as a direct message.
    /// Nobody is told that one was shared with them. Whoever cannot see the folder
    /// it is in sees it under the names of the other people in it.
    #[serde(default)]
    pub tucked: bool,
    /// For [`SyncWay::Own`]: names that a backup copies last, because what is beside
    /// them points at them. This counts in the folder of the node and in every
    /// folder below it. No action or runner runs on the node during the copy.
    #[serde(default)]
    pub copy_last: Vec<String>,
    /// For a kind that does things in other nodes, such as an automation: the
    /// types of record that say what it does. It only does so for somebody who
    /// [stands behind](crate::Outcome::stand) it, and only as long as these
    /// records are exactly what they were at that moment.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub acts_by: Vec<String>,
    /// Whether people can call each other here, with sound and pictures. The core
    /// keeps track of who is in a call, and the driver hears of it once it is
    /// over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<CallDef>,
    /// Whether a node of this kind is a program somewhere else, such as one on
    /// another computer, that dials in and stays connected. The core lets it in
    /// with a code, knows it by its key from then on, and passes streams between
    /// it and whoever has Write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dials: Option<DialDef>,
}

/// Decides what deleting a node means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Backing {
    /// Our copy is the truth. Deleting goes to the trash.
    #[default]
    Owned,
    /// Something elsewhere is the truth. Deleting only lets go of it.
    Reference,
}

/// How copies on devices stay in step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyncWay {
    /// The node is one file. Two edits made apart keep both versions.
    File,
    /// The node holds records. Two edits made apart merge field by field.
    #[default]
    Records,
    /// The driver brings its own way, as repositories do. The node has a real
    /// folder on the server, [`Cx::folder`](crate::Cx::folder), and may hold
    /// records as well. Devices keep it in step through
    /// [`Driver::answer`](crate::Driver::answer).
    Own,
}

/// Access levels, lowest first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Open and download.
    Read,
    /// Also change.
    #[default]
    Write,
    /// Also decide who has access.
    Admin,
}

/// One type of record inside a node, such as an event in a calendar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct RecordDef {
    /// Unique inside the kind, such as `event`.
    pub id: String,
    /// Its fields. IDs are permanent, names are not.
    pub fields: Vec<FieldDef>,
    /// Whether each of these belongs to one person and nobody else sees it,
    /// such as how far they have read, or a draft. A driver only ever gets the
    /// caller's own. Changing them needs no more than Read, and is not
    /// mentioned in the activity list.
    #[serde(default)]
    pub personal: bool,
    /// The field with the avatar that each of these is about, for what everyone
    /// sees and only that avatar says: whether they come, a vote, a reaction, a
    /// review. That avatar may add, change and remove it with no more than Read,
    /// as long as the field names them before and after. It has to be filled in,
    /// unless this is what an action [adds by link](ActionDef::by_link): what came
    /// from somebody without an avatar here is of nobody.
    #[serde(default)]
    pub of: Option<String>,
    /// The ending of the file that stands for one of these on disk, such as
    /// `ics`. The driver then turns records into files and back with
    /// [`export`](crate::Driver::export) and
    /// [`import`](crate::Driver::import).
    #[serde(default)]
    pub file: Option<String>,
    /// Whether these never leave the server by themselves. Only the driver reads
    /// them, and gives out what its actions want to. No query, count, history,
    /// search, sync, export or comment reaches one, and asking for one that is
    /// there and for one that is not gives the same answer. For what must not lie
    /// around, such as the entries of a vault. What is in them belongs through
    /// [`Cx::seal`](crate::Cx::seal) first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
}

/// One field of a record or of an action's input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FieldDef {
    /// Permanent ID.
    pub id: String,
    /// What people see.
    pub name: String,
    /// What it can hold.
    pub holds: Holds,
    /// Whether it must be there.
    #[serde(default)]
    pub required: bool,
    /// Whether finding and sorting records by it is fast.
    #[serde(default)]
    pub indexed: bool,
    /// Whether it is not stored, and [`Driver::show`](crate::Driver::show) works
    /// it out when somebody looks. Nobody can write it, and no query can ask for
    /// it.
    #[serde(default)]
    pub worked_out: bool,
    /// Whether the driver sets it by itself with every change, such as when a
    /// record was last changed. It only keeps count, so undoing an older change
    /// does not stop because it was set again since, and does not put it back.
    /// Never for something people set, because undo would write over it without
    /// a word.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_count: bool,
}

/// What a field can hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// Text of any length.
    Text,
    /// A whole or decimal number.
    Number,
    /// Yes or no.
    Bool,
    /// A moment, as [`Time`](crate::Time).
    Time,
    /// A day with no time, as `2026-12-24`.
    Date,
    /// The ID of an avatar.
    User,
    /// A ref to any node, or to something in one: `node:k29x`,
    /// `node:k29x#event/ev1`, `node:k29x/src/main.rs`. The core knows what
    /// points at what from these.
    Node,
    /// The ID of a saved [`Blob`](crate::Blob). In the input of an action, a ref
    /// to a file the caller can open works too, and the core puts the blob in its
    /// place. That is how something from the tree is attached.
    Blob,
    /// One of a fixed list.
    OneOf(Vec<String>),
    /// Several of something.
    Many(Box<Holds>),
    /// Any JSON. For what has a shape only the driver knows. Two edits made
    /// apart do not merge inside it: the later one wins.
    Any,
    /// A password or key. Only for the input of an action. The core keeps it,
    /// and hands the driver a stand-in, the same as from
    /// [`Cx::secret`](crate::Cx::secret).
    Secret,
}

/// Something that can be done to a node. Start from [`ActionDef::new`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct ActionDef {
    /// Unique inside the kind, such as `move`.
    pub id: String,
    /// The words on the button.
    pub name: String,
    /// The lowest level that may use it. An action that needs Read may only
    /// change records that are [`personal`](RecordDef::personal) or
    /// [`of`](RecordDef::of) whoever uses it.
    pub needs: Level,
    /// Whether people here who cannot open the node may use it too, once an
    /// Admin of the node has switched that on. It may only reply, such as with
    /// when somebody is free. A form that adds something is the exception, see
    /// [`adds`](ActionDef::adds).
    #[serde(default)]
    pub anyone: bool,
    /// The one type of record that an action for [`anyone`](ActionDef::anyone)
    /// may add. It cannot change or remove anything.
    ///
    /// For an action [by link](ActionDef::by_link), somebody without an account may
    /// also change one. The core does not know which of them are theirs. The driver
    /// has to, such as from a secret it gave them.
    #[serde(default)]
    pub adds: Option<String>,
    /// Whether somebody without an account may use it, who has a link that leads
    /// straight to this node, such as to fill in a form. The caller is a
    /// [stranger](crate::Caller::is_stranger) then. It takes no user, node or
    /// secret from them, and it may only reply, or do what
    /// [`adds`](ActionDef::adds) says. Nothing it replies may be news to anybody
    /// who has the link.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_link: bool,
    /// The type of record it works on, or `None` for the node itself.
    #[serde(default)]
    pub on: Option<String>,
    /// Whether it works on something the driver lists, given by its path.
    #[serde(default)]
    pub below: bool,
    /// What it asks for.
    #[serde(default)]
    pub input: Vec<FieldDef>,
    /// Whether it can be taken back.
    pub undo: Undo,
    /// Whether it may wait until a device is online again.
    #[serde(default)]
    pub can_wait: bool,
    /// Whether whoever uses it may let the node act for them from then on, see
    /// [`Outcome::stand`](crate::Outcome::stand). People are told first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stands: bool,
    /// Whether it looks around in other nodes as whoever uses it, with
    /// [`Cx::look`](crate::Cx::look). Then it may only reply. What somebody can
    /// open must not end up in a node that others can open.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looks_around: bool,
}

/// Whether an action can be taken back.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Undo {
    /// It only changes records or contents, so the core can reverse it.
    #[default]
    Automatic,
    /// It also changes the folder of a [`SyncWay::Own`] kind, and the driver can
    /// take that back with [`Driver::undo`](crate::Driver::undo).
    Driver,
    /// It reaches outside, and cannot be taken back. People are told first.
    Never,
}

/// One kind of line in the activity list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ActivityDef {
    /// Unique inside the kind, such as `moved`.
    pub id: String,
    /// The line, after the person's name: `moved {title} to {start}`. Stored as
    /// data so old lines still read well if the driver is gone.
    pub text: String,
}

/// Work a node does by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RunnerDef {
    /// Unique inside the kind, such as `fetch`.
    pub id: String,
    /// When it runs.
    pub when: When,
    /// For [`SyncWay::Own`]: runs beside everything else on the folder, in place
    /// of keeping everybody waiting until it is done. For something long that
    /// only reads the folder, such as copying it to another server.
    ///
    /// It must not change anything in the folder. What it returns, or saves on
    /// the way, is saved between two turns, and refused if somebody changed one
    /// of those records since the run began. Then it is asked again.
    ///
    /// It is cut off wherever it is, and asked again soon, when the node is
    /// settled. In the trash it rests. For any other way of syncing this changes
    /// nothing, because nobody takes turns there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
    /// What it returns depends on everything in the node, as with an action. If
    /// anything changed since the run began, nothing is saved and it runs again
    /// at once. Without this, only the records it changes are looked at, which is
    /// right for something long, such as fetching mail while people read.
    ///
    /// It is needed wherever a runner works something out of the rest, such as
    /// the next free number. Such a run should be quick, does nothing outside,
    /// and saves only once, at its end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
}

impl RunnerDef {
    /// A runner that takes turns, if its node has a folder of its own.
    pub fn new(id: &str, when: When) -> Self {
        Self {
            id: id.into(),
            when,
            beside: false,
            whole: false,
        }
    }

    /// Depends on the [`whole`](RunnerDef::whole) node.
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// Runs [`beside`](RunnerDef::beside) everything else.
    pub fn beside(mut self) -> Self {
        self.beside = true;
        self
    }
}

/// When a runner runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Every so many seconds.
    Every(u32),
    /// Soon after the node changes.
    Changed,
    /// Only when an outcome asked for it with a [`Wake`](crate::Wake).
    Asked,
    /// Soon after something happened in one of the places the node was given, see
    /// [`Stand`](crate::Stand). [`Cx::happened`](crate::Cx::happened) says what.
    /// Also once when the program starts, for what it may have missed.
    Elsewhere,
    /// All the time. It is started again whenever it ends, after a pause that
    /// grows with every error in a row. For waiting on a connection.
    Always,
    /// Whenever something comes in for this node at a door of the server where
    /// nobody signs in, such as a mail. In place of its memo it gets an
    /// [`Arrival`](crate::Arrival). Whoever brought it hears that it is here once
    /// this is saved, and brings it again after an error. So the same thing may
    /// come twice.
    Arrives,
}

/// Something a node can tell people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NoticeDef {
    /// Unique inside the kind, such as `mentioned`.
    pub id: String,
    /// What people see: `{who} mentioned you: {text}`. A value that holds a
    /// avatar is shown as their name.
    pub text: String,
    /// Whether it also reaches somebody who cannot open the node, such as an
    /// invitation. They get what is in the notice and nothing else.
    #[serde(default)]
    pub reaches: bool,
}

/// A message between people who have the same node open, such as "typing".
/// Nobody saves it, and the driver never sees it. The core passes it on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LiveDef {
    /// Unique inside the kind, such as `typing`.
    pub id: String,
    /// The lowest level that may send it. Everyone who can open the node gets
    /// it.
    pub needs: Level,
}

/// How people call each other at a node. Whoever can open it sees who is in a
/// call there, and can join.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CallDef {
    /// The lowest level that may start one.
    pub needs: Level,
    /// Whether it rings for everybody who can open the node, as between a few
    /// people. Without it they only see that there is one.
    #[serde(default)]
    pub rings: bool,
    /// The runner that runs once when a call is over, as nobody. In place of its
    /// memo it gets a [`CallOver`] to [read](CallOver::read), and nobody else can
    /// give it one. It is one that runs when [`Asked`](When::Asked).
    pub over: String,
}

/// A node that is a program somewhere else. See [`Kind::dials`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DialDef {
    /// The runner that hears what the program says about itself. In place of its memo it gets a [`DialNews`], and nobody else
    /// can give it one. It is one that runs when [`Asked`](When::Asked).
    pub news: String,
}

/// What the runner in [`DialDef::news`] hears. Who uses the program for what is not
/// in here: the core keeps that itself, for whoever has Write.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "news", rename_all = "snake_case")]
pub enum DialNews {
    /// A program joined, in place of the one that was there before.
    Joined {
        /// Who made the code it came with.
        by: String,
        /// Something short to know its key by.
        key: String,
        /// When.
        at: Time,
    },
    /// It was cut off, and has to join again.
    CutOff,
    /// What the program says about itself. Whoever wrote the program can say
    /// anything here. Texts in it are short and in one line.
    About {
        /// All of it, in words that only this driver knows.
        it: Fields,
    },
}

/// A call that is over, for the runner in [`CallDef::over`]. Only people the core
/// has seen in it are named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CallOver {
    /// Its ID, which no other call has.
    pub id: String,
    /// Who started it.
    pub by: String,
    /// When it started.
    pub started: Time,
    /// When the last one left.
    pub ended: Time,
    /// Who was in it, in the order they came.
    pub people: Vec<CallPerson>,
}

impl CallOver {
    /// Reads what a runner was handed. Nothing if it ran for another reason.
    pub fn read(memo: Value) -> Option<Self> {
        serde_json::from_value(memo).ok()
    }
}

/// Somebody who was in a call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CallPerson {
    /// The avatar.
    pub user: String,
    /// How long they were in it, in milliseconds.
    pub time: Time,
}

/// Says that a type of record fits a shape other code knows, such as `events`.
/// The Calendar app looks for `events` and never for a particular driver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Provides {
    /// The shape, such as `events`.
    pub shape: String,
    /// The type of record that fits it.
    pub record: String,
    /// The shape's field on the left, this record's field on the right.
    pub fields: BTreeMap<String, String>,
}

impl Kind {
    /// A kind that is one file.
    pub fn file(id: &str, name: &str) -> Self {
        Self::new(id, name, SyncWay::File)
    }
    /// A kind made of records.
    pub fn records(id: &str, name: &str) -> Self {
        Self::new(id, name, SyncWay::Records)
    }
    /// A kind with a name and a way of syncing, and nothing else yet.
    pub fn new(id: &str, name: &str, sync: SyncWay) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            sync,
            ..Self::default()
        }
    }
}

impl RecordDef {
    /// A type of record with these fields.
    pub fn new(id: &str, fields: Vec<FieldDef>) -> Self {
        Self {
            id: id.into(),
            fields,
            ..Self::default()
        }
    }
    /// Each is about the avatar in this field, who may change it with Read.
    pub fn of(mut self, field: &str) -> Self {
        self.of = Some(field.into());
        self
    }
    /// Each is a file on disk with this ending.
    pub fn file(mut self, ending: &str) -> Self {
        self.file = Some(ending.into());
        self
    }
    /// Each belongs to one person.
    pub fn personal(mut self) -> Self {
        self.personal = true;
        self
    }
    /// Only the driver reads them, see [`closed`](RecordDef::closed).
    pub fn closed(mut self) -> Self {
        self.closed = true;
        self
    }
}

impl ActionDef {
    /// Works on the node, needs Write, can be undone and can wait for a
    /// connection.
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            can_wait: true,
            ..Self::default()
        }
    }
    /// Works on a record of this type.
    pub fn on(mut self, record: &str) -> Self {
        self.on = Some(record.into());
        self
    }
    /// Works on something the driver lists.
    pub fn below(mut self) -> Self {
        self.below = true;
        self
    }
    /// What it asks for.
    pub fn input(mut self, input: Vec<FieldDef>) -> Self {
        self.input = input;
        self
    }
    /// The lowest level that may use it.
    pub fn needs(mut self, level: Level) -> Self {
        self.needs = level;
        self
    }
    /// People who cannot open the node may use it, if an Admin says so.
    pub fn anyone(mut self) -> Self {
        self.anyone = true;
        self
    }
    /// The type of record it may add when somebody without access uses it.
    pub fn adds(mut self, record: &str) -> Self {
        self.adds = Some(record.into());
        self
    }
    /// Somebody who has a link to the node and no account may use it.
    pub fn by_link(mut self) -> Self {
        self.by_link = true;
        self
    }
    /// Reaches outside, so it cannot be taken back and cannot wait.
    pub fn outside(mut self) -> Self {
        self.undo = Undo::Never;
        self.can_wait = false;
        self
    }
    /// Also changes the folder, and the driver can take it back.
    pub fn undone_by_driver(mut self) -> Self {
        self.undo = Undo::Driver;
        self.can_wait = false;
        self
    }
    /// Whoever uses it may let the node act for them. That cannot wait, because
    /// they mean what is there now.
    pub fn stands(mut self) -> Self {
        self.stands = true;
        self.can_wait = false;
        self
    }
    /// Looks around in other nodes as whoever uses it, and only replies.
    pub fn looks_around(mut self) -> Self {
        self.looks_around = true;
        self
    }
    /// Has to happen while the device is connected.
    pub fn now(mut self) -> Self {
        self.can_wait = false;
        self
    }
}

impl ActivityDef {
    /// A line with an ID.
    pub fn new(id: &str, text: &str) -> Self {
        let (id, text) = (id.into(), text.into());
        Self { id, text }
    }
}

impl NoticeDef {
    /// A notice with an ID, for people who can open the node.
    pub fn new(id: &str, text: &str) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            reaches: false,
        }
    }
    /// Also reaches people who cannot open the node.
    pub fn reaches(mut self) -> Self {
        self.reaches = true;
        self
    }
}

impl FieldDef {
    /// An optional field.
    pub fn new(id: &str, name: &str, holds: Holds) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            holds,
            required: false,
            indexed: false,
            worked_out: false,
            keeps_count: false,
        }
    }
    /// Is worked out and not stored.
    pub fn worked_out(mut self) -> Self {
        self.worked_out = true;
        self
    }

    /// The driver sets it by itself with every change, and undo looks past it.
    ///
    /// ```
    /// use nbk_driver::{FieldDef, Holds, RecordDef};
    ///
    /// // Whoever changes three things in a task can take all three back, one
    /// // after the other, although each of them set `changed_at` again.
    /// let task = RecordDef::new("task", vec![
    ///     FieldDef::new("title", "Title", Holds::Text).required(),
    ///     FieldDef::new("changed_at", "Changed", Holds::Time).keeps_count(),
    /// ]);
    /// assert!(task.fields[1].keeps_count);
    /// ```
    pub fn keeps_count(mut self) -> Self {
        self.keeps_count = true;
        self
    }
    /// Must be there.
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    /// Can be filtered and sorted by.
    pub fn indexed(mut self) -> Self {
        self.indexed = true;
        self
    }
}

/// What it takes in a few words, for whoever sends it.
impl fmt::Display for Holds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Text => "text",
            Self::Number => "a number",
            Self::Bool => "true or false",
            Self::Time => "a time, in milliseconds since 1970",
            Self::Date => "a day, such as 2026-12-24",
            Self::User => "the ID of an avatar",
            Self::Node => "a ref, such as node:k29x",
            Self::Blob => "a file here, by its ref",
            // Such as an area nobody has given a name yet.
            Self::OneOf(all) if all.is_empty() => "text",
            Self::OneOf(all) => return write!(f, "one of {}", choices(all).join(", ")),
            Self::Many(one) => return write!(f, "a list, each {one}"),
            Self::Any => "JSON",
            Self::Secret => "a password or key",
        })
    }
}

/// What to choose from, each once. A driver may take the name of a choice as well
/// as its ID, and either will do.
pub fn choices(all: &[String]) -> Vec<&str> {
    let same = |one: &str| one.to_lowercase().replace(['_', '-'], " ");
    let mut seen = BTreeSet::new();
    let all = all.iter().map(String::as_str);
    all.filter(|one| seen.insert(same(one))).collect()
}

impl Holds {
    fn fits(&self, value: &Value) -> bool {
        match self {
            Self::Text | Self::User | Self::Node | Self::Blob | Self::Secret => value.is_string(),
            Self::Date => value.as_str().is_some_and(is_day),
            Self::Any => true,
            Self::Number => value.is_number(),
            Self::Bool => value.is_boolean(),
            Self::Time => value.is_i64(),
            Self::OneOf(all) => value.as_str().is_some_and(|v| all.iter().any(|a| a == v)),
            Self::Many(one) => value
                .as_array()
                .is_some_and(|all| all.iter().all(|v| one.fits(v))),
        }
    }

    /// Whether this is, or holds several of, something.
    fn mentions(&self, other: &Holds) -> bool {
        match self {
            Self::Many(one) => one.mentions(other),
            _ => self == other,
        }
    }

    fn blobs<'a>(&self, value: &'a Value, out: &mut BTreeSet<&'a str>) {
        match self {
            Self::Blob => out.extend(value.as_str()),
            Self::Many(one) => value
                .as_array()
                .into_iter()
                .flatten()
                .for_each(|v| one.blobs(v, out)),
            _ => {}
        }
    }
}

/// Whether this is a day written as `2026-12-24`.
fn is_day(text: &str) -> bool {
    let number = |range: std::ops::Range<usize>| {
        let part = text
            .get(range)
            .filter(|p| p.bytes().all(|b| b.is_ascii_digit()));
        part.and_then(|p| p.parse::<u32>().ok())
    };
    let marks = text.len() == 10 && text.get(4..5) == Some("-") && text.get(7..8) == Some("-");
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    marks && (1..=12).contains(&month) && (1..=last).contains(&day)
}

impl RecordDef {
    /// The ID of every blob these values mention, in single fields and in
    /// lists. A blob that is missed here would be cleaned up while in use.
    pub fn blobs<'a>(&self, fields: &'a Fields) -> BTreeSet<&'a str> {
        let mut out = BTreeSet::new();
        for def in &self.fields {
            if let Some(value) = fields.get(&def.id) {
                def.holds.blobs(value, &mut out);
            }
        }
        out
    }
}

/// Checks named values against their definitions: nothing unknown, nothing
/// missing, everything the right type. Null counts as missing.
pub fn check_fields(defs: &[FieldDef], fields: &Fields) -> Result<()> {
    check_change(defs, &Fields::new(), fields)
}

/// The same for a record that had other values before. A value that was there and
/// did not change is left alone, whatever the definitions say now. Otherwise
/// nobody could edit a row again after somebody removed a column.
pub fn check_change(defs: &[FieldDef], before: &Fields, fields: &Fields) -> Result<()> {
    for (id, value) in fields {
        if before.get(id) == Some(value) {
            continue;
        }
        let def = defs
            .iter()
            .find(|d| d.id == *id)
            .ok_or_else(|| Error::bad_input(id, "there is no such field"))?;
        if def.worked_out {
            return Err(Error::bad_input(id, "is worked out and cannot be set"));
        }
        if !value.is_null() && !def.holds.fits(value) {
            return Err(Error::bad_input(id, format!("has to be {}", def.holds)));
        }
    }
    match defs
        .iter()
        .find(|d| d.required && fields.get(&d.id).is_none_or(Value::is_null))
    {
        Some(d) => Err(Error::bad_input(&d.id, "is required")),
        None => Ok(()),
    }
}

impl Manifest {
    /// Finds a kind.
    pub fn kind(&self, id: &str) -> Option<&Kind> {
        self.kinds.iter().find(|k| k.id == id)
    }

    /// Everything wrong with this manifest, in words. Empty means it is fine.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.contract != crate::CONTRACT {
            out.push(format!(
                "written for contract {}, this is {}",
                self.contract,
                crate::CONTRACT
            ));
        }
        unique("kind", self.kinds.iter().map(|k| &k.id), &mut out);
        for kind in &self.kinds {
            kind.problems(&mut out);
        }
        out
    }
}

impl Kind {
    /// Finds an action.
    pub fn action(&self, id: &str) -> Option<&ActionDef> {
        self.actions.iter().find(|a| a.id == id)
    }
    /// Finds a type of record.
    pub fn record(&self, id: &str) -> Option<&RecordDef> {
        self.records.iter().find(|r| r.id == id)
    }

    /// Finds a type of record that people and programs may ask for, which a
    /// [`closed`](RecordDef::closed) one is not.
    pub fn open_record(&self, id: &str) -> Option<&RecordDef> {
        self.record(id).filter(|r| !r.closed)
    }

    /// Everything that would give away what is in a record that is closed.
    fn leaks(&self, r: &RecordDef, out: &mut Vec<String>) {
        let me = &self.id;
        let adds = |a: &ActionDef| a.adds.as_ref() == Some(&r.id);
        for (leaks, how) in [
            (r.personal, "is personal, which devices keep"),
            (r.file.is_some(), "is a file on disk"),
            (
                self.provides.iter().any(|p| p.record == r.id),
                "fits a shape, by which everybody finds it",
            ),
            (
                self.defined_by.as_ref() == Some(&r.id),
                "says which fields there are",
            ),
            (
                self.acts_by.contains(&r.id),
                "says what the node does for somebody, who has to see it first",
            ),
            (
                self.actions.iter().any(adds),
                "can be added by people without access",
            ),
            (
                self.actions.iter().any(|a| a.can_wait),
                "an action of the kind may wait, on the disk of a device and in the open",
            ),
        ] {
            if leaks {
                out.push(format!("{me}: {} is closed, and {how}", r.id));
            }
        }
    }

    fn problems(&self, out: &mut Vec<String>) {
        let me = &self.id;
        unique(
            &format!("{me} record"),
            self.records.iter().map(|r| &r.id),
            out,
        );
        unique(
            &format!("{me} action"),
            self.actions.iter().map(|a| &a.id),
            out,
        );
        unique(
            &format!("{me} activity"),
            self.activity.iter().map(|a| &a.id),
            out,
        );
        unique(
            &format!("{me} runner"),
            self.runners.iter().map(|r| &r.id),
            out,
        );
        if self.elsewhere && !(self.holds_nodes && self.input.is_empty()) {
            out.push(format!(
                "{me}: a folder on another server has to hold nodes, and takes its settings \
                 and no other input"
            ));
        }
        for runner in self.runners.iter().filter(|r| r.beside) {
            if self.sync != SyncWay::Own {
                let id = &runner.id;
                out.push(format!(
                    "{me}: runner {id} is beside the turns at a folder, and there is no folder"
                ));
            }
        }
        unique(
            &format!("{me} notice"),
            self.notices.iter().map(|n| &n.id),
            out,
        );
        unique(
            &format!("{me} live message"),
            self.live.iter().map(|l| &l.id),
            out,
        );
        if let Some(CallDef { over, .. }) = &self.calls {
            let asked = |r: &RunnerDef| r.id == *over && r.when == When::Asked;
            if !self.runners.iter().any(asked) {
                out.push(format!(
                    "{me}: a call ends with {over}, which has to be a runner that is asked"
                ));
            }
        }
        if let Some(DialDef { news }) = &self.dials {
            let asked = |r: &RunnerDef| r.id == *news && r.when == When::Asked;
            if !self.runners.iter().any(asked) {
                out.push(format!(
                    "{me}: a program tells its news to {news}, which has to be a runner that is asked"
                ));
            }
        }
        if let Some(by) = &self.defined_by {
            match self.record(by) {
                None => out.push(format!(
                    "{me}: its fields are defined by {by}, which is not a record here"
                )),
                Some(r) if r.personal => out.push(format!(
                    "{me}: its fields are defined by {by}, which is personal"
                )),
                Some(_) => {}
            }
        }
        for r in self.records.iter().filter(|r| r.closed) {
            self.leaks(r, out);
        }
        for r in &self.records {
            for field in r.fields.iter().filter(|f| f.keeps_count) {
                let id = &field.id;
                if field.worked_out {
                    out.push(format!(
                        "{me}: {}.{id} is worked out, so there is nothing to keep count in",
                        r.id
                    ));
                }
                // Whoever sets it by hand could lose that to an undo of
                // somebody else, and nobody would hear of it.
                let asks = |a: &&ActionDef| a.input.iter().any(|f| f.id == *id);
                if let Some(action) = self.actions.iter().find(asks) {
                    out.push(format!(
                        "{me}: {}.{id} keeps count, and action {} takes it from people",
                        r.id, action.id
                    ));
                }
            }
            if let Some(of) = &r.of {
                let mut open = self.actions.iter().filter(|a| a.by_link);
                let by_link = open.any(|a| a.adds.as_ref() == Some(&r.id));
                let user =
                    |f: &FieldDef| f.id == *of && f.holds == Holds::User && (f.required || by_link);
                if !r.fields.iter().any(user) {
                    out.push(format!(
                        "{me}: {} is of {of}, which has to be a required field with a user",
                        r.id
                    ));
                }
            }
            if r.fields.iter().any(|f| f.holds.mentions(&Holds::Secret)) {
                out.push(format!(
                    "{me}: {} keeps a secret in a record, where everyone could read it",
                    r.id
                ));
            }
            unique(
                &format!("{me} {} field", r.id),
                r.fields.iter().map(|f| &f.id),
                out,
            );
        }
        unique(
            &format!("{me} input"),
            self.input.iter().map(|f| &f.id),
            out,
        );
        for a in &self.actions {
            unique(
                &format!("{me} {} input", a.id),
                a.input.iter().map(|f| &f.id),
                out,
            );
        }
        match self.sync {
            SyncWay::Records if self.records.is_empty() && !self.holds_nodes => {
                out.push(format!("{me}: syncs as records and has none"));
            }
            SyncWay::File if self.records.iter().any(|r| !r.personal) => out.push(format!(
                "{me}: syncs as a file, so its records can only be personal"
            )),
            _ => {}
        }
        for a in &self.actions {
            match &a.adds {
                Some(_) if !a.anyone && !a.by_link => out.push(format!(
                    "{me}: action {} says what it adds for anyone, and is not for anyone",
                    a.id
                )),
                Some(adds) if self.record(adds).is_none() => out.push(format!(
                    "{me}: action {} adds {adds}, which is not a record here",
                    a.id
                )),
                _ => {}
            }
        }
        for a in self.actions.iter().filter(|a| a.by_link) {
            if a.looks_around || a.stands {
                out.push(format!(
                    "{me}: action {} is for whoever has a link, and nobody is there to look \
                     around or to act for",
                    a.id
                ));
            }
            if a.needs != Level::Read || a.on.is_some() || a.below || a.undo != Undo::Automatic {
                out.push(format!(
                    "{me}: action {} is for whoever has a link, so it needs Read, works on the \
                     node itself and does nothing outside",
                    a.id
                ));
            }
        }
        for by in &self.acts_by {
            match self.record(by) {
                None => out.push(format!("{me}: acts by {by}, which is not a record here")),
                Some(r) if r.personal => {
                    out.push(format!("{me}: acts by {by}, which only one person sees"));
                }
                Some(_) => {}
            }
        }
        for a in self.actions.iter().filter(|a| a.stands) {
            if a.needs < Level::Write {
                out.push(format!(
                    "{me}: action {} decides for whom it acts, and whoever only reads can use it",
                    a.id
                ));
            }
            if a.looks_around {
                out.push(format!(
                    "{me}: action {} looks around, so it cannot let it act for somebody",
                    a.id
                ));
            }
        }
        if self.acts_by.is_empty() {
            for a in self.actions.iter().filter(|a| a.stands) {
                out.push(format!(
                    "{me}: action {} lets it act for somebody, and nothing says what it does",
                    a.id
                ));
            }
            for r in self.runners.iter().filter(|r| r.when == When::Elsewhere) {
                out.push(format!(
                    "{me}: runner {} waits for other places, and it is never given any",
                    r.id
                ));
            }
        }
        let own = self.sync == SyncWay::Own;
        for a in self
            .actions
            .iter()
            .filter(|a| a.undo == Undo::Driver && !own)
        {
            out.push(format!(
                "{me}: action {} is undone by the driver, and only a kind with a folder needs that",
                a.id
            ));
        }
        for a in self.actions.iter().filter(|a| a.on.is_some() && a.below) {
            out.push(format!(
                "{me}: action {} works on a record and on a path, and can only do one",
                a.id
            ));
        }
        for a in &self.actions {
            if let Some(on) = a.on.as_ref().filter(|on| self.record(on).is_none()) {
                out.push(format!(
                    "{me}: action {} works on {on}, which is not a record here",
                    a.id
                ));
            }
        }
        for p in &self.provides {
            match crate::shapes::shape(&p.shape) {
                None => out.push(format!(
                    "{me}: provides {}, which is not a shape anybody knows",
                    p.shape
                )),
                Some(shape) => {
                    for (field, _) in shape.fields.iter().filter(|(_, must)| *must) {
                        if !p.fields.contains_key(*field) {
                            out.push(format!("{me}: provides {} without its {field}", p.shape));
                        }
                    }
                }
            }
            let Some(r) = self.record(&p.record) else {
                out.push(format!(
                    "{me}: provides {} from {}, which is not a record here",
                    p.shape, p.record
                ));
                continue;
            };
            for field in p
                .fields
                .values()
                .filter(|f| r.fields.iter().all(|d| d.id != **f))
            {
                out.push(format!(
                    "{me}: provides {} from {}.{field}, which does not exist",
                    p.shape, r.id
                ));
            }
        }
    }
}

fn unique<'a>(what: &str, ids: impl Iterator<Item = &'a String>, out: &mut Vec<String>) {
    let mut seen = BTreeSet::new();
    for id in ids {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        if id.is_empty() || id.starts_with('_') || !id.chars().all(plain) {
            out.push(format!(
                "{what} ID {id:?} must be lowercase letters, digits and underscores, \
                 and not start with one"
            ));
        }
        if !seen.insert(id) {
            out.push(format!("{what} ID {id:?} is used twice"));
        }
    }
}
