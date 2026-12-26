//! What one file tells the next. A change is saved in the file it belongs to,
//! together with a note about it, in one write. Notes are numbered and passed
//! on in order, so passing one on twice does nothing.

use crate::Hash;
use crate::types::{By, Line, Rev, Tell, Usage};
use nbk_driver::{Activity, Fields, JobAsk, Kind, Level, Undo, Value, Wake};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// From a node's own file to the central database.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Note {
    /// 1 for the file's first note, then 2, and so on.
    #[serde(skip)]
    pub number: i64,
    pub by: By,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
    /// The user, if this is only about their own records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_for: Option<String>,
    /// How it can be taken back. Nothing means automatically.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Undo>,
    /// The level it needed, if that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<Level>,
    /// The revision of the inside, before and after. Equal if nothing changed
    /// and there is only something to say.
    pub before: Rev,
    pub after: Rev,
    /// What the whole node uses now, not the difference. So even a note that
    /// got lost could not make the totals wrong for good.
    pub usage: BTreeMap<String, Usage>,
    /// Blobs that nothing in this node mentioned before.
    pub blobs: Vec<Hash>,
    /// A runner and its memo, if those are kept in the central database. They
    /// are for nodes with contents, because such a node may have no file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memo: Option<(String, Value)>,
    pub lines: Vec<Line>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tell: Vec<Tell>,
    #[serde(default, skip_serializing_if = "Wakes::is_empty")]
    pub wakes: Wakes,
    /// What to run on a computer because of this.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<JobAsk>,
    /// Records that point somewhere else now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<Points>,
}

/// Where a record points now, from its fields. All of it and not the
/// difference, so hearing it twice does nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Points {
    /// The record, as a ref.
    pub source: String,
    /// What its fields hold, or `None` if the record is gone.
    pub to: Option<Vec<String>>,
}

/// What a save does to the times that runners are asked for.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub(crate) struct Wakes {
    /// The runner that just ran, and the wake it ran for.
    pub ran: Option<(String, i64)>,
    pub asked: Vec<Wake>,
    /// See [`By::way`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<String>,
}

impl Wakes {
    pub fn is_empty(&self) -> bool {
        self.ran.is_none() && self.asked.is_empty()
    }
}

/// From the central database to the logs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub node: String,
    pub by: By,
    pub line: Line,
    /// The node and everything above it, when this happened.
    #[serde(default)]
    pub above: Vec<String>,
}

impl Line {
    /// The line for something a driver said. Only the values its sentence
    /// mentions are kept: a driver may hand over a whole email to say that it
    /// arrived.
    pub(crate) fn from_driver(kind: &Kind, said: Activity) -> crate::Result<Self> {
        let def = kind.activity.iter().find(|a| a.id == said.id);
        let def = def.ok_or_else(|| {
            let (kind, id) = (&kind.id, &said.id);
            crate::Error::refused(format!("{kind} has no line called {id} in its manifest"))
        })?;
        let mut values = Fields::new();
        for name in def.text.split('{').skip(1) {
            let name = name.split('}').next().unwrap_or_default();
            if let Some(value) = said.values.get(name) {
                values.insert(name.to_owned(), value.clone());
            }
        }
        Ok(Self {
            id: said.id,
            text: def.text.clone(),
            values,
            by: said.by,
        })
    }
}
