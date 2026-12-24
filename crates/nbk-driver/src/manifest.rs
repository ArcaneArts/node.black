use crate::{Error, Fields, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Everything a driver adds, as plain data. The API, CLI, MCP tools, menus and
/// logs are built from this without calling the driver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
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

/// One kind of node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Kind {
    /// Unique across all drivers, such as `calendar`.
    pub id: String,
    /// What people call one of these.
    pub name: String,
    /// Where the truth is.
    pub backing: Backing,
    /// How copies on devices stay in step.
    pub sync: SyncWay,
    /// File endings this kind owns, such as `ics`. For a records kind, this is
    /// what each record looks like on disk.
    #[serde(default)]
    pub extensions: Vec<String>,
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
}

/// Decides what deleting a node means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Backing {
    /// Our copy is the truth. Deleting goes to the trash.
    Owned,
    /// Something elsewhere is the truth. Deleting only lets go of it.
    Reference,
}

/// How copies on devices stay in step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyncWay {
    /// The node is one file. Two edits made apart keep both versions.
    File,
    /// The node holds records. Two edits made apart merge field by field.
    Records,
    /// The driver brings its own way, as repositories do. Not in this contract
    /// yet: it will be designed together with the repository driver.
    Own,
}

/// Access levels, lowest first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Open and download.
    Read,
    /// Also change.
    Write,
    /// Also decide who has access.
    Admin,
}

/// One type of record inside a node, such as an event in a calendar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RecordDef {
    /// Unique inside the kind, such as `event`.
    pub id: String,
    /// Its fields. IDs are permanent, names are not.
    pub fields: Vec<FieldDef>,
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
    /// Whether records can be filtered and sorted by it.
    #[serde(default)]
    pub indexed: bool,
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
    /// The ID of a user.
    User,
    /// A ref to any node.
    Node,
    /// The ID of a saved [`Blob`](crate::Blob).
    Blob,
    /// One of a fixed list.
    OneOf(Vec<String>),
    /// Several of something.
    Many(Box<Holds>),
}

/// Something that can be done to a node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ActionDef {
    /// Unique inside the kind, such as `move`.
    pub id: String,
    /// The words on the button.
    pub name: String,
    /// The lowest level that may use it.
    pub needs: Level,
    /// The type of record it works on, or `None` for the node itself.
    #[serde(default)]
    pub on: Option<String>,
    /// What it asks for.
    #[serde(default)]
    pub input: Vec<FieldDef>,
    /// Whether it can be taken back.
    pub undo: Undo,
    /// Whether it may wait until a device is online again.
    #[serde(default)]
    pub can_wait: bool,
}

/// Whether an action can be taken back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Undo {
    /// It only changes records or contents, so the core can reverse it.
    Automatic,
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
}

/// When a runner runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Every so many seconds.
    Every(u32),
    /// Soon after the node changes.
    Changed,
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

impl FieldDef {
    /// An optional field.
    pub fn new(id: &str, name: &str, holds: Holds) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            holds,
            required: false,
            indexed: false,
        }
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

impl Holds {
    fn fits(&self, value: &Value) -> bool {
        match self {
            Self::Text | Self::User | Self::Node | Self::Blob => value.is_string(),
            Self::Number => value.is_number(),
            Self::Bool => value.is_boolean(),
            Self::Time => value.is_i64(),
            Self::OneOf(all) => value.as_str().is_some_and(|v| all.iter().any(|a| a == v)),
            Self::Many(one) => value
                .as_array()
                .is_some_and(|all| all.iter().all(|v| one.fits(v))),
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
    for (id, value) in fields {
        let def = defs
            .iter()
            .find(|d| d.id == *id)
            .ok_or_else(|| Error::bad_input(id, "there is no such field"))?;
        if !value.is_null() && !def.holds.fits(value) {
            return Err(Error::bad_input(id, format!("expected {:?}", def.holds)));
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
        for r in &self.records {
            unique(
                &format!("{me} {} field", r.id),
                r.fields.iter().map(|f| &f.id),
                out,
            );
        }
        for a in &self.actions {
            unique(
                &format!("{me} {} input", a.id),
                a.input.iter().map(|f| &f.id),
                out,
            );
        }
        if (self.sync == SyncWay::Records) == self.records.is_empty() {
            out.push(format!(
                "{me}: records belong to kinds that sync as records, and those need some"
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
        if id.is_empty() || !id.chars().all(plain) {
            out.push(format!(
                "{what} ID {id:?} must be lowercase letters, digits and underscores"
            ));
        }
        if !seen.insert(id) {
            out.push(format!("{what} ID {id:?} is used twice"));
        }
    }
}
